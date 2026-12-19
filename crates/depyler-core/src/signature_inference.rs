//! Types for unannotated functions, carried from one function to another.
//!
//! Runs on the freshly built HIR, where the only concrete types are the ones
//! written in the Python source. It fills parameters from call sites, return
//! types from `return` statements, and the types of empty containers from their
//! later use. A type is written only once it is fully known.

use crate::hir::{
    AssignTarget, BinOp, FStringPart, HirClass, HirExpr, HirModule, HirParam, HirStmt, Literal,
    Type, UnaryOp,
};
use crate::library_stubs::LibraryStubs;
use std::collections::{HashMap, HashSet};

/// Longest call chain the fixed point has to cross
const MAX_ROUNDS: usize = 6;

type Env = HashMap<String, Type>;

/// What is known about every function and class in the module. Methods are
/// keyed `Class.method` and fields `Class.field`.
#[derive(Default, Clone, PartialEq)]
struct Signatures {
    params: HashMap<String, Vec<Type>>,
    returns: HashMap<String, Type>,
    fields: HashMap<String, Type>,
    classes: HashSet<String>,
    enums: HashSet<String>,
    properties: HashSet<String>,
    constants: Env,
    /// Imported libraries whose types come from stubs
    libraries: HashSet<String>,
}

/// State while walking one function body
struct Walk<'a> {
    sigs: &'a mut Signatures,
    env: Env,
    returned: Type,
}

/// Fill in the unannotated parts of every signature and class in `module`
pub fn infer_signatures(module: &mut HirModule, stubs: &LibraryStubs) {
    let mut sigs = collect(module, stubs);
    let mut envs: Vec<Env> = Vec::new();
    for _ in 0..MAX_ROUNDS {
        let before = sigs.clone();
        envs = walk_module(module, &mut sigs);
        if before == sigs {
            break;
        }
    }
    let mut envs = envs.into_iter();
    for func in &mut module.functions {
        let env = envs.next().unwrap_or_default();
        apply_signature(&func.name, &mut func.params, &mut func.ret_type, &sigs);
        annotate_empty_containers(&mut func.body, &env);
    }
    for class in &mut module.classes {
        apply_fields(class, &sigs);
        for method in &mut class.methods {
            let env = envs.next().unwrap_or_default();
            let key = format!("{}.{}", class.name, method.name);
            apply_signature(&key, &mut method.params, &mut method.ret_type, &sigs);
            annotate_empty_containers(&mut method.body, &env);
        }
    }
}

/// Start from what the source states
fn collect(module: &HirModule, stubs: &LibraryStubs) -> Signatures {
    let mut sigs = Signatures::default();
    sigs.libraries = stubs.libraries.clone();
    sigs.classes = stubs.classes.clone();
    sigs.returns = stubs.returns.clone();
    sigs.fields = stubs.fields.clone();
    sigs.params = stubs.returns.keys().map(|key| (key.clone(), Vec::new())).collect();
    for func in &module.functions {
        declare(&mut sigs, func.name.clone(), &func.params, &func.ret_type);
    }
    for class in &module.classes {
        sigs.classes.insert(class.name.clone());
        if class.base_classes.iter().any(|b| b.ends_with("Enum")) {
            sigs.enums.insert(class.name.clone());
        }
        for field in &class.fields {
            let key = format!("{}.{}", class.name, field.name);
            sigs.fields.insert(key, field.field_type.clone());
        }
        for method in &class.methods {
            let key = format!("{}.{}", class.name, method.name);
            if method.is_property {
                sigs.properties.insert(key.clone());
            }
            // An unannotated method arrives as None; treat that as not known yet,
            // or a field set from its result is merged with None into Optional.
            let ret = match method.ret_type {
                Type::None => Type::Unknown,
                ref other => other.clone(),
            };
            declare(&mut sigs, key, &method.params, &ret);
        }
    }
    for constant in &module.constants {
        let mut walk = Walk::new(&mut sigs, Env::new());
        let ty = constant.type_annotation.clone().unwrap_or_else(|| walk.expr(&constant.value));
        sigs.constants.insert(constant.name.clone(), ty);
    }
    type_from_defaults(module, &mut sigs);
    sigs
}

