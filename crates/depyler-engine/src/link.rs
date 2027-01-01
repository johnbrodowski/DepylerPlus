//! Joins a program and the local modules it imports into one source.
//!
//! Each module keeps its own names: where two would clash, one is renamed and
//! its printed form is restored afterwards. From an imported module only what
//! can be reached is taken. A statement that could do something when the module
//! is imported is always taken, in the order Python would run it, so that a
//! statement the converter cannot write stops the conversion instead of being
//! lost.

use crate::imports::{missing, missing_from, Failure, FAILED};
use crate::model::{comprehension, params, parts, targets, Body, Expr, Stmt, X};
use crate::{line_of, Problem};
use rustpython_parser::ast::{self, Constant, Ranged};
use rustpython_parser::Parse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Marks a renamed name; the digits after it are the module
pub const MARK: &str = "__dp";

/// The joined program
pub struct Linked {
    pub source: String,
    /// For each piece: its first line in `source`, its file (empty for the
    /// program itself) and its first line there
    lines: Vec<(usize, String, usize)>,
    /// Why the imports written as `FAILED` and a number fail
    pub failures: Vec<Failure>,
}

impl Linked {
    /// Say where in the program's own files a problem of the joined one is
    pub fn locate(&self, problem: Problem) -> Problem {
        let Some((start, file, original)) = self.lines.iter().rev().find(|(start, ..)| *start <= problem.line) else { return problem };
        let line = original + problem.line - start;
        let what = restore_name(&problem.what);
        Problem { line, what: if file.is_empty() { what } else { format!("in {file}: {what}") } }
    }
}

/// A name as it was written in its module
pub fn restore_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(MARK) {
        let after = &rest[at + MARK.len()..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        out.push_str(&rest[..at]);
        if digits == 0 {
            out.push_str(MARK);
        }
        rest = &after[digits..];
    }
    out.push_str(rest);
    out
}

/// What tells two classes of the same name apart. It is left as it is by
/// `restore`, unlike the name itself
pub fn identity(name: &str) -> String {
    name.replace(MARK, "~")
}

/// Give the string literals of the generated code the names as written
pub fn restore(code: &str) -> String {
    if !code.contains(MARK) {
        return code.to_string();
    }
    let bytes = code.as_bytes();
    let mut out = String::with_capacity(code.len());
    let (mut done, mut i) = (0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => i += code[i..].find('\n').unwrap_or(code.len() - i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i += code[i..].find("*/").map_or(code.len() - i, |e| e + 2),
            // a raw string has no escapes
            b'r' if matches!(bytes.get(i + 1), Some(b'"' | b'#')) && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_' || bytes[i - 1] == b'b') => {
                let hashes = bytes[i + 1..].iter().take_while(|b| **b == b'#').count();
                if bytes.get(i + 1 + hashes) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                let close = format!("\"{}", "#".repeat(hashes));
                let from = i + 2 + hashes;
                i = code[from..].find(&close).map_or(code.len(), |e| from + e + close.len());
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                out.push_str(&code[done..start]);
                out.push_str(&restore_name(&code[start..i]));
                done = i;
            }
            // a character, not a lifetime
            b'\'' if bytes.get(i + 1) == Some(&b'\\') => i += 3 + code[(i + 3).min(code.len())..].find('\'').unwrap_or(0) + 1,
            b'\'' => {
                let width = code[i + 1..].chars().next().map_or(1, char::len_utf8);
                i += if bytes.get(i + 1 + width) == Some(&b'\'') { width + 2 } else { 1 };
            }
            _ => i += 1,
        }
    }
    out.push_str(&code[done..]);
    out
}

/// What a name of a module stands for
#[derive(Clone, PartialEq)]
enum Raw {
    Own,
    Module(usize),
    From(usize, String),
    /// Something not among the program's files, by its full name
    External(String),
}

enum Found {
    Own(usize, String),
    Module(usize),
    External(usize, String),
    Builtin,
}

/// One name of an `import` statement
#[derive(Clone)]
struct Alias {
    bind: String,
    target: Raw,
    /// Modules of the program that this imports, outermost first
    loads: Vec<usize>,
    /// For what is not the program's: what to write after `import`, without `as`
    written: Option<String>,
}

#[derive(Clone)]
struct Import {
    /// `from <this> import`
    from: Option<String>,
    aliases: Vec<Alias>,
    stars: Vec<usize>,
    star_external: bool,
}

struct Module {
    name: String,
    label: String,
    source: &'static str,
    body: Body,
    package: bool,
    names: HashMap<String, Raw>,
    /// `__all__`, when written out
    all: Option<Vec<String>>,
    /// Which statements give each name of the module a value
    binds: HashMap<String, Vec<usize>>,
    /// Names whose value can change after the module is imported
    changing: HashSet<String>,
    imports: HashMap<usize, Import>,
    /// Imported names this module also assigns: the import takes a copy
    copies: HashSet<String>,
    /// Names a `from m import *` gave
    starred: HashSet<String>,
    /// `__all__` is changed in a way that cannot be read from the source
    all_unknown: bool,
    /// Where the imports are whose failure is caught
    caught: HashSet<usize>,
    /// All its names are known
    loaded: bool,
}

/// One thing a statement says that may have to be written differently
enum Use {
    /// A name of the module or of an import, with the attributes after it;
    /// each with where it ends
    /// `shown` marks one inside `{...=}`, whose source text gets printed
    Name { start: usize, chain: Vec<(String, usize)>, store: bool, local: Option<Raw>, shown: bool },
    /// The name in `def name` or `class name`
    Def { from: usize, name: String },
    /// An `import` inside a block or a function
    Import { start: usize, end: usize, in_function: bool },
    Global { start: usize, end: usize, names: Vec<String> },
    /// An annotation written as a string
    Quoted { start: usize, end: usize, text: String },
}

fn start_of(node: &impl Ranged) -> usize {
    node.range().start().into()
}
fn end_of(node: &impl Ranged) -> usize {
    node.range().end().into()
}

/// `if TYPE_CHECKING:` or `if __name__ == "__main__":` in an imported module:
/// never runs
fn never_runs(s: &Stmt) -> bool {
    let Stmt::If(x) = s else { return false };
    if !x.orelse.is_empty() {
        return false;
    }
    match &*x.test {
        Expr::Name(n) => n.id.as_str() == "TYPE_CHECKING",
        Expr::Attribute(a) => a.attr.as_str() == "TYPE_CHECKING",
        Expr::Compare(c) if c.comparators.len() == 1 && c.ops == [ast::CmpOp::Eq] => {
            let name = |e: &Expr| matches!(e, Expr::Name(n) if n.id.as_str() == "__name__");
            let main = |e: &Expr| matches!(e, Expr::Constant(c) if matches!(&c.value, Constant::Str(s) if s == "__main__"));
            name(&c.left) && main(&c.comparators[0]) || main(&c.left) && name(&c.comparators[0])
        }
        _ => false,
    }
}

/// The blocks inside a statement that run in the same scope
fn blocks(s: &'static Stmt) -> Vec<Body> {
    match s {
        Stmt::For(x) => vec![&x.body, &x.orelse],
        Stmt::AsyncFor(x) => vec![&x.body, &x.orelse],
        Stmt::While(x) => vec![&x.body, &x.orelse],
        Stmt::If(x) => vec![&x.body, &x.orelse],
        Stmt::With(x) => vec![&x.body],
        Stmt::AsyncWith(x) => vec![&x.body],
        Stmt::Try(x) => {
            let mut out: Vec<Body> = vec![&x.body];
            out.extend(x.handlers.iter().map(|ast::ExceptHandler::ExceptHandler(h)| h.body.as_slice()));
            out.push(&x.orelse);
            out.push(&x.finalbody);
            out
        }
        Stmt::Match(x) => x.cases.iter().map(|c| c.body.as_slice()).collect(),
        _ => Vec::new(),
    }
}

/// The names a statement gives a value in its own scope, `import` aside
fn bound(s: &'static Stmt, out: &mut Vec<String>) {
    match s {
        Stmt::FunctionDef(f) => out.push(f.name.to_string()),
        Stmt::AsyncFunctionDef(f) => out.push(f.name.to_string()),
        Stmt::ClassDef(c) => out.push(c.name.to_string()),
        Stmt::Assign(a) => a.targets.iter().for_each(|t| targets(t, out)),
        Stmt::AnnAssign(a) if a.value.is_some() => targets(&a.target, out),
        Stmt::AugAssign(a) => targets(&a.target, out),
        Stmt::For(x) => targets(&x.target, out),
        Stmt::With(x) => x.items.iter().filter_map(|i| i.optional_vars.as_deref()).for_each(|e| targets(e, out)),
        _ => {}
    }
    let value: Option<X> = match s {
        Stmt::If(x) => Some(&x.test),
        Stmt::While(x) => Some(&x.test),
        Stmt::Expr(x) => Some(&x.value),
        Stmt::Assign(x) => Some(&x.value),
        Stmt::AnnAssign(x) => x.value.as_deref(),
        Stmt::Return(x) => x.value.as_deref(),
        Stmt::For(x) => Some(&x.iter),
        _ => None,
    };
    value.into_iter().for_each(|e| walrus(e, out));
    blocks(s).into_iter().flatten().for_each(|s| bound(s, out));
}

