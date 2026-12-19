//! Writes calls into a library's Rust stand-in the way its signatures take them:
//! borrowed where it borrows, cast to its number types, with left-out trailing
//! inputs filled with their defaults. A keyword input to a method that takes none,
//! as in `get_rect(center=at)`, becomes `get_rect().with_center(at)`.
//!
//! The stand-in is read from `<dir>/<library>/src/lib.rs`.

use crate::hir::{HirExpr, HirModule, HirStmt};
use depyler_hir::walk::{child_bodies_mut, expr_children_mut};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use syn::visit_mut::{self, VisitMut};
use syn::{parse_quote, Expr, FnArg, ImplItem, Item, Type};

/// Method names the standard library also uses. A receiver's type is not known
/// here, so calls to these are never touched.
const SHARED: &[&str] = &[
    "clone", "contains", "extend", "get", "insert", "join", "len", "map", "max", "min", "next",
    "pop", "push", "remove", "replace", "split", "sort", "iter",
];

#[derive(Default)]
struct Signatures {
    /// `library::module::function` to the types of its inputs
    functions: HashMap<String, Vec<Type>>,
    /// Method name to input types; `None` when two methods of a name differ
    methods: HashMap<String, Option<Vec<Type>>>,
    /// Type names the stand-ins declare, to the library that declares them
    types: HashMap<String, String>,
    /// The program's own methods, by name and number of inputs
    program: HashMap<(String, usize), Option<Vec<Type>>>,
    changed: bool,
}

/// The stand-ins found for `libraries`, or `None` when there is none
fn load<'a>(
    dir: &Path,
    libraries: impl Iterator<Item = &'a str>,
) -> Option<(Signatures, HashSet<String>)> {
    let mut signatures = Signatures::default();
    let mut read = HashSet::new();
    for library in libraries {
        let Ok(source) = std::fs::read_to_string(dir.join(library).join("src/lib.rs")) else {
            continue;
        };
        let Ok(layer) = syn::parse_file(&source) else { continue };
        signatures.collect(library, &layer.items);
        for item in &layer.items {
            if let Some(name) = declared_type(item) {
                signatures.types.insert(name, library.to_string());
            }
        }
        read.insert(library.to_string());
    }
    (!read.is_empty()).then_some((signatures, read))
}

/// Before conversion: turn keyword inputs into the stand-in's `with_` methods
pub(crate) fn chain_keywords(module: &mut HirModule, dir: &Path, libraries: &[String]) {
    let Some((mut signatures, _)) = load(dir, libraries.iter().map(String::as_str)) else { return };
    // A method of the program hides a library method of the same name
    for method in module.classes.iter().flat_map(|c| &c.methods) {
        signatures.methods.remove(&method.name);
    }
    for function in &mut module.functions {
        chain_body(&mut function.body, &signatures);
    }
    for method in module.classes.iter_mut().flat_map(|c| &mut c.methods) {
        chain_body(&mut method.body, &signatures);
    }
    chain_body(&mut module.top_level_stmts, &signatures);
}

fn chain_body(body: &mut [HirStmt], signatures: &Signatures) {
    for stmt in body {
        match stmt {
            HirStmt::Assign { value: e, .. }
            | HirStmt::Return(Some(e))
            | HirStmt::Expr(e)
            | HirStmt::If { condition: e, .. }
            | HirStmt::While { condition: e, .. }
            | HirStmt::For { iter: e, .. }
            | HirStmt::With { context: e, .. }
            | HirStmt::Assert { test: e, .. } => chain_expr(e, signatures),
            HirStmt::FunctionDef { body, .. } => chain_body(body, signatures),
            _ => {}
        }
        for child in child_bodies_mut(stmt) {
            chain_body(child, signatures);
        }
    }
}