/// An unannotated input holds the same kind of value as its default
fn type_from_defaults(module: &HirModule, sigs: &mut Signatures) {
    let functions = module.functions.iter().map(|f| (f.name.clone(), &f.params));
    let methods = module.classes.iter().flat_map(|class| {
        class.methods.iter().map(|m| (format!("{}.{}", class.name, m.name), &m.params))
    });
    let all: Vec<_> = functions.chain(methods).collect();
    for (key, params) in all {
        for (index, param) in params.iter().enumerate() {
            let Some(default) = param.default.as_ref().filter(|_| param.ty == Type::Unknown)
            else {
                continue;
            };
            let ty = Walk::new(sigs, Env::new()).expr(default);
            if ty != Type::None && is_known(&ty) {
                if let Some(slot) = sigs.params.get_mut(&key).and_then(|p| p.get_mut(index)) {
                    *slot = ty;
                }
            }
        }
    }
}

fn declare(sigs: &mut Signatures, key: String, params: &[HirParam], ret: &Type) {
    let types = params.iter().map(|p| p.ty.clone()).collect();
    sigs.params.insert(key.clone(), types);
    sigs.returns.insert(key, ret.clone());
}

/// One pass over every body, returning the locals of each in module order
fn walk_module(module: &HirModule, sigs: &mut Signatures) -> Vec<Env> {
    let mut envs = Vec::new();
    for f in &module.functions {
        let walk = Walk::new(sigs, Env::new());
        envs.push(walk.function(&f.name, &f.params, &f.ret_type, &f.body));
    }
    for class in &module.classes {
        for m in &class.methods {
            let mut env = Env::new();
            if !m.is_static {
                env.insert("self".to_string(), Type::Custom(class.name.clone()));
            }
            let key = format!("{}.{}", class.name, m.name);
            let walk = Walk::new(sigs, env);
            envs.push(walk.function(&key, &m.params, &m.ret_type, &m.body));
        }
    }
    envs
}

fn apply_signature(key: &str, params: &mut [HirParam], ret_type: &mut Type, sigs: &Signatures) {
    if let Some(types) = sigs.params.get(key) {
        for (param, ty) in params.iter_mut().zip(types) {
            if param.ty == Type::Unknown && is_known(ty) {
                param.ty = ty.clone();
            }
        }
    }
    if let Some(ret) = sigs.returns.get(key) {
        if matches!(ret_type, Type::Unknown | Type::None) && is_known(ret) {
            *ret_type = ret.clone();
        }
    }
}

fn apply_fields(class: &mut HirClass, sigs: &Signatures) {
    for field in &mut class.fields {
        let key = format!("{}.{}", class.name, field.name);
        if let Some(ty) = sigs.fields.get(&key).filter(|ty| is_known(ty)) {
            if !is_known(&field.field_type) {
                field.field_type = ty.clone();
            }
        }
    }
}

/// Write the inferred type onto `x = {}` and `x = []`
fn annotate_empty_containers(body: &mut [HirStmt], env: &Env) {
    for stmt in body {
        match stmt {
            HirStmt::Assign { target: AssignTarget::Symbol(name), value, type_annotation } => {
                let empty = matches!(value, HirExpr::Dict(d) if d.is_empty())
                    || matches!(value, HirExpr::List(l) if l.is_empty());
                if empty && type_annotation.is_none() {
                    *type_annotation = env.get(name).filter(|ty| is_known(ty)).cloned();
                }
            }
            HirStmt::If { then_body, else_body, .. } => {
                annotate_empty_containers(then_body, env);
                if let Some(else_body) = else_body {
                    annotate_empty_containers(else_body, env);
                }
            }
            HirStmt::For { body, .. }
            | HirStmt::While { body, .. }
            | HirStmt::With { body, .. }
            | HirStmt::Try { body, .. } => annotate_empty_containers(body, env),
            _ => {}
        }
    }
}

/// Whether a type has no unsolved part
fn is_known(ty: &Type) -> bool {
    match ty {
        Type::Unknown | Type::UnificationVar(_) | Type::None => false,
        Type::List(inner) | Type::Set(inner) | Type::Optional(inner) => is_known(inner),
        Type::Dict(key, val) => is_known(key) && is_known(val),
        Type::Tuple(items) => items.iter().all(is_known),
        _ => true,
    }
}

/// Combine two observations of the same value
fn merge(old: &Type, new: &Type) -> Type {
    match (old, new) {
        (Type::Unknown, other) | (other, Type::Unknown) => other.clone(),
        (Type::None, Type::None) => Type::None,
        (Type::None, Type::Optional(t)) | (Type::Optional(t), Type::None) => {
            Type::Optional(t.clone())
        }
        (Type::None, t) | (t, Type::None) => Type::Optional(Box::new(t.clone())),
        (Type::Optional(a), Type::Optional(b)) => Type::Optional(Box::new(merge(a, b))),
        (Type::Optional(a), b) | (b, Type::Optional(a)) => Type::Optional(Box::new(merge(a, b))),
        (Type::Int, Type::Float) | (Type::Float, Type::Int) => Type::Float,
        (Type::List(a), Type::List(b)) => Type::List(Box::new(merge(a, b))),
        (Type::Dict(k1, v1), Type::Dict(k2, v2)) => {
            Type::Dict(Box::new(merge(k1, k2)), Box::new(merge(v1, v2)))
        }
        (Type::Tuple(a), Type::Tuple(b)) if a.len() == b.len() => {
            Type::Tuple(a.iter().zip(b).map(|(x, y)| merge(x, y)).collect())
        }
        _ => old.clone(),
    }
}

