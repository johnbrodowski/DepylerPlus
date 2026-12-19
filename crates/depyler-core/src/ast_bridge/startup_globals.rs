//! A `global` name that is set once, from fixed values, while a program starts is a
//! constant written in an unusual place, so move it to the top of the module.

use anyhow::{bail, Result};
use rustpython_ast::{self as ast};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Every place a `global` name is given a value
#[derive(Default)]
struct Writes {
    /// Times each name is assigned, at module level or where it is declared `global`
    count: HashMap<String, usize>,
    /// `name = value` statements written directly in a function body that declares it
    direct: BTreeMap<String, ast::StmtAssign>,
    declared: BTreeSet<String>,
    /// Names a function or method gives a value to
    in_functions: BTreeSet<String>,
    /// Names declared `global` inside a class
    in_classes: BTreeSet<String>,
}

pub(super) fn lift(body: Vec<ast::Stmt>) -> Result<Vec<ast::Stmt>> {
    let mut writes = Writes::default();
    scan_functions(&body, &mut writes);
    if writes.declared.is_empty() {
        return Ok(body);
    }
    writes.in_functions = writes.count.keys().cloned().collect();
    count_writes(&body, &writes.declared.clone(), &mut writes);
    let lifted = order_constants(&body, &writes)?;
    let names: BTreeSet<String> = lifted.iter().filter_map(target_name).collect();
    let mut body = strip_functions(body, &names);
    body.extend(lifted.into_iter().map(ast::Stmt::Assign));
    Ok(body)
}

fn target_name(assign: &ast::StmtAssign) -> Option<String> {
    match assign.targets.as_slice() {
        [ast::Expr::Name(name)] => Some(name.id.to_string()),
        _ => None,
    }
}

/// The statement lists nested inside a statement, other than function and class bodies
fn blocks(stmt: &ast::Stmt) -> Vec<&[ast::Stmt]> {
    match stmt {
        ast::Stmt::If(s) => vec![&s.body, &s.orelse],
        ast::Stmt::For(s) => vec![&s.body, &s.orelse],
        ast::Stmt::While(s) => vec![&s.body, &s.orelse],
        ast::Stmt::With(s) => vec![&s.body],
        ast::Stmt::Try(s) => {
            let mut all: Vec<&[ast::Stmt]> = vec![&s.body, &s.orelse, &s.finalbody];
            for handler in &s.handlers {
                let ast::ExceptHandler::ExceptHandler(h) = handler;
                all.push(&h.body);
            }
            all
        }
        _ => Vec::new(),
    }
}

/// Visit each function and method, however deeply it is nested
fn scan_functions(body: &[ast::Stmt], writes: &mut Writes) {
    for stmt in body {
        match stmt {
            ast::Stmt::FunctionDef(f) => {
                let mut declared = BTreeSet::new();
                declarations(&f.body, &mut declared);
                for inner in &f.body {
                    let ast::Stmt::Assign(assign) = inner else { continue };
                    if let Some(name) = target_name(assign).filter(|n| declared.contains(n)) {
                        writes.direct.insert(name, assign.clone());
                    }
                }
                count_writes(&f.body, &declared, writes);
                writes.declared.extend(declared);
                scan_functions(&f.body, writes);
            }
            ast::Stmt::ClassDef(c) => {
                c.body.iter().for_each(|member| {
                    if let ast::Stmt::FunctionDef(method) = member {
                        declarations(&method.body, &mut writes.in_classes);
                    }
                });
                scan_functions(&c.body, writes);
            }
            other => blocks(other).into_iter().for_each(|b| scan_functions(b, writes)),
        }
    }
}

fn declarations(body: &[ast::Stmt], found: &mut BTreeSet<String>) {
    for stmt in body {
        if let ast::Stmt::Global(global) = stmt {
            found.extend(global.names.iter().map(|n| n.to_string()));
        }
        blocks(stmt).into_iter().for_each(|b| declarations(b, found));
    }
}

