//! Class method bodies through the main generator.
//!
//! `direct_rules` still builds the struct, the impl block and each method's
//! signature, but asks this module for the bodies, so methods get the same
//! statement and expression translation as free functions. When the main
//! generator fails on a body, `direct_rules` falls back to its own converter.

use crate::direct_rules::MethodBodyGen;
use crate::hir::*;
use crate::rust_gen::context::{CodeGenContext, ErrorType};
use crate::rust_gen::func_gen::codegen_function_body;
use proc_macro2::TokenStream;
use quote::quote;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Name of the local that holds the object while `__init__` still runs code
/// that needs it (calls on `self`, reads of fields not assigned yet).
const INIT_SELF: &str = "self_";
/// Placeholder call replaced by the struct literal after generation.
const INIT_MARKER: &str = "__depyler_init_self__";

/// Supplies method bodies from the main generator.
pub(super) struct MainGenMethods<'c, 'a> {
    pub ctx: &'c mut CodeGenContext<'a>,
}

impl MethodBodyGen for MainGenMethods<'_, '_> {
    fn method_body(&mut self, class: &HirClass, method: &HirMethod, ret: &Type) -> Option<syn::Block> {
        if method.body.iter().all(|s| matches!(s, HirStmt::Pass)) || !supported(&method.body) {
            return None;
        }
        // A signature with no return type cannot carry a returned value.
        if matches!(ret, Type::None | Type::Unknown) && returns_value(&method.body) {
            return None;
        }
        let func = as_function(method, method.body.clone(), ret.clone());
        let has_self = !method.is_static && !method.is_classmethod;
        let scope = MethodScope { self_var: has_self.then_some("self"), is_classmethod: method.is_classmethod, extra_types: HashMap::new() };
        let stmts = generate(self.ctx, class, &func, &scope)?;
        syn::parse2(quote! { { #(#stmts)* } }).ok()
    }

    fn init_body(&mut self, class: &HirClass, init: &HirMethod, string_params: &HashSet<String>) -> Option<syn::Block> {
        if !supported(&init.body) {
            return None;
        }
        let field_types = instance_field_types(class);
        let split = split_init(&init.body, &field_types)?;
        let literal = struct_literal(class, &split.assigned);
        let prelude = string_params.iter().map(|p| {
            let ident = crate::direct_rules::make_ident(p);
            quote! { let #ident: String = #ident.into(); }
        });
        let prelude: Vec<TokenStream> = prelude.collect();
        let tokens = if split.rest.is_empty() {
            let stmts = generate_init(self.ctx, class, init, split.first, None)?;
            quote! { { #(#prelude)* #(#stmts)* #literal } }
        } else {
            let mut body = split.first;
            body.push(init_marker_stmt());
            body.extend(split.rest);
            let stmts = generate_init(self.ctx, class, init, body, Some(INIT_SELF))?;
            let joined = quote! { #(#stmts)* }.to_string().replace(&format!("{} ()", INIT_MARKER), &literal.to_string());
            let joined: TokenStream = joined.parse().ok()?;
            let self_ident = crate::direct_rules::make_ident(INIT_SELF);
            quote! { { #(#prelude)* #joined #self_ident } }
        };
        syn::parse2(tokens).ok()
    }

    fn mutates_self(&self, class: &HirClass, method: &HirMethod) -> bool {
        self.ctx.mutating_methods.get(&class.name).is_some_and(|m| m.contains(&method.name))
    }
}

/// What a body is generated with: the name `self` goes by, and extra local types.
struct MethodScope {
    self_var: Option<&'static str>,
    is_classmethod: bool,
    extra_types: HashMap<String, Type>,
}

/// Bodies the main generator can take: `super()` (inheritance) is left to
/// `direct_rules`, which handles base classes.
fn supported(body: &[HirStmt]) -> bool {
    let Ok(v) = serde_json::to_value(body) else {
        return false;
    };
    !find_json(&v, &|node| node.get("Call").and_then(|c| c.get("func")) == Some(&json!("super")))
}

/// Whether some `return` hands back a value.
fn returns_value(body: &[HirStmt]) -> bool {
    let Ok(v) = serde_json::to_value(body) else {
        return true;
    };
    find_json(&v, &|node| node.get("Return").is_some_and(|r| !r.is_null()))
}

/// Whether any object node in `v` satisfies `pred`.
fn find_json(v: &Value, pred: &dyn Fn(&serde_json::Map<String, Value>) -> bool) -> bool {
    match v {
        Value::Object(map) => pred(map) || map.values().any(|child| find_json(child, pred)),
        Value::Array(items) => items.iter().any(|item| find_json(item, pred)),
        _ => false,
    }
}

fn as_function(method: &HirMethod, body: Vec<HirStmt>, ret_type: Type) -> HirFunction {
    HirFunction {
        name: method.name.clone(),
        params: method.params.clone(),
        ret_type,
        body,
        properties: FunctionProperties::default(),
        annotations: Default::default(),
        docstring: None,
    }
}

fn generate_init(
    ctx: &mut CodeGenContext,
    class: &HirClass,
    init: &HirMethod,
    body: Vec<HirStmt>,
    self_var: Option<&'static str>,
) -> Option<Vec<TokenStream>> {
    let func = as_function(init, body, Type::None);
    let mut extra_types = HashMap::new();
    for (name, ty) in instance_field_types(class) {
        extra_types.insert(field_local(&name), ty);
    }
    let scope = MethodScope { self_var, is_classmethod: false, extra_types };
    generate(ctx, class, &func, &scope)
}

/// Generate a body with the class's state in place, restoring the context after.
fn generate(ctx: &mut CodeGenContext, class: &HirClass, func: &HirFunction, scope: &MethodScope) -> Option<Vec<TokenStream>> {
    let saved = SavedState::take(ctx);
    for (name, ty) in instance_field_types(class) {
        ctx.class_field_types.insert(name, ty);
    }
    ctx.is_classmethod = scope.is_classmethod;
    ctx.var_types.extend(scope.extra_types.clone());
    if let Some(name) = scope.self_var {
        ctx.var_types.insert(name.to_string(), Type::Custom(class.name.clone()));
    }
    crate::rust_gen::analyze_mutable_vars(&func.body, ctx, &func.params);
    if scope.self_var == Some(INIT_SELF) {
        ctx.mutable_vars.insert(INIT_SELF.to_string());
    }
    let result = codegen_function_body(func, false, None, ctx);
    saved.restore(ctx);
    result.ok()
}

/// Context state a method body changes, put back afterwards so it cannot leak
/// into the next method or the free functions (even when generation fails).
struct SavedState {
    var_types: HashMap<String, Type>,
    class_field_types: HashMap<String, Type>,
    mutable_vars: HashSet<String>,
    declared_vars: Vec<HashSet<String>>,
    fn_str_params: HashSet<String>,
    is_classmethod: bool,
    current_return_type: Option<Type>,
    current_error_type: Option<ErrorType>,
    current_function_can_fail: bool,
    returns_impl_iterator: bool,
}

impl SavedState {
    fn take(ctx: &mut CodeGenContext) -> Self {
        Self {
            var_types: std::mem::take(&mut ctx.var_types),
            class_field_types: ctx.class_field_types.clone(),
            mutable_vars: std::mem::take(&mut ctx.mutable_vars),
            declared_vars: ctx.declared_vars.clone(),
            fn_str_params: ctx.fn_str_params.clone(),
            is_classmethod: ctx.is_classmethod,
            current_return_type: ctx.current_return_type.take(),
            current_error_type: ctx.current_error_type.take(),
            current_function_can_fail: ctx.current_function_can_fail,
            returns_impl_iterator: ctx.returns_impl_iterator,
        }
    }

    fn restore(self, ctx: &mut CodeGenContext) {
        ctx.var_types = self.var_types;
        ctx.class_field_types = self.class_field_types;
        ctx.mutable_vars = self.mutable_vars;
        ctx.declared_vars = self.declared_vars;
        ctx.fn_str_params = self.fn_str_params;
        ctx.is_classmethod = self.is_classmethod;
        ctx.current_return_type = self.current_return_type;
        ctx.current_error_type = self.current_error_type;
        ctx.current_function_can_fail = self.current_function_can_fail;
        ctx.returns_impl_iterator = self.returns_impl_iterator;
    }
}

fn instance_field_types(class: &HirClass) -> Vec<(String, Type)> {
    class.fields.iter().filter(|f| !f.is_class_var).map(|f| (f.name.clone(), f.field_type.clone())).collect()
}

/// Local that holds a field's value before the object exists.
fn field_local(field: &str) -> String {
    format!("self_{}", field)
}

/// `__init__` split in two: statements that only set fields (run before the
/// object exists, with fields kept in locals), then the rest.
struct InitSplit {
    first: Vec<HirStmt>,
    rest: Vec<HirStmt>,
    assigned: HashSet<String>,
}

fn split_init(body: &[HirStmt], field_types: &[(String, Type)]) -> Option<InitSplit> {
    let types: HashMap<&str, &Type> = field_types.iter().map(|(n, t)| (n.as_str(), t)).collect();
    let mut split = InitSplit { first: Vec::new(), rest: Vec::new(), assigned: HashSet::new() };
    for (i, stmt) in body.iter().enumerate() {
        match lower_init_stmt(stmt, &mut split.assigned, &types)? {
            Some(lowered) => split.first.push(lowered),
            None => {
                for rest in &body[i..] {
                    let mut value = serde_json::to_value(rest).ok()?;
                    rename_self(&mut value);
                    split.rest.push(serde_json::from_value(value).ok()?);
                }
                break;
            }
        }
    }
    Some(split)
}

/// Rewrite one statement to use field locals; `Ok(None)` when it still needs
/// the object itself. The outer `Option` is `None` only on a serde failure.
fn lower_init_stmt(stmt: &HirStmt, assigned: &mut HashSet<String>, types: &HashMap<&str, &Type>) -> Option<Option<HirStmt>> {
    if let HirStmt::Assign { target: AssignTarget::Attribute { value: obj, attr }, value, type_annotation } = stmt {
        if is_self(obj) && !assigned.contains(attr) {
            let mut v = serde_json::to_value(value).ok()?;
            rewrite_fields(&mut v, assigned, false);
            if mentions_self(&v) {
                return Some(None);
            }
            assigned.insert(attr.clone());
            let known = types.get(attr.as_str()).filter(|t| !matches!(t, Type::Unknown)).map(|t| (*t).clone());
            return Some(Some(HirStmt::Assign {
                target: AssignTarget::Symbol(field_local(attr)),
                value: serde_json::from_value(v).ok()?,
                type_annotation: type_annotation.clone().or(known),
            }));
        }
    }
    let mut v = serde_json::to_value(stmt).ok()?;
    rewrite_fields(&mut v, assigned, false);
    if mentions_self(&v) {
        return Some(None);
    }
    Some(Some(serde_json::from_value(v).ok()?))
}

fn is_self(expr: &HirExpr) -> bool {
    matches!(expr, HirExpr::Var(name) if name == "self")
}

/// The field name when `v` is the serialized form of `self.<field>`.
fn self_field(v: &Value) -> Option<&str> {
    let inner = v.get("Attribute")?;
    if inner.get("value")? != &json!({ "Var": "self" }) {
        return None;
    }
    inner.get("attr")?.as_str()
}

/// Replace `self.<field>` for assigned fields with the field's local, as a
/// variable read or (under an assignment target) a plain name.
fn rewrite_fields(v: &mut Value, assigned: &HashSet<String>, as_target: bool) {
    if let Some(field) = self_field(v).filter(|f| assigned.contains(*f)) {
        let local = field_local(field);
        *v = if as_target { json!({ "Symbol": local }) } else { json!({ "Var": local }) };
        return;
    }
    match v {
        Value::Array(items) => items.iter_mut().for_each(|item| rewrite_fields(item, assigned, as_target)),
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                let child_is_target = key == "target" || (as_target && key == "Tuple");
                rewrite_fields(child, assigned, child_is_target);
            }
        }
        _ => {}
    }
}

fn mentions_self(v: &Value) -> bool {
    match v {
        Value::Object(map) => map.get("Var").and_then(Value::as_str) == Some("self") || map.values().any(mentions_self),
        Value::Array(items) => items.iter().any(mentions_self),
        _ => false,
    }
}

fn rename_self(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if map.get("Var").and_then(Value::as_str) == Some("self") {
                map.insert("Var".to_string(), json!(INIT_SELF));
            }
            map.values_mut().for_each(rename_self);
        }
        Value::Array(items) => items.iter_mut().for_each(rename_self),
        _ => {}
    }
}

fn init_marker_stmt() -> HirStmt {
    HirStmt::Assign {
        target: AssignTarget::Symbol(INIT_SELF.to_string()),
        value: HirExpr::Call { func: INIT_MARKER.to_string(), args: Vec::new(), kwargs: Vec::new() },
        type_annotation: None,
    }
}

/// `Self { field: self_field, ... }`, with a zero value for fields not set yet.
fn struct_literal(class: &HirClass, assigned: &HashSet<String>) -> TokenStream {
    let inits = class.fields.iter().filter(|f| !f.is_class_var).map(|f| {
        let ident = crate::direct_rules::make_ident(&crate::direct_rules::sanitize_identifier(&f.name));
        if assigned.contains(&f.name) {
            let local = crate::direct_rules::make_ident(&field_local(&f.name));
            quote! { #ident: #local }
        } else {
            let zero = crate::direct_rules::field_zero_value(&f.field_type);
            quote! { #ident: #zero }
        }
    });
    let phantom = (!class.type_params.is_empty()).then(|| quote! { , _phantom: std::marker::PhantomData });
    quote! { Self { #(#inits),* #phantom } }
}

/// Methods that change their object, following calls through `self` and
/// through fields holding other classes of the module, until nothing changes.
pub(super) fn mutating_methods(module: &HirModule) -> HashMap<String, HashSet<String>> {
    let mut result: HashMap<String, HashSet<String>> = HashMap::new();
    let bodies: Vec<(&HirClass, &HirMethod, Value)> = module
        .classes
        .iter()
        .flat_map(|c| c.methods.iter().map(move |m| (c, m)))
        .filter_map(|(c, m)| Some((c, m, serde_json::to_value(&m.body).ok()?)))
        .collect();
    for class in &module.classes {
        result.entry(class.name.clone()).or_default();
    }
    loop {
        let mut changed = false;
        for (class, method, body) in &bodies {
            if result[&class.name].contains(&method.name) {
                continue;
            }
            if crate::direct_rules::method_mutates_self(method) || body_mutates_self(body, class, &result) {
                result.get_mut(&class.name).map(|set| set.insert(method.name.clone()));
                changed = true;
            }
        }
        if !changed {
            return result;
        }
    }
}

fn body_mutates_self(v: &Value, class: &HirClass, known: &HashMap<String, HashSet<String>>) -> bool {
    match v {
        Value::Object(map) => {
            if map.get("target").is_some_and(mentions_self) {
                return true;
            }
            if let Some(call) = map.get("MethodCall") {
                if call_mutates_self(call, class, known) {
                    return true;
                }
            }
            map.values().any(|child| body_mutates_self(child, class, known))
        }
        Value::Array(items) => items.iter().any(|item| body_mutates_self(item, class, known)),
        _ => false,
    }
}

/// `self.m(..)` with `m` mutating, or `self.f.m(..)` where `f` holds a module
/// class whose `m` mutates, or a built-in mutator on a field.
fn call_mutates_self(call: &Value, class: &HirClass, known: &HashMap<String, HashSet<String>>) -> bool {
    let (Some(object), Some(method)) = (call.get("object"), call.get("method").and_then(Value::as_str)) else {
        return false;
    };
    if object == &json!({ "Var": "self" }) {
        return known.get(&class.name).is_some_and(|m| m.contains(method));
    }
    let Some(field) = self_field(object) else {
        return false;
    };
    let field_class = class.fields.iter().find(|f| f.name == field).and_then(|f| match &f.field_type {
        Type::Custom(name) => Some(name.as_str()),
        _ => None,
    });
    match field_class.and_then(|name| known.get(name)) {
        Some(methods) => methods.contains(method),
        None => is_builtin_mutator(method),
    }
}

fn is_builtin_mutator(method: &str) -> bool {
    matches!(
        method,
        "append" | "push" | "insert" | "remove" | "pop" | "clear" | "extend" | "add" | "update" | "discard"
            | "appendleft" | "popleft" | "sort" | "reverse" | "setdefault" | "popitem"
    )
}
