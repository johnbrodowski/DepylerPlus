//! Multi-file local module bundler for `depyler-engine`.
//!
//! Resolves local sibling/package `.py` imports (`import mod`, `from mod import ...`,
//! `from .mod import ...`) in topological order and combines them into a single
//! self-contained Python source while preserving stdlib and stand-in library imports.

use crate::{line_of, Problem};
use rustpython_parser::ast::{Constant, Expr, Ranged, Stmt, Suite};
use rustpython_parser::Parse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Bundle `entry` together with any local `.py` modules it imports.
/// If `entry` has no local imports, returns its original source unchanged.
pub fn bundle_entry(entry: &Path) -> Result<String, Problem> {
    let entry_canon = std::fs::canonicalize(entry).unwrap_or_else(|_| entry.to_path_buf());
    let root_dir = entry_canon.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let mut visited = HashSet::new();
    let mut parts: Vec<String> = Vec::new();
    let mut had_local = false;
    collect_module(&entry_canon, &root_dir, true, &mut visited, &mut parts, &mut had_local)?;
    if !had_local {
        return std::fs::read_to_string(entry).map_err(|e| Problem { line: 0, what: e.to_string() });
    }
    Ok(parts.join("\n\n"))
}

fn resolve_local(root_dir: &Path, cur_dir: &Path, level: usize, module: &str) -> Option<PathBuf> {
    let mut base = if level > 0 {
        let mut d = cur_dir.to_path_buf();
        for _ in 1..level {
            if let Some(p) = d.parent() {
                d = p.to_path_buf();
            }
        }
        d
    } else {
        root_dir.to_path_buf()
    };
    if !module.is_empty() {
        for part in module.split('.') {
            base = base.join(part);
        }
    }
    let as_file = base.with_extension("py");
    if as_file.is_file() {
        return Some(std::fs::canonicalize(&as_file).unwrap_or(as_file));
    }
    let as_pkg = base.join("__init__.py");
    if as_pkg.is_file() {
        return Some(std::fs::canonicalize(&as_pkg).unwrap_or(as_pkg));
    }
    None
}

fn is_main_guard(stmt: &Stmt) -> bool {
    let Stmt::If(if_stmt) = stmt else { return false };
    let Expr::Compare(cmp) = &*if_stmt.test else { return false };
    let is_name_main = |e: &Expr| matches!(e, Expr::Name(n) if n.id.as_str() == "__name__");
    let is_str_main = |e: &Expr| matches!(e, Expr::Constant(c) if matches!(&c.value, Constant::Str(s) if s == "__main__"));
    cmp.comparators.len() == 1
        && ((is_name_main(&cmp.left) && is_str_main(&cmp.comparators[0]))
            || (is_str_main(&cmp.left) && is_name_main(&cmp.comparators[0])))
}