fn count_writes(body: &[ast::Stmt], names: &BTreeSet<String>, writes: &mut Writes) {
    for stmt in body {
        let targets: Vec<&ast::Expr> = match stmt {
            ast::Stmt::Assign(s) => s.targets.iter().collect(),
            ast::Stmt::AnnAssign(s) => vec![&s.target],
            ast::Stmt::AugAssign(s) => vec![&s.target],
            ast::Stmt::For(s) => vec![&s.target],
            ast::Stmt::With(s) => {
                s.items.iter().filter_map(|i| i.optional_vars.as_deref()).collect()
            }
            _ => Vec::new(),
        };
        for target in targets {
            stored_names(target, &mut |name| {
                if names.contains(name) {
                    *writes.count.entry(name.to_string()).or_default() += 1;
                }
            });
        }
        blocks(stmt).into_iter().for_each(|b| count_writes(b, names, writes));
    }
}

fn stored_names(target: &ast::Expr, found: &mut impl FnMut(&str)) {
    match target {
        ast::Expr::Name(n) => found(n.id.as_str()),
        ast::Expr::Tuple(t) => t.elts.iter().for_each(|e| stored_names(e, found)),
        ast::Expr::List(l) => l.elts.iter().for_each(|e| stored_names(e, found)),
        ast::Expr::Starred(s) => stored_names(&s.value, found),
        _ => {}
    }
}

/// Whether a value is built only from literals and the names in `known`
fn is_fixed(value: &ast::Expr, known: &BTreeSet<String>) -> bool {
    match value {
        ast::Expr::Constant(_) => true,
        ast::Expr::Name(n) => known.contains(n.id.as_str()),
        ast::Expr::BinOp(b) => is_fixed(&b.left, known) && is_fixed(&b.right, known),
        ast::Expr::UnaryOp(u) => is_fixed(&u.operand, known),
        ast::Expr::Tuple(t) => t.elts.iter().all(|e| is_fixed(e, known)),
        _ => false,
    }
}

/// The assignments to move, each after the ones it is built from
fn order_constants(body: &[ast::Stmt], writes: &Writes) -> Result<Vec<ast::StmtAssign>> {
    let mut known: BTreeSet<String> = body
        .iter()
        .filter_map(|s| match s {
            ast::Stmt::Assign(a) => target_name(a),
            _ => None,
        })
        .collect();
    // A name only read through `global` needs nothing moved
    let mut waiting: Vec<&String> = writes.in_functions.iter().collect();
    for name in &waiting {
        known.remove(*name);
    }
    let mut ordered = Vec::new();
    loop {
        let ready = waiting.iter().position(|name| {
            writes.count.get(*name) == Some(&1)
                && writes.direct.get(*name).is_some_and(|a| is_fixed(&a.value, &known))
        });
        let Some(index) = ready else { break };
        let name = waiting.remove(index);
        ordered.push(writes.direct[name].clone());
        known.insert(name.clone());
    }
    // In a plain function the statement has always been dropped, and callers rely on
    // that. In a class it could not be converted, so say which name is the reason.
    if let Some(name) = waiting.iter().find(|name| writes.in_classes.contains(**name)) {
        bail!(
            "`global {name}` is not supported yet: only a value set once, from fixed \
             values, while the program starts can be converted"
        );
    }
    Ok(ordered)
}

/// Remove the `global` statements and the assignments that were moved
fn strip_functions(body: Vec<ast::Stmt>, moved: &BTreeSet<String>) -> Vec<ast::Stmt> {
    body.into_iter()
        .map(|stmt| match stmt {
            ast::Stmt::FunctionDef(mut f) => {
                let mut declared = BTreeSet::new();
                declarations(&f.body, &mut declared);
                let gone = declared.intersection(moved).cloned().collect();
                f.body = strip_body(strip_functions(f.body, moved), &gone);
                ast::Stmt::FunctionDef(f)
            }
            ast::Stmt::ClassDef(mut c) => {
                c.body = strip_functions(c.body, moved);
                ast::Stmt::ClassDef(c)
            }
            other => other,
        })
        .collect()
}

fn strip_body(body: Vec<ast::Stmt>, gone: &BTreeSet<String>) -> Vec<ast::Stmt> {
    let range = body.first().map(ast::Ranged::range);
    let mut kept: Vec<ast::Stmt> = body
        .into_iter()
        .filter(|stmt| match stmt {
            ast::Stmt::Global(_) => false,
            ast::Stmt::Assign(a) => !target_name(a).is_some_and(|n| gone.contains(&n)),
            _ => true,
        })
        .collect();
    if let (true, Some(range)) = (kept.is_empty(), range) {
        kept.push(ast::Stmt::Pass(ast::StmtPass { range }));
    }
    kept
}
