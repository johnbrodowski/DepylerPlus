//! Writes the joined program, each module where Python first loads it.
//!
//! A module that only defines things can be written before the statement that
//! imports it. One that runs code cannot, when that statement is in a function
//! or a block: its code goes into a function that is called there, and that
//! does nothing the second time. A module whose own import fails is never
//! done, so the part before that import runs each time.

use super::*;
use std::cell::RefCell;

/// The joined program as far as it is written
#[derive(Default)]
pub(super) struct Output {
    source: String,
    lines: Vec<(usize, String, usize)>,
    line: usize,
    /// Modules that are written, and which of them have a function to call
    done: HashSet<usize>,
    lazy: HashSet<usize>,
    /// Modules that fail, whose function is written
    tried: HashSet<usize>,
    trying: Vec<usize>,
    /// Names that such a function gives their value
    late: HashSet<(usize, String)>,
    called: RefCell<HashSet<usize>>,
}

/// The code of a module that runs when it is loaded
#[derive(Default)]
struct Loader {
    body: Vec<(String, usize)>,
    names: HashSet<String>,
}

impl Output {
    pub fn finish(self, failures: Vec<Failure>) -> Linked {
        Linked { source: self.source, lines: self.lines, failures }
    }
}

/// Whether the module is loaded by then in any case
fn there(x: usize, out: &Output) -> bool {
    out.done.contains(&x) && !out.lazy.contains(&x)
}

fn done_name(m: usize) -> String {
    format!("loaded{MARK}{m}")
}
fn load_call(m: usize) -> String {
    format!("load{MARK}{m}()")
}
fn try_name(m: usize) -> String {
    format!("try_load{MARK}{m}")
}

/// The text one level further in, but for what is inside a string
fn indented(text: &str) -> String {
    use rustpython_parser::{lexer::lex, Mode, Tok};
    let strings: Vec<(usize, usize)> = lex(text, Mode::Module)
        .filter_map(Result::ok)
        .filter(|(tok, _)| matches!(tok, Tok::String { .. }))
        .map(|(_, range)| (usize::from(range.start()), usize::from(range.end())))
        .collect();
    let mut at = 0;
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        if !strings.iter().any(|(from, to)| *from < at && at < *to) && !line.trim().is_empty() {
            out.push_str("    ");
        }
        out.push_str(line);
        at += line.len();
    }
    out
}

impl Linker {
    fn push(&self, m: usize, out: &mut Output, text: &str, offset: usize) {
        out.lines.push((out.line + 1, self.modules[m].label.clone(), line_of(self.modules[m].source, offset as u32)));
        out.line += text.matches('\n').count() + 1;
        out.source.push_str(text);
        out.source.push('\n');
    }

    /// What the names a module has of itself are
    fn about(&self, m: usize, reach: &Reach, out: &mut Output) {
        let asks = |name: &str| {
            let reads = |u: &Use| matches!(u, Use::Name { chain, local: None, .. } if chain[0].0 == name);
            m != 0 && reach.uses.iter().any(|((of, _), uses)| *of == m && uses.iter().any(reads))
        };
        if asks("__name__") {
            self.push(m, out, &format!("__name__{MARK}{m} = \"{}\"", self.modules[m].name), 0);
        }
        if asks("__file__") {
            self.push(m, out, &format!("__file__{MARK}{m} = __file__(\"{}\")", self.modules[m].label.replace('\\', "/")), 0);
        }
    }