/// Whether the statement holds a `def` or `class` of this name
fn defines(s: &'static Stmt, name: &str) -> bool {
    match s {
        Stmt::FunctionDef(f) => f.name.as_str() == name,
        Stmt::AsyncFunctionDef(f) => f.name.as_str() == name,
        Stmt::ClassDef(c) => c.name.as_str() == name,
        _ => blocks(s).into_iter().flatten().any(|s| defines(s, name)),
    }
}

/// The names `:=` gives a value
fn walrus(e: X, out: &mut Vec<String>) {
    if let Expr::NamedExpr(x) = e {
        targets(&x.target, out);
    }
    parts(e).into_iter().for_each(|e| walrus(e, out));
}

fn declared_global(body: Body, out: &mut HashSet<String>) {
    for s in body {
        match s {
            Stmt::Global(g) => out.extend(g.names.iter().map(|n| n.to_string())),
            Stmt::FunctionDef(f) => declared_global(&f.body, out),
            Stmt::ClassDef(c) => declared_global(&c.body, out),
            _ => blocks(s).into_iter().for_each(|b| declared_global(b, out)),
        }
    }
}

/// Every `import` statement, wherever it is
fn imports_in(body: Body, out: &mut Vec<&'static Stmt>) {
    for s in body {
        match s {
            Stmt::Import(_) | Stmt::ImportFrom(_) => out.push(s),
            Stmt::FunctionDef(f) => imports_in(&f.body, out),
            Stmt::AsyncFunctionDef(f) => imports_in(&f.body, out),
            Stmt::ClassDef(c) => imports_in(&c.body, out),
            _ => blocks(s).into_iter().for_each(|b| imports_in(b, out)),
        }
    }
}

fn literal_names(e: &Expr) -> Option<Vec<String>> {
    let items = match e {
        Expr::List(x) => &x.elts,
        Expr::Tuple(x) => &x.elts,
        _ => return None,
    };
    items.iter().map(|e| crate::model::text(e).map(str::to_string)).collect()
}

fn has_call_in(e: X) -> bool {
    matches!(e, Expr::Call(_)) || parts(e).into_iter().any(has_call_in)
}

/// How the meaning of a name from such an import starts
const FAILED_NAME: &str = "name __failed_import_";

struct Linker {
    root: PathBuf,
    libraries: Option<PathBuf>,
    failures: Vec<Failure>,
    /// A module or name of the program's own is not there
    lacks_own: bool,
    modules: Vec<Module>,
    ids: HashMap<String, usize>,
}

/// The module being loaded failed: say which file
fn at_file(label: &str, line: usize, what: impl Into<String>) -> Problem {
    let what = what.into();
    Problem { line, what: if label.is_empty() { what } else { format!("in {label}: {what}") } }
}

impl Linker {
    /// The file of a module, or the folder of a package without `__init__.py`
    fn file_of(&self, name: &str) -> Option<(Option<PathBuf>, bool)> {
        let path = name.split('.').fold(self.root.clone(), |p, part| p.join(part));
        let init = path.join("__init__.py");
        if init.is_file() {
            return Some((Some(init), true));
        }
        let file = path.with_extension("py");
        if file.is_file() {
            return Some((Some(file), false));
        }
        // a folder with no code in it does not hide a library of the same name
        let holds_code = std::fs::read_dir(&path).ok()?.flatten().any(|e| {
            let p = e.path();
            p.extension().is_some_and(|x| x == "py") || p.join("__init__.py").is_file()
        });
        holds_code.then_some((None, true))
    }

    /// Load the module and the packages it is in; `None` if it is not one of
    /// the program's
    fn chain(&mut self, name: &str) -> Result<Option<Vec<usize>>, Problem> {
        let mut out = Vec::new();
        let ends = name.match_indices('.').map(|(i, _)| i).chain([name.len()]);
        for end in ends {
            let part = &name[..end];
            let id = match self.ids.get(part) {
                Some(id) => *id,
                None => match self.standin(part).map(Ok).or_else(|| self.file_of(part).map(Err)) {
                    Some(Ok((source, package))) => self.load_text(part, format!("the stand-in for {part}"), source, package)?,
                    Some(Err((file, package))) => self.load(part, file.as_deref(), package)?,
                    None if out.is_empty() => return Ok(None),
                    None => return Err(at_file("", 1, format!("the module {part} is not among the program's files"))),
                },
            };
            out.push(id);
        }
        Ok(Some(out))
    }

    fn load(&mut self, name: &str, file: Option<&Path>, package: bool) -> Result<usize, Problem> {
        let label = match file {
            Some(f) if name != "__main__" => f.strip_prefix(&self.root).unwrap_or(f).to_string_lossy().replace('\\', "/"),
            _ => String::new(),
        };
        let source = match file {
            Some(f) => std::fs::read_to_string(f).map_err(|e| at_file(&label, 0, format!("{}: {e}", f.display())))?,
            None => String::new(),
        };
        self.load_text(name, label, &source, package)
    }