/// The type of `tuple[index]`
fn tuple_item(items: &[Type], index: &HirExpr) -> Type {
    match index {
        HirExpr::Literal(Literal::Int(i)) => usize::try_from(*i)
            .ok()
            .and_then(|i| items.get(i).cloned())
            .unwrap_or(Type::Unknown),
        _ => Type::Unknown,
    }
}

/// The type of one element when iterating over `ty`
fn element_of(ty: &Type) -> Type {
    match ty {
        Type::List(inner) | Type::Set(inner) => inner.as_ref().clone(),
        Type::Dict(key, _) => key.as_ref().clone(),
        Type::String => Type::String,
        Type::Optional(inner) => element_of(inner),
        _ => Type::Unknown,
    }
}

fn literal_type(lit: &Literal) -> Type {
    match lit {
        Literal::Int(_) => Type::Int,
        Literal::Float(_) => Type::Float,
        Literal::String(_) => Type::String,
        Literal::Bool(_) => Type::Bool,
        Literal::None => Type::None,
        Literal::Bytes(_) => Type::Unknown,
    }
}

fn binary_type(op: &BinOp, left: Type, right: Type) -> Type {
    match op {
        BinOp::Eq
        | BinOp::NotEq
        | BinOp::Lt
        | BinOp::LtEq
        | BinOp::Gt
        | BinOp::GtEq
        | BinOp::In
        | BinOp::NotIn
        | BinOp::And
        | BinOp::Or => Type::Bool,
        BinOp::Div => Type::Float,
        _ => merge(&left, &right),
    }
}

impl<'a> Walk<'a> {
    fn new(sigs: &'a mut Signatures, env: Env) -> Self {
        Walk { sigs, env, returned: Type::Unknown }
    }

    /// Walk a body and record what it returns
    fn function(mut self, key: &str, params: &[HirParam], ret: &Type, body: &[HirStmt]) -> Env {
        let known = self.sigs.params.get(key).cloned().unwrap_or_default();
        for (param, ty) in params.iter().zip(known) {
            self.env.insert(param.name.clone(), ty);
        }
        // Two passes, so a container filled inside a loop is known where it is read
        self.block(body);
        self.returned = Type::Unknown;
        self.block(body);
        if matches!(ret, Type::Unknown | Type::None) && is_known(&self.returned) {
            self.sigs.returns.insert(key.to_string(), self.returned.clone());
        }
        self.env
    }

    /// The class of an expression that holds one of this module's objects
    fn class_of(&mut self, expr: &HirExpr) -> Option<String> {
        match self.expr(expr) {
            Type::Custom(name) if self.sigs.classes.contains(&name) => Some(name),
            _ => None,
        }
    }

    /// Record that `object.attr` holds a value of type `ty`
    fn bind_field(&mut self, object: &HirExpr, attr: &str, ty: &Type) {
        if let Some(class) = self.class_of(object) {
            if let Some(old) = self.sigs.fields.get_mut(&format!("{class}.{attr}")) {
                *old = merge(old, ty);
            }
        }
    }

    fn attribute(&mut self, value: &HirExpr, attr: &str) -> Type {
        if let HirExpr::Var(name) = value {
            if name == "sys" && attr == "argv" {
                return Type::List(Box::new(Type::String));
            }
            if self.sigs.enums.contains(name) {
                return Type::Custom(name.clone());
            }
        }
        let Some(class) = self.class_of(value) else { return Type::Unknown };
        let key = format!("{class}.{attr}");
        let table = if self.sigs.properties.contains(&key) {
            &self.sigs.returns
        } else {
            &self.sigs.fields
        };
        table.get(&key).cloned().unwrap_or(Type::Unknown)
    }

    /// Merge argument types into the parameters of `key` and give its return type
    fn pass_args(&mut self, key: &str, types: &[Type]) -> Option<Type> {
        let params = self.sigs.params.get_mut(key)?;
        for (param, ty) in params.iter_mut().zip(types) {
            *param = merge(param, ty);
        }
        Some(self.sigs.returns.get(key).cloned().unwrap_or(Type::Unknown))
    }