fn chain_expr(expr: &mut HirExpr, signatures: &Signatures) {
    for child in expr_children_mut(expr) {
        chain_expr(child, signatures);
    }
    let HirExpr::MethodCall { object, method, args, kwargs } = expr else { return };
    let takes_none = matches!(signatures.methods.get(method), Some(Some(inputs)) if inputs.is_empty());
    let offered = |name: &String| signatures.methods.contains_key(&format!("with_{name}"));
    if !takes_none || !args.is_empty() || kwargs.is_empty() || !kwargs.iter().all(|k| offered(&k.0)) {
        return;
    }
    let mut chained = HirExpr::MethodCall {
        object: object.clone(),
        method: method.clone(),
        args: vec![],
        kwargs: vec![],
    };
    for (name, value) in std::mem::take(kwargs) {
        chained = HirExpr::MethodCall {
            object: Box::new(chained),
            method: format!("with_{name}"),
            args: vec![value],
            kwargs: vec![],
        };
    }
    *expr = chained;
}

/// Adapt the calls in `code`, or `None` when nothing has to change
pub(crate) fn adapt<'a>(
    code: &str,
    dir: &Path,
    libraries: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let (mut signatures, read) = load(dir, libraries)?;
    let mut program = syn::parse_file(code).ok()?;
    signatures.collect_program(&program.items, &read);
    // A name the program declares or imports is its own
    for item in &program.items {
        if let Some(name) = declared_type(item) {
            signatures.types.remove(&name);
        }
        if let Item::Use(import) = item {
            let text = quote::quote!(#import).to_string();
            let words: HashSet<&str> =
                text.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
            signatures.types.retain(|name, _| !words.contains(name.as_str()));
        }
    }
    signatures.visit_file_mut(&mut program);
    signatures.changed.then(|| quote::quote!(#program).to_string())
}

fn declared_type(item: &Item) -> Option<String> {
    let ident = match item {
        Item::Struct(s) => &s.ident,
        Item::Enum(e) => &e.ident,
        Item::Type(t) => &t.ident,
        Item::Trait(t) => &t.ident,
        _ => return None,
    };
    Some(ident.to_string())
}

fn inputs(signature: &syn::Signature) -> Vec<Type> {
    signature
        .inputs
        .iter()
        .filter_map(|input| match input {
            FnArg::Typed(typed) => Some((*typed.ty).clone()),
            FnArg::Receiver(_) => None,
        })
        .collect()
}

impl Signatures {
    fn collect(&mut self, path: &str, items: &[Item]) {
        for item in items {
            match item {
                Item::Fn(f) => {
                    let name = format!("{path}::{}", f.sig.ident);
                    self.functions.insert(name, inputs(&f.sig));
                }
                Item::Mod(module) => {
                    if let Some((_, items)) = &module.content {
                        self.collect(&format!("{path}::{}", module.ident), items);
                    }
                }
                Item::Impl(block) if block.trait_.is_none() => {
                    for member in &block.items {
                        let ImplItem::Fn(f) = member else { continue };
                        if f.sig.receiver().is_some() {
                            record(&mut self.methods, f.sig.ident.to_string(), inputs(&f.sig));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The program's own methods that borrow a library object. Their other
    /// inputs are left as they are.
    fn collect_program(&mut self, items: &[Item], libraries: &HashSet<String>) {
        for item in items {
            let Item::Impl(block) = item else { continue };
            for member in &block.items {
                let ImplItem::Fn(f) = member else { continue };
                let types: Vec<Type> = inputs(&f.sig)
                    .into_iter()
                    .map(|ty| if borrows_library(&ty, libraries) { ty } else { parse_quote!(_) })
                    .collect();
                let name = f.sig.ident.to_string();
                // A method of the program hides a library method of the same name
                self.methods.remove(&name);
                record(&mut self.program, (name, types.len()), types);
            }
        }
    }

    fn fit(&mut self, args: &mut syn::punctuated::Punctuated<Expr, syn::Token![,]>, want: &[Type]) {
        for (arg, ty) in args.iter_mut().zip(want) {
            if let Some(new) = fitted(arg, ty) {
                *arg = new;
                self.changed = true;
            }
        }
        while args.len() < want.len() {
            args.push(parse_quote!(Default::default()));
            self.changed = true;
        }
    }
}

/// Note the inputs under `key`; two different shapes leave nothing to go by
fn record<K: std::hash::Hash + Eq>(
    map: &mut HashMap<K, Option<Vec<Type>>>,
    key: K,
    types: Vec<Type>,
) {
    let text = |types: &[Type]| quote::quote!(#(#types),*).to_string();
    match map.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(Some(types));
        }
        Entry::Occupied(mut entry) => {
            if entry.get().as_ref().is_some_and(|old| text(old) != text(&types)) {
                entry.insert(None);
            }
        }
    }
}

fn borrows_library(ty: &Type, libraries: &HashSet<String>) -> bool {
    let Type::Reference(reference) = ty else { return false };
    let Type::Path(path) = reference.elem.as_ref() else { return false };
    path.path.segments.first().is_some_and(|s| libraries.contains(&s.ident.to_string()))
}

fn number(ty: &Type) -> Option<syn::Ident> {
    let Type::Path(path) = ty else { return None };
    let ident = path.path.get_ident()?;
    ["i32", "i64", "isize", "u8", "u32", "u64", "usize", "f32"]
        .iter()
        .any(|n| ident == n)
        .then(|| ident.clone())
}

/// `arg` rewritten for an input of type `ty`, if it has to change
fn fitted(arg: &Expr, ty: &Type) -> Option<Expr> {
    match ty {
        Type::Reference(reference) => {
            let literal = matches!(arg, Expr::Lit(l) if matches!(l.lit, syn::Lit::Str(_)));
            if literal || matches!(arg, Expr::Reference(_)) {
                None
            } else if reference.mutability.is_some() {
                Some(parse_quote!(&mut #arg))
            } else {
                Some(parse_quote!(&#arg))
            }
        }
        Type::Tuple(want) => {
            let Expr::Tuple(given) = arg else { return None };
            let mut new = given.clone();
            let mut changed = false;
            for (item, ty) in new.elems.iter_mut().zip(&want.elems) {
                if let Some(cast) = fitted(item, ty) {
                    *item = cast;
                    changed = true;
                }
            }
            changed.then(|| Expr::Tuple(new))
        }
        _ => {
            let kind = number(ty)?;
            let done = matches!(arg, Expr::Lit(_) | Expr::Cast(_));
            (!done).then(|| parse_quote!((#arg) as #kind))
        }
    }
}

impl VisitMut for Signatures {
    /// A library type written without its library, as from `x: lib.Name`
    fn visit_type_path_mut(&mut self, ty: &mut syn::TypePath) {
        visit_mut::visit_type_path_mut(self, ty);
        if ty.qself.is_some() || ty.path.segments.len() != 1 || ty.path.leading_colon.is_some() {
            return;
        }
        let Some(library) = self.types.get(&ty.path.segments[0].ident.to_string()) else { return };
        let library = syn::Ident::new(library, proc_macro2::Span::call_site());
        ty.path.segments.insert(0, library.into());
        self.changed = true;
    }

    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        visit_mut::visit_expr_mut(self, expr);
        match expr {
            Expr::Call(call) => {
                let Expr::Path(function) = call.func.as_ref() else { return };
                let name: Vec<String> =
                    function.path.segments.iter().map(|s| s.ident.to_string()).collect();
                if let Some(want) = self.functions.get(&name.join("::")).cloned() {
                    self.fit(&mut call.args, &want);
                }
            }
            Expr::MethodCall(call) => {
                let name = call.method.to_string();
                if SHARED.contains(&name.as_str()) {
                    return;
                }
                let own = self.program.get(&(name.clone(), call.args.len()));
                if let Some(Some(want)) = own.or_else(|| self.methods.get(&name)).cloned() {
                    self.fit(&mut call.args, &want);
                }
            }
            _ => {}
        }
    }
}