    /// Write a module that is loaded here, before what comes next
    pub(super) fn emit(&self, m: usize, reach: &Reach, names: &Names, out: &mut Output) -> Result<(), Problem> {
        if !out.done.insert(m) {
            return Ok(());
        }
        let module = &self.modules[m];
        self.about(m, reach, out);
        for (i, s) in module.body.iter().enumerate() {
            if matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
                let Some(import) = module.imports.get(&start_of(s)) else { continue };
                for x in import.aliases.iter().flat_map(|a| &a.loads) {
                    self.emit(*x, reach, names, out)?;
                }
                for call in self.calls(m, start_of(s), out) {
                    self.push(m, out, &call, start_of(s));
                }
                if let Some(text) = self.write_import(m, import, Some(names)) {
                    self.push(m, out, &text, start_of(s));
                }
                continue;
            }
            if !reach.kept.contains(&(m, i)) {
                continue;
            }
            self.emit_inner(m, i, reach, names, out)?;
            if !(m != 0 && is_text(s)) {
                let text = self.write(m, i, reach, names, out)?;
                self.push(m, out, &text, start_of(s));
            }
        }
        Ok(())
    }

    /// Write the modules that imports inside this statement load
    fn emit_inner(&self, m: usize, i: usize, reach: &Reach, names: &Names, out: &mut Output) -> Result<(), Problem> {
        for u in reach.uses.get(&(m, i)).into_iter().flatten() {
            let Use::Import { start, .. } = u else { continue };
            let Some(import) = self.modules[m].imports.get(start) else { continue };
            if self.noisy.contains(&(m, *start)) {
                self.try_all(&import.tried, reach, names, out)?;
                continue;
            }
            for x in import.aliases.iter().flat_map(|a| &a.loads) {
                if out.done.contains(x) {
                    continue;
                }
                if !self.quiet(*x, &mut HashSet::new()) && self.fails(*x, &mut HashSet::new()).is_some() {
                    return Err(self.problem(m, *start, format!("importing {}, which runs code and then fails", self.modules[*x].name)));
                }
                self.emit_early(*x, reach, names, out)?;
            }
        }
        Ok(())
    }

    /// Write a module before the place that loads it
    fn emit_early(&self, x: usize, reach: &Reach, names: &Names, out: &mut Output) -> Result<(), Problem> {
        if out.done.contains(&x) {
            Ok(())
        } else if self.quiet(x, &mut HashSet::new()) {
            self.emit(x, reach, names, out)
        } else {
            self.emit_lazy(x, reach, names, out)
        }
    }

    /// Write what the modules of an import that fails do until then; whether
    /// one of them is where it fails
    fn try_all(&self, tried: &[usize], reach: &Reach, names: &Names, out: &mut Output) -> Result<bool, Problem> {
        for x in tried {
            if there(*x, out) || out.trying.contains(x) {
                continue;
            }
            if self.fails(*x, &mut HashSet::new()).is_some() {
                self.emit_tried(*x, reach, names, out)?;
                return Ok(true);
            }
            self.emit_early(*x, reach, names, out)?;
        }
        Ok(false)
    }

    /// The functions to call for what an `import` statement loads
    pub(super) fn calls(&self, m: usize, start: usize, out: &Output) -> Vec<String> {
        let Some(import) = self.modules[m].imports.get(&start) else { return Vec::new() };
        let noisy = self.noisy.contains(&(m, start));
        let loads: Vec<usize> = if noisy { import.tried.clone() } else { import.aliases.iter().flat_map(|a| &a.loads).copied().collect() };
        self.calls_of(&loads, noisy, out)
    }

    fn calls_of(&self, loads: &[usize], noisy: bool, out: &Output) -> Vec<String> {
        let mut calls = Vec::new();
        for x in loads {
            let call = if out.lazy.contains(x) {
                out.called.borrow_mut().insert(*x);
                load_call(*x)
            } else if noisy && !out.trying.contains(x) && !there(*x, out) && self.fails(*x, &mut HashSet::new()).is_some() {
                calls.push(format!("{}()", try_name(*x)));
                break;
            } else {
                continue;
            };
            if !calls.contains(&call) {
                calls.push(call);
            }
        }
        calls
    }

    /// Write a module's definitions, and a function with the code it runs
    fn emit_lazy(&self, m: usize, reach: &Reach, names: &Names, out: &mut Output) -> Result<(), Problem> {
        out.done.insert(m);
        out.lazy.insert(m);
        self.about(m, reach, out);
        let mut loader = Loader::default();
        for i in 0..self.modules[m].body.len() {
            self.emit_part(m, i, false, &mut loader, reach, names, out)?;
        }
        if loader.body.is_empty() && !out.called.borrow().contains(&m) {
            out.lazy.remove(&m);
            return Ok(());
        }
        let name = done_name(m);
        self.push(m, out, &format!("{name} = False"), 0);
        loader.names.insert(name.clone());
        let first = [(format!("if {name}:\n    return"), 0), (format!("{name} = True"), 0)];
        loader.body.splice(0..0, first);
        self.push_loader(m, &format!("load{MARK}{m}"), loader, out);
        Ok(())
    }

    /// Write what a module does before its import that fails
    fn emit_tried(&self, m: usize, reach: &Reach, names: &Names, out: &mut Output) -> Result<(), Problem> {
        if !out.tried.insert(m) {
            return Ok(());
        }
        self.about(m, reach, out);
        out.trying.push(m);
        let mut loader = Loader::default();
        for i in 0..self.modules[m].body.len() {
            if self.emit_part(m, i, true, &mut loader, reach, names, out)? {
                break;
            }
        }
        out.trying.pop();
        if loader.body.is_empty() {
            loader.body.push(("pass".to_string(), 0));
        }
        self.push_loader(m, &try_name(m), loader, out);
        Ok(())
    }

    fn push_loader(&self, m: usize, name: &str, loader: Loader, out: &mut Output) {
        self.push(m, out, &format!("def {name}():"), 0);
        let mut given: Vec<String> = loader.names.into_iter().collect();
        given.sort();
        if !given.is_empty() {
            self.push(m, out, &format!("    global {}", given.join(", ")), 0);
        }
        for (text, offset) in loader.body {
            self.push(m, out, &indented(&text), offset);
        }
    }

    /// Write one statement of a module that is not loaded here: what defines
    /// something now, the rest into its function. `tried` is for a module that
    /// fails; whether this is where it does
    #[allow(clippy::too_many_arguments)]
    fn emit_part(&self, m: usize, i: usize, tried: bool, loader: &mut Loader, reach: &Reach, names: &Names, out: &mut Output) -> Result<bool, Problem> {
        let module = &self.modules[m];
        let s = &module.body[i];
        let at = start_of(s);
        let own = |n: &String| names.own.get(&(m, n.clone())).unwrap_or(n).clone();
        if matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
            let Some(import) = module.imports.get(&at) else { return Ok(false) };
            let loads: Vec<usize> = import.aliases.iter().flat_map(|a| &a.loads).copied().collect();
            let mut stops = false;
            if tried {
                stops = self.try_all(&loads, reach, names, out)?;
                let calls = self.calls_of(&loads, true, out);
                loader.body.extend(calls.into_iter().map(|c| (c, at)));
                let outside = loads.is_empty() && self.import_fails(m, s, &mut HashSet::new()).is_some();
                if stops || outside {
                    return Ok(true);
                }
            } else {
                for x in &loads {
                    self.emit_early(*x, reach, names, out)?;
                }
                loader.body.extend(self.calls_of(&loads, false, out).into_iter().map(|c| (c, at)));
            }
            let Some(text) = self.write_import(m, import, Some(names)) else { return Ok(stops) };
            let copies = self.copied(m, import);
            if copies.is_empty() {
                self.push(m, out, &text, at);
            } else {
                for (bind, ..) in copies {
                    loader.names.insert(own(&bind));
                    out.late.insert((m, bind));
                }
                loader.body.push((text, at));
            }
            return Ok(stops);
        }
        if !reach.kept.contains(&(m, i)) || is_text(s) {
            return Ok(false);
        }
        self.emit_inner(m, i, reach, names, out)?;
        let mut given = Vec::new();
        bound(s, &mut given);
        let again = given.iter().any(|n| out.late.contains(&(m, n.clone())));
        let waits = again || self.reads_late(m, s, out) || !self.quiet_statement(m, s, &mut HashSet::new());
        if !waits {
            let text = self.write(m, i, reach, names, out)?;
            self.push(m, out, &text, at);
            return Ok(false);
        }
        if given.iter().any(|n| defines(s, n)) {
            return Err(self.problem(m, at, format!("a definition that needs what {} does when it is imported, inside a function or block", module.name)));
        }
        for n in given {
            loader.names.insert(own(&n));
            out.late.insert((m, n));
        }
        loader.body.push((self.write(m, i, reach, names, out)?, at));
        Ok(false)
    }

    /// Whether the statement, when it runs, reads a name that gets its value
    /// only when a module is loaded
    fn reads_late(&self, m: usize, s: &'static Stmt, out: &Output) -> bool {
        let any = |list: &'static [Expr]| list.iter().any(|e| self.late_value(m, e, out));
        let defaults = |args: &'static ast::Arguments| params(args).iter().filter_map(|p| p.default).any(|d| self.late_value(m, d, out));
        match s {
            Stmt::FunctionDef(f) => any(&f.decorator_list) || defaults(&f.args),
            Stmt::AsyncFunctionDef(f) => any(&f.decorator_list) || defaults(&f.args),
            Stmt::ClassDef(c) => any(&c.decorator_list) || any(&c.bases) || c.body.iter().any(|s| self.reads_late(m, s, out)),
            Stmt::Assign(a) => self.late_value(m, &a.value, out),
            Stmt::AnnAssign(a) => a.value.as_deref().is_some_and(|v| self.late_value(m, v, out)),
            _ => blocks(s).into_iter().flatten().any(|s| self.reads_late(m, s, out)),
        }
    }

    fn late_value(&self, m: usize, e: X, out: &Output) -> bool {
        match e {
            Expr::Lambda(l) => params(&l.args).iter().filter_map(|p| p.default).any(|d| self.late_value(m, d, out)),
            Expr::Name(_) | Expr::Attribute(_) => {
                let Some(name) = crate::model::dotted(e) else { return parts(e).into_iter().any(|e| self.late_value(m, e, out)) };
                let mut pieces = name.split('.');
                let mut found = self.resolve(m, pieces.next().unwrap_or(""), 0);
                while let Some(Found::Module(x)) = found {
                    let Some(piece) = pieces.next() else { return false };
                    found = self.member(x, piece, 0);
                }
                matches!(found, Some(Found::Own(x, name)) if out.late.contains(&(x, name.clone())))
            }
            _ => parts(e).into_iter().any(|e| self.late_value(m, e, out)),
        }
    }

    /// What the modules of an import that fails need until then
    pub(super) fn reach_tried(&self, tried: &[usize], reach: &mut Reach) -> bool {
        for x in tried {
            if self.fails(*x, &mut HashSet::new()).is_none() {
                self.import_module(*x, reach);
                continue;
            }
            if !reach.tried.insert(*x) {
                return true;
            }
            for (i, s) in self.modules[*x].body.iter().enumerate() {
                if !matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
                    if !self.effect_free(*x, s) {
                        reach.work.push((*x, i));
                    }
                    continue;
                }
                let Some(import) = self.modules[*x].imports.get(&start_of(s)) else { continue };
                let loads: Vec<usize> = import.aliases.iter().flat_map(|a| &a.loads).copied().collect();
                if self.reach_tried(&loads, reach) || loads.is_empty() && self.import_fails(*x, s, &mut HashSet::new()).is_some() {
                    return true;
                }
                for (_, from, name) in self.copied(*x, import) {
                    self.need(from, &name, reach);
                }
            }
            return true;
        }
        false
    }
}

fn is_text(s: &Stmt) -> bool {
    matches!(s, Stmt::Expr(e) if matches!(*e.value, Expr::Constant(_)))
}