    fn bind(&mut self, name: &str, ty: Type) {
        let old = self.env.get(name).cloned().unwrap_or(Type::Unknown);
        self.env.insert(name.to_string(), merge(&old, &ty));
    }

    fn bind_target(&mut self, target: &AssignTarget, ty: &Type) {
        match (target, ty) {
            (AssignTarget::Symbol(name), _) => self.bind(name, ty.clone()),
            (AssignTarget::Tuple(targets), Type::Tuple(types)) => {
                for (target, ty) in targets.iter().zip(types) {
                    self.bind_target(target, ty);
                }
            }
            (AssignTarget::Tuple(_), Type::Optional(inner)) => self.bind_target(target, inner),
            (AssignTarget::Index { base, index }, _) => {
                if let HirExpr::Var(name) = base.as_ref() {
                    let key = self.expr(index);
                    if matches!(self.env.get(name), Some(Type::Dict(..))) {
                        self.bind(name, Type::Dict(Box::new(key), Box::new(ty.clone())));
                    }
                }
            }
            (AssignTarget::Attribute { value, attr }, _) => self.bind_field(value, attr, ty),
            _ => {}
        }
    }

    fn block(&mut self, body: &[HirStmt]) {
        for stmt in body {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::Assign { target, value, type_annotation } => {
                let inferred = self.expr(value);
                let ty = type_annotation.clone().unwrap_or(inferred);
                self.bind_target(target, &ty);
            }
            HirStmt::Return(value) => {
                let ty = value.as_ref().map_or(Type::None, |v| self.expr(v));
                self.returned = merge(&self.returned, &ty);
            }
            HirStmt::Expr(e) => {
                self.expr(e);
            }
            HirStmt::For { target, iter, body } => {
                let ty = element_of(&self.expr(iter));
                self.bind_target(target, &ty);
                self.block(body);
            }
            other => self.compound(other),
        }
    }