fn collect_module(
    path: &Path,
    root_dir: &Path,
    is_entry: bool,
    visited: &mut HashSet<PathBuf>,
    parts: &mut Vec<String>,
    had_local: &mut bool,
) -> Result<(), Problem> {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canon.clone()) {
        return Ok(());
    }
    let source = std::fs::read_to_string(&canon).map_err(|e| Problem { line: 0, what: format!("{}: {e}", canon.display()) })?;
    let tree = Suite::parse(&source, &canon.to_string_lossy())
        .map_err(|e| Problem { line: line_of(&source, e.offset.into()), what: e.error.to_string() })?;
    let cur_dir = canon.parent().unwrap_or(root_dir);

    let mut cut_ranges: Vec<(usize, usize)> = Vec::new();
    let mut extra_aliases: Vec<String> = Vec::new();
    let mut mod_prefixes: HashMap<String, ()> = HashMap::new();

    for stmt in &tree {
        let range = stmt.range();
        let (start, end): (usize, usize) = (usize::from(range.start()), usize::from(range.end()));
        match stmt {
            Stmt::Import(imp) => {
                let mut local_any = false;
                let mut kept: Vec<String> = Vec::new();
                for alias in &imp.names {
                    let mod_name = alias.name.as_str();
                    if let Some(target) = resolve_local(root_dir, cur_dir, 0, mod_name) {
                        local_any = true;
                        *had_local = true;
                        collect_module(&target, root_dir, false, visited, parts, had_local)?;
                        let bind = alias.asname.as_ref().map_or(mod_name, |a| a.as_str()).to_string();
                        mod_prefixes.insert(bind, ());
                    } else if let Some(asname) = &alias.asname {
                        kept.push(format!("{mod_name} as {asname}"));
                    } else {
                        kept.push(mod_name.to_string());
                    }
                }
                if local_any {
                    cut_ranges.push((start, end));
                    if !kept.is_empty() {
                        extra_aliases.push(format!("import {}", kept.join(", ")));
                    }
                }
            }
            Stmt::ImportFrom(imp) => {
                let level = imp.level.map_or(0, |l| l.to_usize());
                let mod_name = imp.module.as_ref().map_or("", |m| m.as_str());
                if let Some(target) = resolve_local(root_dir, cur_dir, level, mod_name) {
                    *had_local = true;
                    collect_module(&target, root_dir, false, visited, parts, had_local)?;
                    cut_ranges.push((start, end));
                    for alias in &imp.names {
                        if let Some(asname) = &alias.asname {
                            extra_aliases.push(format!("{asname} = {}", alias.name));
                        }
                    }
                } else if level > 0 && mod_name.is_empty() {
                    // `from . import foo`
                    let mut local_any = false;
                    for alias in &imp.names {
                        if let Some(target) = resolve_local(root_dir, cur_dir, level, alias.name.as_str()) {
                            local_any = true;
                            *had_local = true;
                            collect_module(&target, root_dir, false, visited, parts, had_local)?;
                            let bind = alias.asname.as_ref().unwrap_or(&alias.name).to_string();
                            mod_prefixes.insert(bind, ());
                        }
                    }
                    if local_any {
                        cut_ranges.push((start, end));
                    }
                }
            }
            _ if !is_entry && is_main_guard(stmt) => {
                cut_ranges.push((start, end));
            }
            _ => {}
        }
    }

    // Remove cut ranges from source cleanly
    cut_ranges.sort_by_key(|r| r.0);
    let mut cleaned = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for (s, e) in cut_ranges {
        if s >= cursor && e <= source.len() {
            cleaned.push_str(&source[cursor..s]);
            cursor = e;
        }
    }
    if cursor <= source.len() {
        cleaned.push_str(&source[cursor..]);
    }

    // Rewrite `mod_alias.symbol` -> `symbol` for `import local_mod [as mod_alias]`
    if !mod_prefixes.is_empty() {
        cleaned = strip_module_prefixes(&cleaned, &mod_prefixes);
    }

    let mut chunk = String::new();
    if !extra_aliases.is_empty() {
        chunk.push_str(&extra_aliases.join("\n"));
        chunk.push('\n');
    }
    chunk.push_str(cleaned.trim());
    if !chunk.is_empty() {
        parts.push(chunk);
    }
    Ok(())
}

fn strip_module_prefixes(src: &str, prefixes: &HashMap<String, ()>) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let n = bytes.len();
    while i < n {
        let ch = bytes[i];
        // Skip string literals
        if ch == b'"' || ch == b'\'' {
            let q = ch;
            out.push(q as char);
            i += 1;
            while i < n {
                let c = bytes[i];
                out.push(c as char);
                i += 1;
                if c == b'\\' && i < n {
                    out.push(bytes[i] as char);
                    i += 1;
                } else if c == q {
                    break;
                }
            }
            continue;
        }
        // Check identifier followed by `.`
        if (ch.is_ascii_alphabetic() || ch == b'_') && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_' || bytes[i - 1] == b'.')) {
            let start = i;
            while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            if prefixes.contains_key(ident) && i < n && bytes[i] == b'.' {
                i += 1; // skip the `.`
                continue;
            }
            out.push_str(ident);
            continue;
        }
        let c = src[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}
