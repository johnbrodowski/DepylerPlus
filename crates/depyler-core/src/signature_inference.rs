//! Types for unannotated functions, carried from one function to another.
//!
//! Runs on the freshly built HIR, where the only concrete types are the ones
//! written in the Python source. It fills parameters from call sites, return
//! types from `return` statements, and the types of empty containers from their
//! later use. A type is written only once it is fully known.

use crate::hir::{
    AssignTarget, BinOp, FStringPart, HirExpr, HirFunction, HirModule, HirStmt, Literal, Type,
    UnaryOp,
};
use std::collections::HashMap;

/// Longest call chain the fixed point has to cross
const MAX_ROUNDS: usize = 6;

type Env = HashMap<String, Type>;

/// What is known about every function in the module
#[derive(Default, Clone, PartialEq)]
struct Signatures {
    params: HashMap<String, Vec<Type>>,
    returns: HashMap<String, Type>,
}

/// State while walking one function body
struct Walk<'a> {
    sigs: &'a mut Signatures,
    env: Env,
    returned: Type,
}

/// Fill in the unannotated parts of every function signature in `module`
pub fn infer_signatures(module: &mut HirModule) {
    let mut sigs = Signatures::default();
    for func in &module.functions {
        let params = func.params.iter().map(|p| p.ty.clone()).collect();
        sigs.params.insert(func.name.clone(), params);
        sigs.returns.insert(func.name.clone(), func.ret_type.clone());
    }
    let mut envs: Vec<Env> = Vec::new();
    for _ in 0..MAX_ROUNDS {
        let before = sigs.clone();
        envs = module.functions.iter().map(|f| walk_function(f, &mut sigs)).collect();
        if before == sigs {
            break;
        }
    }
    for (func, env) in module.functions.iter_mut().zip(envs) {
        apply(func, &env, &sigs);
    }
}

fn walk_function(func: &HirFunction, sigs: &mut Signatures) -> Env {
    let known = sigs.params.get(&func.name).cloned().unwrap_or_default();
    let env = func.params.iter().map(|p| p.name.clone()).zip(known).collect();
    let mut walk = Walk { sigs, env, returned: Type::Unknown };
    // Two passes, so a container filled inside a loop is known where it is read
    walk.block(&func.body);
    walk.returned = Type::Unknown;
    walk.block(&func.body);
    let returned = walk.returned.clone();
    if func.ret_type == Type::Unknown || func.ret_type == Type::None {
        if is_known(&returned) {
            walk.sigs.returns.insert(func.name.clone(), returned);
        }
    }
    walk.env
}

fn apply(func: &mut HirFunction, env: &Env, sigs: &Signatures) {
    if let Some(params) = sigs.params.get(&func.name) {
        for (param, ty) in func.params.iter_mut().zip(params) {
            if param.ty == Type::Unknown && is_known(ty) {
                param.ty = ty.clone();
            }
        }
    }
    if let Some(ret) = sigs.returns.get(&func.name) {
        if matches!(func.ret_type, Type::Unknown | Type::None) && is_known(ret) {
            func.ret_type = ret.clone();
        }
    }
    annotate_empty_containers(&mut func.body, env);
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

impl Walk<'_> {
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
            HirExpr::Var(name) => self.env.get(name).cloned().unwrap_or(Type::Unknown),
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
            HirExpr::Attribute { value, attr } => {
                if attr == "argv" && matches!(value.as_ref(), HirExpr::Var(v) if v == "sys") {
                    Type::List(Box::new(Type::String))
                } else {
                    Type::Unknown
                }
            }
            other => self.container(other),
        }
    }

    fn container(&mut self, expr: &HirExpr) -> Type {
        match expr {
            HirExpr::Index { base, index } => {
                self.expr(index);
                match self.expr(base) {
                    Type::Dict(_, val) => *val,
                    Type::Tuple(_) => Type::Unknown,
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
        if let Some(params) = self.sigs.params.get_mut(func) {
            for (param, ty) in params.iter_mut().zip(&types) {
                *param = merge(param, ty);
            }
            return self.sigs.returns.get(func).cloned().unwrap_or(Type::Unknown);
        }
        let first = types.first().cloned().unwrap_or(Type::Unknown);
        match func {
            "int" | "len" => Type::Int,
            "float" => Type::Float,
            "str" => Type::String,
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

    fn method(&mut self, object: &HirExpr, method: &str, args: &[HirExpr]) -> Type {
        let owner = self.expr(object);
        let types = self.exprs(args);
        let first = types.first().cloned().unwrap_or(Type::Unknown);
        if let (HirExpr::Var(name), "append") = (object, method) {
            self.bind(name, Type::List(Box::new(first)));
            return Type::Unknown;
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