    fn compound(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::If { condition, then_body, else_body } => {
                self.expr(condition);
                self.block(then_body);
                self.block(else_body.as_deref().unwrap_or_default());
            }
            HirStmt::While { condition, body } => {
                self.expr(condition);
                self.block(body);
            }
            HirStmt::With { body, .. } | HirStmt::Block(body) => self.block(body),
            HirStmt::Try { body, handlers, orelse, finalbody } => {
                self.block(body);
                for handler in handlers {
                    self.block(&handler.body);
                }
                self.block(orelse.as_deref().unwrap_or_default());
                self.block(finalbody.as_deref().unwrap_or_default());
            }
            _ => {}
        }
    }

    fn exprs(&mut self, items: &[HirExpr]) -> Vec<Type> {
        items.iter().map(|e| self.expr(e)).collect()
    }

    fn expr(&mut self, expr: &HirExpr) -> Type {
        match expr {
            HirExpr::Literal(lit) => literal_type(lit),
            HirExpr::Var(name) => self
                .env
                .get(name)
                .or_else(|| self.sigs.constants.get(name))
                .cloned()
                .unwrap_or(Type::Unknown),
            HirExpr::Binary { op, left, right } => {
                let (l, r) = (self.expr(left), self.expr(right));
                binary_type(op, l, r)
            }
            HirExpr::Unary { op, operand } => {
                let ty = self.expr(operand);
                if matches!(op, UnaryOp::Not) {
                    Type::Bool
                } else {
                    ty
                }
            }
            HirExpr::Call { func, args, .. } => self.call(func, args),
            HirExpr::MethodCall { object, method, args, .. } => self.method(object, method, args),
            HirExpr::Attribute { value, attr } => self.attribute(value, attr),
            other => self.container(other),
        }
    }

    fn container(&mut self, expr: &HirExpr) -> Type {
        match expr {
            HirExpr::Index { base, index } => {
                self.expr(index);
                match self.expr(base) {
                    Type::Dict(_, val) => *val,
                    Type::Tuple(items) => tuple_item(&items, index),
                    other => element_of(&other),
                }
            }
            HirExpr::Slice { base, .. } => self.expr(base),
            HirExpr::Borrow { expr, .. } => self.expr(expr),
            HirExpr::List(items) => {
                let ty = self.exprs(items).iter().fold(Type::Unknown, |a, b| merge(&a, b));
                Type::List(Box::new(ty))
            }
            HirExpr::Tuple(items) => Type::Tuple(self.exprs(items)),
            HirExpr::FString { parts } => self.fstring(parts),
            HirExpr::Dict(items) if items.is_empty() => {
                Type::Dict(Box::new(Type::Unknown), Box::new(Type::Unknown))
            }
            HirExpr::IfExpr { test, body, orelse } => {
                self.expr(test);
                let (a, b) = (self.expr(body), self.expr(orelse));
                merge(&a, &b)
            }
            _ => Type::Unknown,
        }
    }

    /// Calls written inside an f-string still tell us about parameters
    fn fstring(&mut self, parts: &[FStringPart]) -> Type {
        for part in parts {
            if let FStringPart::Expr(e) = part {
                self.expr(e);
            }
        }
        Type::String
    }

    /// `d[key].append(item)`: the dictionary holds lists of `item`
    fn append_to_entry(&mut self, object: &HirExpr, item: Type) {
        let HirExpr::Index { base, index } = object else { return };
        let HirExpr::Var(name) = base.as_ref() else { return };
        if matches!(self.env.get(name), Some(Type::Dict(..))) {
            let key = self.expr(index);
            let list = Type::List(Box::new(item));
            self.bind(name, Type::Dict(Box::new(key), Box::new(list)));
        }
    }

    fn call(&mut self, func: &str, args: &[HirExpr]) -> Type {
        let types = self.exprs(args);
        if self.sigs.classes.contains(func) {
            self.pass_args(&format!("{func}.__init__"), &types);
            return Type::Custom(func.to_string());
        }
        if let Some(returns) = self.pass_args(func, &types) {
            return returns;
        }
        let first = types.first().cloned().unwrap_or(Type::Unknown);
        match func {
            "int" | "len" => Type::Int,
            "float" => Type::Float,
            "str" | "input" => Type::String,
            "sorted" | "list" | "reversed" => Type::List(Box::new(element_of(&first))),
            "sum" => element_of(&first),
            "min" | "max" if types.len() == 1 => element_of(&first),
            "min" | "max" => types.iter().fold(Type::Unknown, |a, b| merge(&a, b)),
            "abs" => first,
            "round" if types.len() == 1 => Type::Int,
            "round" => Type::Float,
            _ => Type::Unknown,
        }
    }

    /// The dotted path of `expr` when it names part of a stubbed library
    fn library_path(&self, expr: &HirExpr) -> Option<String> {
        match expr {
            HirExpr::Var(name) => (self.sigs.libraries.contains(name)
                && !self.env.contains_key(name))
            .then(|| name.clone()),
            HirExpr::Attribute { value, attr } => {
                Some(format!("{}.{attr}", self.library_path(value)?))
            }
            _ => None,
        }
    }

    fn method(&mut self, object: &HirExpr, method: &str, args: &[HirExpr]) -> Type {
        if let Some(path) = self.library_path(object) {
            self.exprs(args);
            let key = format!("{path}.{method}");
            return self.sigs.returns.get(&key).cloned().unwrap_or(Type::Unknown);
        }
        let owner = self.expr(object);
        let types = self.exprs(args);
        let first = types.first().cloned().unwrap_or(Type::Unknown);
        if let Type::Custom(class) = &owner {
            if let Some(returns) = self.pass_args(&format!("{class}.{method}"), &types) {
                return returns;
            }
        }
        if matches!(object, HirExpr::Var(v) if v == "random") && method == "randint" {
            return Type::Int;
        }
        let pushed = match method {
            "append" => Some(first.clone()),
            "insert" => types.get(1).cloned(),
            _ => None,
        };
        if let Some(item) = pushed {
            let list = Type::List(Box::new(item));
            match object {
                HirExpr::Var(name) => {
                    self.bind(name, list);
                    return Type::Unknown;
                }
                HirExpr::Attribute { value, attr } => {
                    self.bind_field(value, attr, &list);
                    return Type::Unknown;
                }
                _ => {}
            }
        }
        if method == "append" {
            self.append_to_entry(object, first);
            return Type::Unknown;
        }
        match (method, owner) {
            ("strip" | "lstrip" | "rstrip" | "lower" | "upper" | "replace" | "join" | "read", _) => {
                Type::String
            }
            ("split" | "splitlines" | "readlines", _) => Type::List(Box::new(Type::String)),
            ("get", Type::Dict(_, val)) => {
                merge(&val, types.get(1).unwrap_or(&Type::Unknown))
            }
            ("items", Type::Dict(key, val)) => {
                Type::List(Box::new(Type::Tuple(vec![*key, *val])))
            }
            ("keys", Type::Dict(key, _)) => Type::List(key),
            ("values", Type::Dict(_, val)) => Type::List(val),
            _ => Type::Unknown,
        }
    }
}