    /// The built-in module to use for `name`: for a library the engine stands
    /// in for, unless the program has a module of its own by that name
    fn standin(&self, name: &str) -> Option<(&'static str, bool)> {
        let (top, source, package) = match name {
            "typing_extensions" => ("typing_extensions", include_str!("standins/typing_extensions.py"), false),
            "dateutil" => ("dateutil", include_str!("standins/dateutil.py"), true),
            "dateutil.tz" => ("dateutil", include_str!("standins/dateutil_tz.py"), true),
            "dateutil.parser" => ("dateutil", include_str!("standins/dateutil_parser.py"), true),
            _ => return None,
        };
        let real = match self.file_of(top) {
            None => true,
            Some(_) if top == "dateutil" => ["tz/tz.py", "parser/_parser.py", "relativedelta.py", "rrule.py"].iter().all(|f| self.root.join(top).join(f).is_file()),
            Some((file, _)) => file.and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| t.contains("Super-special typing primitives")),
        };
        real.then_some((source, package))
    }

    fn load_text(&mut self, name: &str, label: String, source: &str, package: bool) -> Result<usize, Problem> {
        let source: &'static str = Box::leak(source.trim_start_matches('\u{feff}').to_string().into_boxed_str());
        let tree = ast::Suite::parse(source, "<module>").map_err(|e| at_file(&label, line_of(source, e.offset.into()), e.error.to_string()))?;
        let body: Body = Box::leak(tree.into_boxed_slice());
        let id = self.modules.len();
        let mut changing = HashSet::new();
        declared_global(body, &mut changing);
        let names = changing.iter().map(|n| (n.clone(), Raw::Own)).collect();
        self.modules.push(Module { name: name.to_string(), label, source, body, package, names, all: None, binds: HashMap::new(), changing, imports: HashMap::new(), copies: HashSet::new(), starred: HashSet::new(), all_unknown: false, caught: crate::imports::caught(body), loaded: false });
        self.ids.insert(name.to_string(), id);
        let mut sets: HashMap<String, usize> = HashMap::new();
        for (i, s) in body.iter().enumerate() {
            self.bind(id, i, s, &mut sets)?;
        }
        for (name, count) in sets {
            if count > 1 {
                self.modules[id].changing.insert(name);
            }
        }
        // a function or class cannot also be a variable holding an import
        let module = &self.modules[id];
        for name in &module.copies {
            let at = module.binds.get(name).into_iter().flatten().find(|i| defines(&module.body[**i], name));
            if let Some(i) = at {
                let line = line_of(module.source, start_of(&module.body[*i]) as u32);
                return Err(at_file(&module.label, line, format!("{name} is both imported and defined here")));
            }
        }
        // the imports inside functions and classes
        let mut inner = Vec::new();
        imports_in(body, &mut inner);
        for s in inner {
            if !self.modules[id].imports.contains_key(&start_of(s)) {
                let import = self.import(id, s)?;
                self.modules[id].imports.insert(start_of(s), import);
            }
        }
        self.modules[id].loaded = true;
        Ok(id)
    }

    /// What one top-level statement gives the module's names
    fn bind(&mut self, m: usize, index: usize, s: &'static Stmt, sets: &mut HashMap<String, usize>) -> Result<(), Problem> {
        if m != 0 && never_runs(s) {
            return Ok(());
        }
        let written = self.modules[m].source.get(start_of(s)..end_of(s)).unwrap_or("");
        let literal = match s {
            Stmt::Assign(a) => a.targets.len() == 1 && crate::model::name_of(&a.targets[0]) == Some("__all__") && literal_names(&a.value).is_some(),
            Stmt::AugAssign(a) => crate::model::name_of(&a.target) == Some("__all__") && literal_names(&a.value).is_some(),
            _ => false,
        };
        if !literal && written.contains("__all__") {
            self.modules[m].all_unknown = true;
        }
        match s {
            Stmt::Import(_) | Stmt::ImportFrom(_) => {
                let import = self.import(m, s)?;
                let line = line_of(self.modules[m].source, start_of(s) as u32);
                for star in &import.stars {
                    if self.modules[*star].all_unknown {
                        let what = format!("`import *` from {}, whose __all__ is changed as it runs", self.modules[*star].name);
                        return Err(at_file(&self.modules[m].label, line, what));
                    }
                    for name in self.exports(*star) {
                        self.give(m, line, &name, Raw::From(*star, name.clone()))?;
                        if !self.modules[m].copies.contains(&name) {
                            self.modules[m].starred.insert(name);
                        }
                    }
                }
                for a in import.aliases.iter().filter(|a| !a.bind.is_empty()) {
                    self.give(m, line, &a.bind, a.target.clone())?;
                    self.modules[m].starred.remove(&a.bind);
                }
                self.modules[m].imports.insert(start_of(s), import);
                return Ok(());
            }
            Stmt::Assign(a) if a.targets.len() == 1 && crate::model::name_of(&a.targets[0]) == Some("__all__") => {
                self.modules[m].all = literal_names(&a.value);
            }
            Stmt::AugAssign(a) if crate::model::name_of(&a.target) == Some("__all__") => {
                let more = literal_names(&a.value);
                let all = &mut self.modules[m].all;
                *all = all.take().zip(more).map(|(mut a, b)| {
                    a.extend(b);
                    a
                });
            }
            Stmt::FunctionDef(_) | Stmt::AsyncFunctionDef(_) | Stmt::ClassDef(_) => {}
            _ => {
                for block in blocks(s) {
                    for inner in block.iter().filter(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_))) {
                        self.bind(m, index, inner, sets)?;
                    }
                }
            }
        }
        let mut names = Vec::new();
        bound(s, &mut names);
        names.sort();
        names.dedup();
        for name in names {
            let imported = matches!(self.modules[m].names.get(&name), Some(Raw::From(..) | Raw::Module(_)));
            // what `import *` gave is simply replaced
            if imported && !self.modules[m].binds.contains_key(&name) && !self.modules[m].starred.contains(&name) {
                if matches!(self.modules[m].names.get(&name), Some(Raw::Module(_))) {
                    let line = line_of(self.modules[m].source, start_of(s) as u32);
                    return Err(at_file(&self.modules[m].label, line, format!("giving the imported module {name} another value")));
                }
                self.modules[m].copies.insert(name.clone());
                self.modules[m].changing.insert(name.clone());
            }
            *sets.entry(name.clone()).or_default() += 1;
            self.modules[m].names.insert(name.clone(), Raw::Own);
            self.modules[m].binds.entry(name).or_default().push(index);
        }
        Ok(())
    }

    /// What a name stands for, to tell whether two bindings mean the same
    fn origin(&self, raw: &Raw) -> String {
        let found = match raw {
            Raw::From(x, n) => self.member(*x, n, 0),
            Raw::Module(x) => Some(Found::Module(*x)),
            Raw::External(spec) => return spec.clone(),
            Raw::Own => None,
        };
        match found {
            Some(Found::Own(x, n)) => format!("{x} {n}"),
            Some(Found::Module(x)) => format!("{x}"),
            Some(Found::External(x, n)) => self.modules[x].names.get(&n).map(|r| self.origin(r)).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// An `import` gives the module's `name` a meaning. A name that means
    /// something else before that point becomes a variable, given a copy by
    /// each import in turn
    fn give(&mut self, m: usize, line: usize, name: &str, target: Raw) -> Result<(), Problem> {
        let old = self.modules[m].names.get(name).cloned();
        let copied = self.modules[m].copies.contains(name);
        match (&old, &target) {
            (None, _) => {}
            // the first of `try: import x / except: ...` stands
            (Some(Raw::External(spec)), new) if spec.starts_with(FAILED_NAME) => {
                if matches!(new, Raw::External(_)) {
                    return Ok(());
                }
            }
            (Some(Raw::External(_)), Raw::External(_)) => return Ok(()),
            // it fails, so the name keeps what it had
            (Some(Raw::From(..) | Raw::Module(_)), Raw::External(spec)) if spec.starts_with(FAILED_NAME) => return Ok(()),
            (Some(Raw::Own), Raw::External(_)) if !copied => {}
            (Some(old), new) if !copied && self.origin(old) == self.origin(new) => {}
            (Some(old), new) => {
                let value = |raw: &Raw| match raw {
                    Raw::Own => true,
                    Raw::From(x, n) => matches!(self.member(*x, n, 0), Some(Found::Own(..))),
                    _ => false,
                };
                if !value(old) || !value(new) {
                    return Err(at_file(&self.modules[m].label, line, format!("{name} means one thing and then, after an import, another")));
                }
                self.modules[m].copies.insert(name.to_string());
                self.modules[m].changing.insert(name.to_string());
                self.modules[m].names.insert(name.to_string(), Raw::Own);
                return Ok(());
            }
        }
        self.modules[m].names.insert(name.to_string(), target);
        Ok(())
    }

    /// What `from module import *` takes
    fn exports(&self, m: usize) -> Vec<String> {
        match &self.modules[m].all {
            Some(all) => all.clone(),
            None => {
                let mut out: Vec<String> = self.modules[m].names.keys().filter(|n| !n.starts_with('_')).cloned().collect();
                out.sort();
                out
            }
        }
    }

    /// The whole name of what `from ... import` takes from
    fn whole_name(&self, m: usize, x: &ast::StmtImportFrom) -> String {
        let level = x.level.map_or(0, |l| l.to_usize());
        let module = x.module.as_ref().map_or(String::new(), |m| m.to_string());
        if level == 0 {
            return module;
        }
        let here = &self.modules[m];
        let mut package: Vec<&str> = if m == 0 { Vec::new() } else { here.name.split('.').collect() };
        if !here.package {
            package.pop();
        }
        package.truncate(package.len().saturating_sub(level - 1));
        package.into_iter().chain(Some(module.as_str()).filter(|m| !m.is_empty())).collect::<Vec<_>>().join(".")
    }

    /// The module to report when `name` is in one of the program's packages,
    /// which has no such module; whether it is the program's at all
    fn own_module(&self, name: &str) -> (bool, Option<String>) {
        for (i, end) in name.match_indices('.').map(|(i, _)| i).chain([name.len()]).enumerate() {
            let part = &name[..end];
            if !self.ids.contains_key(part) && self.standin(part).is_none() && self.file_of(part).is_none() {
                return (i > 0, Some(part.to_string()).filter(|_| i > 0));
            }
        }
        (true, None)
    }

    /// Why importing the program's own module fails, if what it imports itself
    /// is not there
    fn fails(&self, x: usize, seen: &mut HashSet<usize>) -> Option<Failure> {
        if !seen.insert(x) {
            return None;
        }
        let module = &self.modules[x];
        for s in module.body.iter().filter(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_))) {
            let Some(import) = module.imports.get(&start_of(s)) else { continue };
            let inner = import.aliases.iter().flat_map(|a| &a.loads).find_map(|x| self.fails(*x, seen));
            let outer = || match s {
                _ if import.aliases.iter().all(|a| a.written.is_none()) && !import.star_external => None,
                Stmt::Import(i) => i.names.iter().filter(|a| !self.own_module(a.name.as_str()).0).find_map(|a| missing(a.name.as_str(), self.libraries.as_deref())),
                Stmt::ImportFrom(i) => missing_from(i.module.as_ref()?.as_str(), i.names.iter().map(|a| a.name.as_str()), self.libraries.as_deref()),
                _ => None,
            };
            if let Some(failure) = inner.or_else(outer) {
                return Some(failure);
            }
        }
        None
    }

    /// Why an import that the code around it is ready for fails, if it does
    fn failing(&mut self, m: usize, s: &'static Stmt) -> Result<Option<Failure>, Problem> {
        let libraries = self.libraries.clone();
        match s {
            // the converter takes such a list apart
            Stmt::Import(x) if x.names.len() > 1 && x.names.iter().all(|a| !self.own_module(a.name.as_str()).0) => Ok(None),
            Stmt::Import(x) => {
                for a in &x.names {
                    let name = a.name.as_str();
                    let failure = match self.own_module(name) {
                        (false, _) => missing(name, libraries.as_deref()),
                        (true, Some(part)) => {
                            self.lacks_own = true;
                            Some(Failure::no_module(&part))
                        }
                        (true, None) => self.chain(name)?.unwrap_or_default().into_iter().find_map(|x| self.fails(x, &mut HashSet::new())),
                    };
                    if failure.is_some() {
                        return Ok(failure);
                    }
                }
                Ok(None)
            }
            Stmt::ImportFrom(x) => {
                let relative = x.level.is_some_and(|l| l.to_u32() > 0);
                if relative && m == 0 {
                    return Ok(Some(Failure::no_parent()));
                }
                let full = self.whole_name(m, x);
                match self.own_module(&full) {
                    _ if full.is_empty() => return Ok(None),
                    (false, _) if relative => return Ok(Some(Failure::no_module(&full))),
                    (false, _) => return Ok(missing_from(&full, x.names.iter().map(|a| a.name.as_str()), libraries.as_deref())),
                    (true, Some(part)) => {
                        self.lacks_own = true;
                        return Ok(Some(Failure::no_module(&part)));
                    }
                    (true, None) => {}
                }
                let loads = self.chain(&full)?.unwrap_or_default();
                if let Some(failure) = loads.iter().find_map(|x| self.fails(*x, &mut HashSet::new())) {
                    return Ok(Some(failure));
                }
                let Some(source) = loads.last().copied() else { return Ok(None) };
                for name in x.names.iter().map(|a| a.name.as_str()).filter(|n| *n != "*" && !n.starts_with("__")) {
                    let from = &self.modules[source];
                    let open = !from.loaded || from.names.contains_key("__getattr__") || from.imports.values().any(|i| i.star_external);
                    if open || from.names.contains_key(name) {
                        continue;
                    }
                    let sub = format!("{full}.{name}");
                    if self.standin(&sub).is_none() && self.file_of(&sub).is_none() {
                        return Ok(Some(Failure::no_name(&full, name)));
                    }
                    let found = self.chain(&sub)?.unwrap_or_default().into_iter().find_map(|x| self.fails(x, &mut HashSet::new()));
                    if found.is_some() {
                        return Ok(found);
                    }
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// An import that fails, written so that the converter knows why
    fn failed(&mut self, s: &'static Stmt, failure: Failure) -> Import {
        let module = format!("{FAILED}{}", self.failures.len());
        self.failures.push(failure);
        let names: Vec<(String, String)> = match s {
            Stmt::Import(x) => x.names.iter().map(|a| {
                let first = a.name.split('.').next().unwrap_or("").to_string();
                (first.clone(), a.asname.as_ref().map_or(first, |n| n.to_string()))
            }).collect(),
            Stmt::ImportFrom(x) => x.names.iter().map(|a| (a.name.to_string(), a.asname.as_ref().unwrap_or(&a.name).to_string())).collect(),
            _ => Vec::new(),
        };
        let star_external = names.iter().any(|(name, _)| name == "*");
        let aliases = names.into_iter().filter(|(name, _)| name != "*").map(|(name, bind)| {
            Alias { bind, target: Raw::External(format!("name {module}.{name}")), loads: Vec::new(), written: Some(name) }
        });
        Import { aliases: aliases.collect(), from: Some(module), stars: Vec::new(), star_external }
    }

    fn import(&mut self, m: usize, s: &'static Stmt) -> Result<Import, Problem> {
        if self.modules[m].caught.contains(&start_of(s)) {
            if let Some(failure) = self.failing(m, s)? {
                return Ok(self.failed(s, failure));
            }
        }
        let mut out = Import { from: None, aliases: Vec::new(), stars: Vec::new(), star_external: false };
        let line = line_of(self.modules[m].source, start_of(s) as u32);
        match s {
            Stmt::Import(x) => {
                for a in &x.names {
                    let full = a.name.to_string();
                    let first = full.split('.').next().unwrap_or("").to_string();
                    let asname = a.asname.as_ref().map(|n| n.to_string());
                    let bind = asname.clone().unwrap_or_else(|| first.clone());
                    out.aliases.push(match self.chain(&full)? {
                        Some(loads) => {
                            let target = Raw::Module(if asname.is_some() { *loads.last().unwrap_or(&0) } else { loads[0] });
                            Alias { bind, target, loads, written: None }
                        }
                        None => {
                            let spec = if asname.is_some() { full.clone() } else { first };
                            Alias { bind, target: Raw::External(format!("module {spec}")), loads: Vec::new(), written: Some(full) }
                        }
                    });
                }
            }
            Stmt::ImportFrom(x) => {
                let level = x.level.map_or(0, |l| l.to_usize());
                let module = x.module.as_ref().map_or(String::new(), |m| m.to_string());
                let full = self.whole_name(m, x);
                let loads = if full.is_empty() { Some(Vec::new()) } else { self.chain(&full)? };
                let Some(loads) = loads else {
                    if level > 0 {
                        return Err(at_file(&self.modules[m].label, line, format!("the module {full} is not among the program's files")));
                    }
                    out.from = Some(module.clone());
                    for a in &x.names {
                        if a.name.as_str() == "*" {
                            out.star_external = true;
                            continue;
                        }
                        let bind = a.asname.as_ref().unwrap_or(&a.name).to_string();
                        let target = Raw::External(format!("name {module}.{}", a.name));
                        out.aliases.push(Alias { bind, target, loads: Vec::new(), written: Some(a.name.to_string()) });
                    }
                    return Ok(out);
                };
                let source = loads.last().copied();
                for a in &x.names {
                    let name = a.name.to_string();
                    if name == "*" {
                        out.stars.extend(source);
                        out.aliases.push(Alias { bind: String::new(), target: Raw::Own, loads: loads.clone(), written: None });
                        continue;
                    }
                    let bind = a.asname.as_ref().map_or_else(|| name.clone(), |n| n.to_string());
                    let mut loads = loads.clone();
                    let sub = if full.is_empty() { name.clone() } else { format!("{full}.{name}") };
                    let has = source.is_some_and(|s| self.modules[s].names.contains_key(&name));
                    let target = match (has, self.standin(&sub).map(|_| ()).or_else(|| self.file_of(&sub).map(|_| ()))) {
                        (false, Some(())) => {
                            let chain = self.chain(&sub)?.unwrap_or_default();
                            let id = *chain.last().unwrap_or(&0);
                            loads = chain;
                            Raw::Module(id)
                        }
                        _ => match source {
                            Some(s) => Raw::From(s, name.clone()),
                            None => return Err(at_file(&self.modules[m].label, line, format!("the module {sub} is not among the program's files"))),
                        },
                    };
                    out.aliases.push(Alias { bind, target, loads, written: None });
                }
                out.aliases.retain(|a| !a.bind.is_empty() || !a.loads.is_empty());
            }
            _ => {}
        }
        Ok(out)
    }

    fn resolve(&self, m: usize, name: &str, depth: usize) -> Option<Found> {
        match self.modules[m].names.get(name)? {
            _ if depth > 40 => None,
            Raw::Own => Some(Found::Own(m, name.to_string())),
            Raw::Module(x) => Some(Found::Module(*x)),
            Raw::External(_) => Some(Found::External(m, name.to_string())),
            Raw::From(x, n) => self.member(*x, n, depth + 1),
        }
    }

    /// `module.name`
    fn member(&self, m: usize, name: &str, depth: usize) -> Option<Found> {
        let sub = format!("{}.{name}", self.modules[m].name);
        self.resolve(m, name, depth).or_else(|| self.ids.get(&sub).map(|id| Found::Module(*id)))
    }

    /// What a use of a name reaches, and how many parts of the chain it takes
    fn follow(&self, m: usize, chain: &[(String, usize)], store: bool, local: &Option<Raw>) -> Result<(Found, usize), String> {
        let first = &chain[0].0;
        let mut found = match local {
            Some(Raw::Module(x)) => Found::Module(*x),
            Some(Raw::From(x, n)) => self.member(*x, n, 0).ok_or_else(|| format!("the module {} has no name {n}", self.modules[*x].name))?,
            _ => match self.resolve(m, first, 0) {
                Some(found) => found,
                None if matches!(self.modules[m].names.get(first), Some(Raw::From(..))) => return Err(format!("an imported module has no name {first}")),
                None => Found::Builtin,
            },
        };
        let mut used = 1;
        let mut through = false;
        while let Found::Module(x) = found {
            let module = &self.modules[x].name;
            let Some((next, _)) = chain.get(used) else { return Err(format!("the module {module} used as a value")) };
            found = self.member(x, next, 0).ok_or_else(|| {
                let lazy = if self.modules[x].names.contains_key("__getattr__") { " but what its __getattr__ makes, which is not supported" } else { "" };
                format!("the module {module} has no name {next}{lazy}")
            })?;
            used += 1;
            through = true;
        }
        if store && through && used == chain.len() {
            return Err(format!("setting {} on a module from outside it", chain[used - 1].0));
        }
        // a copy taken by `from m import x` would not follow later changes
        let copied = match (local, self.modules[m].names.get(first)) {
            (Some(Raw::From(..)), _) | (None, Some(Raw::From(..))) => true,
            _ => false,
        };
        if let Found::Own(x, name) = &found {
            if copied && !through && self.modules[*x].changing.contains(name) {
                return Err(format!("importing {name}, which changes later, by name"));
            }
        }
        Ok((found, used))
    }

    /// The full name a decorator or a called thing has
    fn full_name(&self, m: usize, e: &Expr) -> Option<String> {
        let written = crate::model::dotted(e)?;
        let (first, rest) = written.split_once('.').map_or((written.as_str(), None), |(a, b)| (a, Some(b)));
        let base = match self.modules[m].names.get(first) {
            None => first.to_string(),
            Some(Raw::External(spec)) => spec.split_once(' ').map_or(spec.as_str(), |s| s.1).to_string(),
            Some(_) => return None,
        };
        Some(rest.map_or(base.clone(), |r| format!("{base}.{r}")))
    }

    /// Whether working the value out can do nothing that shows
    fn pure(&self, m: usize, e: X) -> bool {
        let all = |items: &'static [Expr]| items.iter().all(|e| self.pure(m, e));
        match e {
            Expr::Constant(_) | Expr::Name(_) => true,
            Expr::Lambda(l) => params(&l.args).iter().filter_map(|p| p.default).all(|d| self.pure(m, d)),
            Expr::Tuple(x) => all(&x.elts),
            Expr::List(x) => all(&x.elts),
            Expr::Set(x) => x.elts.iter().all(|e| matches!(e, Expr::Constant(_))),
            Expr::Dict(x) => x.keys.iter().all(|k| matches!(k, Some(Expr::Constant(_)))) && all(&x.values),
            Expr::UnaryOp(x) => matches!(*x.operand, Expr::Constant(_)),
            Expr::BinOp(x) => match x.op {
                // `int | str`
                ast::Operator::BitOr => self.pure(m, &x.left) && self.pure(m, &x.right),
                ast::Operator::Add | ast::Operator::Sub | ast::Operator::Mult => matches!(*x.left, Expr::Constant(_)) && matches!(*x.right, Expr::Constant(_)),
                _ => false,
            },
            // reading from an object may run a property of its class
            Expr::Attribute(a) => self.namespace(m, &a.value),
            Expr::Subscript(x) => {
                let kind = self.full_name(m, &x.value).unwrap_or_default();
                let generic = kind.starts_with("typing.") || kind.starts_with("collections.abc.") || matches!(kind.as_str(), "list" | "dict" | "tuple" | "set" | "type");
                generic && self.pure(m, &x.slice)
            }
            Expr::Call(c) => {
                let called = self.full_name(m, &c.func).unwrap_or_default();
                // of values written out, these run none of the program's code
                if matches!(called.as_str(), "range" | "hash" | "re.compile") {
                    let written = |a: X| matches!(a, Expr::Constant(_)) || matches!(a, Expr::Attribute(x) if self.full_name(m, &x.value).as_deref() == Some("re")) || matches!(a, Expr::Call(c) if self.full_name(m, &c.func).as_deref() == Some("range")) && self.pure(m, a);
                    return c.keywords.is_empty() && c.args.iter().all(written);
                }
                let harmless = matches!(
                    called.as_str(),
                    "typing.TypeVar" | "typing.NewType" | "logging.getLogger" | "collections.namedtuple" | "object" | "set" | "dict" | "list" | "tuple" | "frozenset" | "property" | "staticmethod" | "classmethod"
                );
                // a container built from a generator runs it
                let simple = |a: X| matches!(a, Expr::Constant(_) | Expr::Name(_) | Expr::Tuple(_) | Expr::List(_)) && self.pure(m, a);
                harmless && c.args.iter().all(simple) && c.keywords.iter().all(|k| self.pure(m, &k.value))
            }
            _ => false,
        }
    }

    /// Whether `e` names a module or a class, or something outside the program
    fn namespace(&self, m: usize, e: &Expr) -> bool {
        let Some(name) = crate::model::dotted(e) else { return false };
        let mut pieces = name.split('.');
        let mut found = self.resolve(m, pieces.next().unwrap_or(""), 0).unwrap_or(Found::Builtin);
        for piece in pieces {
            found = match found {
                Found::Module(x) => match self.member(x, piece, 0) {
                    Some(found) => found,
                    None => return false,
                },
                Found::Own(..) => return false,
                other => other,
            };
        }
        match found {
            Found::Own(x, class) => self.modules[x].binds.get(&class).into_iter().flatten().all(|i| matches!(self.modules[x].body[*i], Stmt::ClassDef(_))),
            _ => true,
        }
    }

    fn pure_decorator(&self, m: usize, d: X) -> bool {
        if let Expr::Attribute(a) = d {
            if matches!(a.attr.as_str(), "setter" | "deleter") {
                return true;
            }
        }
        let (name, args) = match d {
            Expr::Call(c) => (&*c.func, c.args.iter().chain(c.keywords.iter().map(|k| &k.value)).collect::<Vec<X>>()),
            other => (other, Vec::new()),
        };
        let name = self.full_name(m, name).unwrap_or_default();
        let known = matches!(
            name.as_str(),
            "property" | "staticmethod" | "classmethod" | "functools.lru_cache" | "functools.cache" | "functools.total_ordering"
                | "functools.singledispatch" | "functools.cached_property" | "functools.wraps" | "contextlib.contextmanager"
                | "abc.abstractmethod" | "dataclasses.dataclass" | "typing.overload" | "typing.final" | "typing.runtime_checkable"
        );
        known && args.into_iter().all(|a| self.pure(m, a))
    }

    /// The function this one is registered with, if that one is a
    /// `functools.singledispatch` of the same module
    fn registered_with(&self, m: usize, s: &'static Stmt) -> Option<String> {
        let Stmt::FunctionDef(f) = s else { return None };
        let [decorator] = f.decorator_list.as_slice() else { return None };
        let target = match decorator {
            Expr::Call(c) => &*c.func,
            other => other,
        };
        let Expr::Attribute(a) = target else { return None };
        let name = crate::model::name_of(&a.value).filter(|_| a.attr.as_str() == "register")?;
        let single = self.modules[m].binds.get(name)?.iter().any(|i| match &self.modules[m].body[*i] {
            Stmt::FunctionDef(f) => f.decorator_list.iter().any(|d| self.full_name(m, d).as_deref() == Some("functools.singledispatch")),
            _ => false,
        });
        single.then(|| name.to_string())
    }

    /// Whether a subclass of this class runs code of the program's when made
    fn hooked(&self, m: usize, base: &Expr, depth: usize) -> bool {
        let Some(name) = crate::model::dotted(base) else { return false };
        let mut pieces = name.split('.');
        let mut found = self.resolve(m, pieces.next().unwrap_or(""), 0);
        for piece in pieces {
            found = match found {
                Some(Found::Module(x)) => self.member(x, piece, 0),
                other => other,
            };
        }
        let Some(Found::Own(x, class)) = found else { return false };
        let module = &self.modules[x];
        depth > 40
            || module.binds.get(&class).into_iter().flatten().any(|i| {
                let Stmt::ClassDef(c) = &module.body[*i] else { return false };
                let hook = c.body.iter().any(|s| matches!(s, Stmt::FunctionDef(f) if f.name.as_str() == "__init_subclass__"));
                let meta = c.keywords.iter().any(|k| !self.abc_meta(x, k));
                hook || meta || c.bases.iter().any(|b| self.hooked(x, b, depth + 1))
            })
    }

    fn abc_meta(&self, m: usize, k: &'static ast::Keyword) -> bool {
        k.arg.as_ref().is_some_and(|a| a.as_str() == "metaclass") && self.full_name(m, &k.value).as_deref() == Some("abc.ABCMeta")
    }

    /// Whether leaving the statement out, when nothing uses what it defines,
    /// changes nothing
    fn effect_free(&self, m: usize, s: &'static Stmt) -> bool {
        if never_runs(s) {
            return true;
        }
        match s {
            Stmt::Pass(_) => true,
            Stmt::Expr(e) => matches!(*e.value, Expr::Constant(_)),
            Stmt::FunctionDef(f) => {
                let decorators = self.registered_with(m, s).is_some() || f.decorator_list.iter().all(|d| self.pure_decorator(m, d));
                let defaults = params(&f.args).iter().all(|p| p.default.is_none_or(|d| self.pure(m, d)) && !p.ann.is_some_and(has_call_in));
                decorators && defaults
            }
            Stmt::ClassDef(c) => {
                c.decorator_list.iter().all(|d| self.pure_decorator(m, d))
                    && c.bases.iter().all(|b| self.pure(m, b) && !self.hooked(m, b, 0))
                    && c.keywords.iter().all(|k| self.abc_meta(m, k))
                    && c.body.iter().all(|s| !matches!(s, Stmt::If(_)) && self.effect_free(m, s))
            }
            Stmt::Assign(a) => {
                let plain = a.targets.iter().all(|t| matches!(t, Expr::Name(_)));
                plain && (self.pure(m, &a.value) || a.targets.iter().any(|t| crate::model::name_of(t) == Some("__all__")) && literal_names(&a.value).is_some())
            }
            Stmt::AnnAssign(a) => matches!(*a.target, Expr::Name(_)) && a.value.as_deref().is_none_or(|v| self.pure(m, v)),
            Stmt::AugAssign(a) => crate::model::name_of(&a.target) == Some("__all__") && literal_names(&a.value).is_some(),
            _ => false,
        }
    }
}

/// Walks one top-level statement, noting the names that reach outside it
struct Scan<'a> {
    module: &'a Module,
    /// Inner scopes: whether it is a class, and its names
    scopes: Vec<(bool, HashMap<String, Option<Raw>>)>,
    uses: Vec<Use>,
}

impl Scan<'_> {
    /// `None` when the name belongs to an inner scope and is left alone
    fn lookup(&self, name: &str) -> Option<Option<Raw>> {
        for (depth, (class, names)) in self.scopes.iter().enumerate().rev() {
            // a class body is not seen from the functions inside it
            if *class && depth + 1 != self.scopes.len() {
                continue;
            }
            if let Some(local) = names.get(name) {
                return local.clone().map(Some);
            }
        }
        Some(None)
    }

    fn note(&mut self, start: usize, chain: Vec<(String, usize)>, store: bool) {
        // a name given a value in a class body is an attribute of the class
        if store && chain.len() == 1 && self.scopes.last().is_some_and(|s| s.0) {
            return;
        }
        if let Some(local) = self.lookup(&chain[0].0) {
            self.uses.push(Use::Name { start, chain, store, local, shown: false });
        }
    }

    fn expr(&mut self, e: X) {
        if let Some((elts, generators)) = comprehension(e) {
            let mut hidden = HashMap::new();
            for (i, g) in generators.iter().enumerate() {
                if i == 0 {
                    self.expr(&g.iter);
                }
                let mut names = Vec::new();
                targets(&g.target, &mut names);
                hidden.extend(names.into_iter().map(|n| (n, None)));
            }
            self.scopes.push((false, hidden));
            for (i, g) in generators.iter().enumerate() {
                if i > 0 {
                    self.expr(&g.iter);
                }
                self.expr(&g.target);
                g.ifs.iter().for_each(|x| self.expr(x));
            }
            elts.into_iter().for_each(|x| self.expr(x));
            self.scopes.pop();
            return;
        }
        match e {
            Expr::Name(n) => self.note(start_of(e), vec![(n.id.to_string(), end_of(e))], !matches!(n.ctx, ast::ExprContext::Load)),
            Expr::Attribute(a) => {
                let mut chain = Vec::new();
                let mut inner = e;
                while let Expr::Attribute(x) = inner {
                    chain.push((x.attr.to_string(), end_of(inner)));
                    inner = &x.value;
                }
                let Expr::Name(n) = inner else { return self.expr(&a.value) };
                chain.push((n.id.to_string(), end_of(inner)));
                chain.reverse();
                self.note(start_of(inner), chain, !matches!(a.ctx, ast::ExprContext::Load));
            }
            Expr::Lambda(l) => {
                let list = params(&l.args);
                list.iter().filter_map(|p| p.default).for_each(|d| self.expr(d));
                self.scopes.push((false, list.into_iter().map(|p| (p.name, None)).collect()));
                self.expr(&l.body);
                self.scopes.pop();
            }
            Expr::FormattedValue(x) => {
                let mark = self.uses.len();
                parts(e).into_iter().for_each(|x| self.expr(x));
                let after = self.module.source.get(end_of(&*x.value)..).unwrap_or("").trim_start();
                if after.starts_with('=') && !after.starts_with("==") {
                    for u in &mut self.uses[mark..] {
                        if let Use::Name { shown, .. } = u {
                            *shown = true;
                        }
                    }
                }
            }
            _ => parts(e).into_iter().for_each(|x| self.expr(x)),
        }
    }

    fn annotation(&mut self, e: X) {
        match e {
            Expr::Constant(c) => {
                if let Constant::Str(text) = &c.value {
                    self.uses.push(Use::Quoted { start: start_of(e), end: end_of(e), text: text.clone() });
                }
            }
            // what `Literal[...]` holds is not a type
            Expr::Subscript(x) if crate::model::dotted(&x.value).is_some_and(|n| n.ends_with("Literal")) => self.expr(&x.value),
            Expr::Subscript(x) => {
                self.annotation(&x.value);
                self.annotation(&x.slice);
            }
            Expr::Tuple(x) => x.elts.iter().for_each(|x| self.annotation(x)),
            Expr::List(x) => x.elts.iter().for_each(|x| self.annotation(x)),
            Expr::BinOp(x) => {
                self.annotation(&x.left);
                self.annotation(&x.right);
            }
            other => self.expr(other),
        }
    }

    /// The names that are a function's own, with what its local imports mean
    fn own_names(&self, args: &'static ast::Arguments, body: Body) -> HashMap<String, Option<Raw>> {
        let mut names = Vec::new();
        body.iter().for_each(|s| bound(s, &mut names));
        let mut out: HashMap<String, Option<Raw>> = names.into_iter().chain(params(args).into_iter().map(|p| p.name)).map(|n| (n, None)).collect();
        let mut imports = Vec::new();
        local_imports(body, &mut imports);
        for s in imports {
            for a in self.module.imports.get(&start_of(s)).into_iter().flat_map(|i| &i.aliases) {
                let target = match &a.target {
                    Raw::External(_) | Raw::Own => None,
                    other => Some(other.clone()),
                };
                out.insert(a.bind.clone(), target);
            }
        }
        let mut global = HashSet::new();
        declared_here(body, &mut global);
        out.retain(|name, _| !global.contains(name));
        out
    }

    fn function(&mut self, s: &'static Stmt, decorators: &'static [Expr], args: &'static ast::Arguments, returns: Option<X>, body: Body) {
        decorators.iter().for_each(|d| self.expr(d));
        for p in params(args) {
            p.default.into_iter().for_each(|d| self.expr(d));
            p.ann.into_iter().for_each(|a| self.annotation(a));
        }
        returns.into_iter().for_each(|r| self.annotation(r));
        let names = self.own_names(args, body);
        let _ = s;
        self.scopes.push((false, names));
        body.iter().for_each(|s| self.stmt(s));
        self.scopes.pop();
    }

    fn def_name(&mut self, s: &'static Stmt, decorators: &'static [Expr], name: &str) {
        if self.scopes.is_empty() {
            let from = decorators.last().map_or(start_of(s), end_of).max(start_of(s));
            self.uses.push(Use::Def { from, name: name.to_string() });
        }
    }

    fn stmt(&mut self, s: &'static Stmt) {
        match s {
            Stmt::FunctionDef(f) => {
                self.def_name(s, &f.decorator_list, f.name.as_str());
                self.function(s, &f.decorator_list, &f.args, f.returns.as_deref(), &f.body);
            }
            Stmt::AsyncFunctionDef(f) => {
                self.def_name(s, &f.decorator_list, f.name.as_str());
                self.function(s, &f.decorator_list, &f.args, f.returns.as_deref(), &f.body);
            }
            Stmt::ClassDef(c) => {
                self.def_name(s, &c.decorator_list, c.name.as_str());
                c.decorator_list.iter().chain(&c.bases).for_each(|e| self.expr(e));
                c.keywords.iter().for_each(|k| self.expr(&k.value));
                self.scopes.push((true, HashMap::new()));
                for inner in &c.body {
                    self.stmt(inner);
                    let mut names = Vec::new();
                    bound(inner, &mut names);
                    if let Some((_, scope)) = self.scopes.last_mut() {
                        scope.extend(names.into_iter().map(|n| (n, None)));
                    }
                }
                self.scopes.pop();
            }
            Stmt::Import(_) | Stmt::ImportFrom(_) => {
                let in_function = self.scopes.iter().any(|s| !s.0);
                self.uses.push(Use::Import { start: start_of(s), end: end_of(s), in_function });
            }
            Stmt::Global(g) => {
                let names = g.names.iter().map(|n| n.to_string()).collect();
                self.uses.push(Use::Global { start: start_of(s), end: end_of(s), names });
            }
            Stmt::Return(x) => x.value.iter().for_each(|e| self.expr(e)),
            Stmt::Delete(x) => x.targets.iter().for_each(|e| self.expr(e)),
            Stmt::Assign(x) => {
                self.expr(&x.value);
                x.targets.iter().for_each(|e| self.expr(e));
            }
            Stmt::AugAssign(x) => {
                self.expr(&x.value);
                self.expr(&x.target);
            }
            Stmt::AnnAssign(x) => {
                self.annotation(&x.annotation);
                x.value.iter().for_each(|e| self.expr(e));
                self.expr(&x.target);
            }
            Stmt::For(x) => {
                self.expr(&x.iter);
                self.expr(&x.target);
            }
            Stmt::AsyncFor(x) => {
                self.expr(&x.iter);
                self.expr(&x.target);
            }
            Stmt::While(x) => self.expr(&x.test),
            Stmt::If(x) => self.expr(&x.test),
            Stmt::With(x) => {
                for item in &x.items {
                    self.expr(&item.context_expr);
                    item.optional_vars.iter().for_each(|e| self.expr(e));
                }
            }
            Stmt::AsyncWith(x) => x.items.iter().for_each(|i| self.expr(&i.context_expr)),
            Stmt::Raise(x) => x.exc.iter().chain(&x.cause).for_each(|e| self.expr(e)),
            Stmt::Assert(x) => {
                self.expr(&x.test);
                x.msg.iter().for_each(|e| self.expr(e));
            }
            Stmt::Expr(x) => self.expr(&x.value),
            Stmt::Match(x) => self.expr(&x.subject),
            Stmt::Try(x) => {
                x.body.iter().for_each(|s| self.stmt(s));
                for ast::ExceptHandler::ExceptHandler(h) in &x.handlers {
                    h.type_.iter().for_each(|e| self.expr(e));
                    // the name the exception gets is the handler's own
                    let own = h.name.iter().map(|n| (n.to_string(), None)).collect();
                    self.scopes.push((false, own));
                    h.body.iter().for_each(|s| self.stmt(s));
                    self.scopes.pop();
                }
                x.orelse.iter().chain(&x.finalbody).for_each(|s| self.stmt(s));
                return;
            }
            _ => {}
        }
        blocks(s).into_iter().flatten().for_each(|s| self.stmt(s));
    }
}

/// The `import` statements of a function, not of the functions inside it
fn local_imports(body: Body, out: &mut Vec<&'static Stmt>) {
    for s in body {
        match s {
            Stmt::Import(_) | Stmt::ImportFrom(_) => out.push(s),
            _ => blocks(s).into_iter().for_each(|b| local_imports(b, out)),
        }
    }
}

fn declared_here(body: Body, out: &mut HashSet<String>) {
    for s in body {
        match s {
            Stmt::Global(g) => out.extend(g.names.iter().map(|n| n.to_string())),
            _ => blocks(s).into_iter().for_each(|b| declared_here(b, out)),
        }
    }
}

/// What has been found to be needed
#[derive(Default)]
struct Reach {
    imported: BTreeSet<usize>,
    kept: BTreeSet<(usize, usize)>,
    uses: HashMap<(usize, usize), Vec<Use>>,
    builtins: HashSet<String>,
    work: Vec<(usize, usize)>,
}

impl Linker {
    fn scan(&self, m: usize, s: &'static Stmt) -> Vec<Use> {
        let mut scan = Scan { module: &self.modules[m], scopes: Vec::new(), uses: Vec::new() };
        scan.stmt(s);
        scan.uses
    }

    fn import_module(&self, m: usize, reach: &mut Reach) {
        if !reach.imported.insert(m) {
            return;
        }
        for (i, s) in self.modules[m].body.iter().enumerate() {
            match s {
                Stmt::Import(_) | Stmt::ImportFrom(_) => {
                    for a in self.modules[m].imports.get(&start_of(s)).into_iter().flat_map(|i| &i.aliases) {
                        a.loads.iter().for_each(|x| self.import_module(*x, reach));
                    }
                    for (_, x, name) in self.modules[m].imports.get(&start_of(s)).map(|i| self.copied(m, i)).unwrap_or_default() {
                        self.need(x, &name, reach);
                    }
                }
                _ if m == 0 || !self.effect_free(m, s) => reach.work.push((m, i)),
                _ => {}
            }
        }
    }

    /// What each copied name of an `import` statement is taken from
    fn copied(&self, m: usize, import: &Import) -> Vec<(String, usize, String)> {
        import
            .aliases
            .iter()
            .filter(|a| self.modules[m].copies.contains(&a.bind))
            .filter_map(|a| match &a.target {
                Raw::From(x, n) => match self.member(*x, n, 0)? {
                    Found::Own(x, n) => Some((a.bind.clone(), x, n)),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// The statements that give this name its value are needed
    fn need(&self, m: usize, name: &str, reach: &mut Reach) {
        self.import_module(m, reach);
        let module = &self.modules[m];
        reach.work.extend(module.binds.get(name).into_iter().flatten().map(|i| (m, *i)));
        // and what is registered with it
        for (i, s) in module.body.iter().enumerate() {
            if self.registered_with(m, s).as_deref() == Some(name) {
                reach.work.push((m, i));
            }
        }
    }

    fn problem(&self, m: usize, offset: usize, what: impl Into<String>) -> Problem {
        at_file(&self.modules[m].label, line_of(self.modules[m].source, offset as u32), what)
    }

    fn reach(&self) -> Result<Reach, Problem> {
        let mut reach = Reach::default();
        self.import_module(0, &mut reach);
        while let Some((m, i)) = reach.work.pop() {
            if !reach.kept.insert((m, i)) {
                continue;
            }
            let s = &self.modules[m].body[i];
            if m != 0 && matches!(s, Stmt::Match(_)) {
                return Err(self.problem(m, start_of(s), "match in an imported module"));
            }
            let uses = self.scan(m, s);
            for u in &uses {
                match u {
                    Use::Name { start, chain, store, local, .. } => {
                        let (found, _) = self.follow(m, chain, *store, local).map_err(|what| self.problem(m, *start, what))?;
                        match found {
                            Found::Own(x, name) => self.need(x, &name, &mut reach),
                            Found::External(x, _) | Found::Module(x) => self.import_module(x, &mut reach),
                            Found::Builtin => {
                                let name = chain[0].0.as_str();
                                // `vars()` and `dir()` mean the module only without an argument
                                let after = self.modules[m].source.get(chain[0].1..).unwrap_or("").trim_start();
                                let bare = after.strip_prefix('(').is_some_and(|rest| rest.trim_start().starts_with(')'));
                                let dynamic = matches!(name, "eval" | "exec" | "globals" | "__import__") || bare && matches!(name, "vars" | "dir") && !matches!(s, Stmt::FunctionDef(_) | Stmt::ClassDef(_));
                                let about = matches!(name, "__file__" | "__doc__" | "__package__" | "__path__" | "__spec__" | "__builtins__");
                                if m != 0 && (dynamic || about) {
                                    return Err(self.problem(m, *start, format!("{name} in an imported module")));
                                }
                                reach.builtins.insert(name.to_string());
                            }
                        }
                    }
                    Use::Quoted { text, .. } => {
                        if let Some(chain) = quoted_chain(text) {
                            if let Ok((Found::Own(x, name), _)) = self.follow(m, &chain, false, &None) {
                                self.need(x, &name, &mut reach);
                            }
                        }
                    }
                    Use::Import { start, .. } => {
                        for a in self.modules[m].imports.get(start).into_iter().flat_map(|i| &i.aliases) {
                            a.loads.iter().for_each(|x| self.import_module(*x, &mut reach));
                        }
                        for (_, x, name) in self.modules[m].imports.get(start).map(|i| self.copied(m, i)).unwrap_or_default() {
                            self.need(x, &name, &mut reach);
                        }
                    }
                    _ => {}
                }
            }
            reach.uses.insert((m, i), uses);
        }
        Ok(reach)
    }

    /// Whether importing the module, and what it imports, does nothing
    fn quiet(&self, m: usize, seen: &mut HashSet<usize>) -> bool {
        !seen.insert(m)
            || self.modules[m].body.iter().all(|s| match s {
                Stmt::Import(_) | Stmt::ImportFrom(_) => self.modules[m].imports.get(&start_of(s)).into_iter().flat_map(|i| &i.aliases).all(|a| a.loads.iter().all(|x| self.quiet(*x, seen))),
                _ => self.effect_free(m, s),
            })
    }
}

fn quoted_chain(text: &str) -> Option<Vec<(String, usize)>> {
    let word = |w: &str| !w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_alphanumeric() || c == '_');
    text.split('.').map(|w| word(w).then(|| (w.to_string(), 0))).collect()
}

/// The names of the joined program
#[derive(Default)]
struct Names {
    own: HashMap<(usize, String), String>,
    external: HashMap<(usize, String), String>,
}

impl Linker {
    fn names(&self, reach: &Reach) -> Result<Names, Problem> {
        #[derive(PartialEq)]
        enum Holder {
            Builtin,
            External(String),
            Own,
        }
        let mut taken: HashMap<String, Holder> = reach.builtins.iter().map(|n| (n.clone(), Holder::Builtin)).collect();
        let mut names = Names::default();
        for &m in &reach.imported {
            let module = &self.modules[m];
            let mut imports: Vec<(&usize, &Import)> = module.imports.iter().collect();
            imports.sort_by_key(|i| *i.0);
            for a in imports.into_iter().flat_map(|i| &i.1.aliases) {
                let Raw::External(spec) = &a.target else { continue };
                if names.external.contains_key(&(m, a.bind.clone())) {
                    continue;
                }
                let holder = Holder::External(spec.clone());
                let free = taken.get(&a.bind).is_none_or(|h| *h == holder);
                let last = if free { a.bind.clone() } else { format!("{}{MARK}{m}", a.bind) };
                if !free && a.written.as_ref().is_some_and(|w| spec.starts_with("module ") && w.contains('.') && !spec.ends_with(w.as_str())) {
                    return Err(at_file(&module.label, 1, format!("two different things named {}", a.bind)));
                }
                taken.insert(last.clone(), holder);
                names.external.insert((m, a.bind.clone()), last);
            }
        }
        let mut own: BTreeSet<(usize, String)> = BTreeSet::new();
        for &(m, i) in &reach.kept {
            let mut list = Vec::new();
            bound(&self.modules[m].body[i], &mut list);
            own.extend(list.into_iter().map(|n| (m, n)));
        }
        for &m in &reach.imported {
            let mut global = HashSet::new();
            declared_global(self.modules[m].body, &mut global);
            own.extend(global.into_iter().map(|n| (m, n)));
            own.extend(self.modules[m].copies.iter().map(|n| (m, n.clone())));
        }
        for (m, name) in own {
            // an external name given a fallback value here stays one name
            if let Some(shared) = names.external.get(&(m, name.clone())) {
                names.own.insert((m, name), shared.clone());
                continue;
            }
            let last = if taken.contains_key(&name) { format!("{name}{MARK}{m}") } else { name.clone() };
            taken.insert(last.clone(), Holder::Own);
            names.own.insert((m, name), last);
        }
        Ok(names)
    }

    /// The external names of an `import` statement, as they are called now
    fn write_import(&self, m: usize, import: &Import, names: Option<&Names>) -> Option<String> {
        if import.from.as_deref() == Some("__future__") && m != 0 {
            return None;
        }
        let list: Vec<String> = import
            .aliases
            .iter()
            .filter_map(|a| {
                let written = a.written.as_ref()?;
                let last = names.and_then(|n| n.external.get(&(m, a.bind.clone()))).unwrap_or(&a.bind);
                let plain = if import.from.is_some() { written == last } else { written.split('.').next() == Some(last.as_str()) };
                Some(if plain { written.clone() } else { format!("{written} as {last}") })
            })
            .collect();
        let external = match &import.from {
            Some(from) if import.star_external => Some(format!("from {from} import *")),
            _ if list.is_empty() => None,
            Some(from) => Some(format!("from {from} import {}", list.join(", "))),
            None => Some(format!("import {}", list.join(", "))),
        };
        let copies = names.into_iter().flat_map(|names| {
            self.copied(m, import).into_iter().filter_map(move |(bind, x, name)| {
                Some(format!("{} = {}", names.own.get(&(m, bind))?, names.own.get(&(x, name))?))
            })
        });
        let all: Vec<String> = external.into_iter().chain(copies).collect();
        (!all.is_empty()).then(|| all.join("; "))
    }

    /// The statement as it reads in the joined program
    fn write(&self, m: usize, i: usize, reach: &Reach, names: &Names) -> Result<String, Problem> {
        let module = &self.modules[m];
        let s = &module.body[i];
        let source = module.source;
        let decorators = match s {
            Stmt::FunctionDef(f) => f.decorator_list.first(),
            Stmt::AsyncFunctionDef(f) => f.decorator_list.first(),
            Stmt::ClassDef(c) => c.decorator_list.first(),
            _ => None,
        };
        let start = decorators.and_then(|d| source[..start_of(d)].rfind('@')).map_or(start_of(s), |at| at.min(start_of(s)));
        let end = end_of(s);
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for u in reach.uses.get(&(m, i)).into_iter().flatten() {
            match u {
                Use::Name { start: from, chain, store, local, shown } => {
                    let (found, used) = self.follow(m, chain, *store, local).map_err(|what| self.problem(m, *from, what))?;
                    let last = match found {
                        Found::Own(x, name) => names.own.get(&(x, name)),
                        Found::External(x, name) => names.external.get(&(x, name)),
                        // a variable holds it: a literal here could end an f-string
                        Found::Builtin if m != 0 && chain[0].0 == "__name__" => {
                            if *shown {
                                return Err(self.problem(m, start, "{__name__=} in an imported module"));
                            }
                            edits.push((*from, chain[0].1, format!("__name__{MARK}{m}")));
                            None
                        }
                        _ => None,
                    };
                    let Some(last) = last else { continue };
                    if used > 1 || *last != chain[0].0 {
                        if *shown {
                            return Err(self.problem(m, start, "{...=} showing a name that has to be written differently"));
                        }
                        edits.push((*from, chain[used - 1].1, last.clone()));
                    }
                }
                Use::Def { from, name } => {
                    let Some(last) = names.own.get(&(m, name.clone())).filter(|l| *l != name) else { continue };
                    let word = source[*from..end].match_indices(name.as_str()).map(|(at, _)| *from + at).find(|at| {
                        let before = source[..*at].trim_end();
                        before.ends_with("def") || before.ends_with("class")
                    });
                    let Some(at) = word else { return Err(self.problem(m, *from, format!("two definitions named {name}"))) };
                    edits.push((at, at + name.len(), last.clone()));
                }
                Use::Import { start: from, end: to, .. } => {
                    let text = module.imports.get(from).and_then(|x| self.write_import(m, x, Some(names)));
                    edits.push((*from, *to, text.unwrap_or_else(|| "pass".to_string())));
                }
                Use::Global { start: from, end: to, names: list } => {
                    let list: Vec<String> = list.iter().map(|n| names.own.get(&(m, n.clone())).unwrap_or(n).clone()).collect();
                    edits.push((*from, *to, format!("global {}", list.join(", "))));
                }
                Use::Quoted { start: from, end: to, text } => {
                    let Some(chain) = quoted_chain(text) else { continue };
                    let Ok((found, used)) = self.follow(m, &chain, false, &None) else { continue };
                    let last = match found {
                        Found::Own(x, name) => names.own.get(&(x, name)),
                        Found::External(x, name) => names.external.get(&(x, name)),
                        _ => None,
                    };
                    let Some(last) = last else { continue };
                    let rest = chain[used..].iter().map(|c| format!(".{}", c.0)).collect::<String>();
                    edits.push((*from, *to, format!("\"{last}{rest}\"")));
                }
            }
        }
        edits.sort_by_key(|e| e.0);
        edits.dedup_by_key(|e| e.0);
        let mut out = String::new();
        let mut done = start;
        for (from, to, text) in edits {
            // inside an f-string the positions have to be the true ones
            let within = from >= done && to <= end && source.is_char_boundary(from) && source.is_char_boundary(to);
            let first = source.get(from..to).and_then(|old| old.chars().next());
            if !within || first.is_none_or(|c| !(c.is_alphabetic() || c == '_' || c == '(' || c == '"' || c == '\'')) {
                return Err(self.problem(m, start, "a module's name in a place that cannot be rewritten"));
            }
            out.push_str(&source[done..from]);
            out.push_str(&text);
            done = to;
        }
        out.push_str(&source[done..end]);
        Ok(out)
    }

    fn emit(&self, m: usize, reach: &Reach, names: &Names, done: &mut HashSet<usize>, out: &mut Linked, line: &mut usize) -> Result<(), Problem> {
        if !done.insert(m) {
            return Ok(());
        }
        let module = &self.modules[m];
        let push = |out: &mut Linked, line: &mut usize, text: String, offset: usize| {
            out.lines.push((*line, module.label.clone(), line_of(module.source, offset as u32)));
            *line += text.matches('\n').count() + 1;
            out.source.push_str(&text);
            out.source.push('\n');
        };
        let named = m != 0
            && reach.uses.iter().any(|((of, _), uses)| {
                *of == m && uses.iter().any(|u| matches!(u, Use::Name { chain, local: None, .. } if chain[0].0 == "__name__"))
            });
        if named {
            push(out, line, format!("__name__{MARK}{m} = \"{}\"", module.name), 0);
        }
        for (i, s) in module.body.iter().enumerate() {
            if matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
                let Some(import) = module.imports.get(&start_of(s)) else { continue };
                for x in import.aliases.iter().flat_map(|a| &a.loads) {
                    self.emit(*x, reach, names, done, out, line)?;
                }
                if let Some(text) = self.write_import(m, import, Some(names)) {
                    push(out, line, text, start_of(s));
                }
                continue;
            }
            if !reach.kept.contains(&(m, i)) {
                continue;
            }
            for u in reach.uses.get(&(m, i)).into_iter().flatten() {
                let Use::Import { start, in_function, .. } = u else { continue };
                for x in module.imports.get(start).into_iter().flat_map(|x| &x.aliases).flat_map(|a| &a.loads) {
                    if done.contains(x) {
                        continue;
                    }
                    // it would have to run when the function or block does
                    if !self.quiet(*x, &mut HashSet::new()) {
                        let place = if *in_function { "inside a function" } else { "inside a block" };
                        return Err(self.problem(m, *start, format!("importing {}, which runs code, {place}", self.modules[*x].name)));
                    }
                    self.emit(*x, reach, names, done, out, line)?;
                }
            }
            let docstring = m != 0 && matches!(s, Stmt::Expr(e) if matches!(*e.value, Expr::Constant(_)));
            if !docstring {
                let text = self.write(m, i, reach, names)?;
                push(out, line, text, start_of(s));
            }
        }
        Ok(())
    }
}

/// Join `entry` and the local modules it imports. A program that imports none
/// is returned as it is.
pub fn link(entry: &Path, libraries: Option<&Path>) -> Result<Linked, Problem> {
    let entry = std::fs::canonicalize(entry).unwrap_or_else(|_| entry.to_path_buf());
    let root = entry.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let whole = || -> Result<Linked, Problem> {
        let source = std::fs::read_to_string(&entry).map_err(|e| Problem { line: 0, what: e.to_string() })?;
        Ok(Linked { source, lines: Vec::new(), failures: Vec::new() })
    };
    // a program of one file is left to the converter, errors and all
    let text = whole()?.source;
    let Ok(tree) = ast::Suite::parse(&text, "<program>") else { return whole() };
    let tree: Body = Box::leak(tree.into_boxed_slice());
    let mut statements = Vec::new();
    imports_in(tree, &mut statements);
    if statements.is_empty() {
        return whole();
    }
    let mut linker = Linker { root, libraries: libraries.map(Path::to_path_buf), failures: Vec::new(), lacks_own: false, modules: Vec::new(), ids: HashMap::new() };
    linker.load("__main__", Some(&entry), false)?;
    if linker.modules.len() == 1 && !linker.lacks_own {
        return whole();
    }
    let reach = linker.reach()?;
    let names = linker.names(&reach)?;
    let mut out = Linked { source: String::new(), lines: Vec::new(), failures: linker.failures.clone() };
    linker.emit(0, &reach, &names, &mut HashSet::new(), &mut out, &mut 1)?;
    Ok(out)
}
