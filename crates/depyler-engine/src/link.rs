//! Joins a program and the local modules it imports into one source.
//!
//! Each module keeps its own names: where two would clash, one is renamed and
//! its printed form is restored afterwards. From an imported module only what
//! can be reached is taken. A statement that could do something when the module
//! is imported is always taken, in the order Python would run it, so that a
//! statement the converter cannot write stops the conversion instead of being
//! lost.

use crate::imports::{catches, failing_name, fallbacks, missing, missing_from, Failure, FAILED};
use crate::model::{comprehension, params, parts, targets, Body, Expr, Stmt, X};
use crate::{line_of, Problem};
use rustpython_parser::ast::{self, Constant, Ranged};
use rustpython_parser::Parse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

mod lazy;
mod loading;
use loading::Replaced;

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
    /// For one that fails: what Python loads of the program before it does
    tried: Vec<usize>,
    /// Names it gives a variable of the function it is in
    locals: HashSet<String>,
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
    /// The module it puts in its own place: `sys.modules[__name__] = other`
    instead: Option<usize>,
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
    Import { start: usize, end: usize },
    Global { start: usize, end: usize, names: Vec<String> },
    /// `getattr(module, "name", default)`, until `settle_look` sees which it is
    Look { start: usize, end: usize, chain: Vec<(String, usize)>, local: Option<Raw>, name: String, default: Option<(usize, usize)> },
    /// `getattr(module, by)` where `by` is a loop's variable and can only be
    /// one of these names, until `settle_looks` has looked them up
    Ask { start: usize, end: usize, chain: Vec<(String, usize)>, local: Option<Raw>, by: String, names: Vec<String>, default: Option<(usize, usize)> },
    /// Such a call: the value for each name, or the default where it has none.
    /// A `Name` for each of them comes with it
    Pick { start: usize, end: usize, by: String, of: Vec<(String, Option<Vec<(String, usize)>>)>, local: Option<Raw>, default: Option<(usize, usize)> },
    /// Such a call where the module has no such name: what stands before the default
    Default { start: usize, end: usize },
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

fn defines_class(s: &'static Stmt, name: &str) -> bool {
    matches!(s, Stmt::ClassDef(c) if c.name.as_str() == name) || blocks(s).into_iter().flatten().any(|s| defines_class(s, name))
}

/// Whether the statement, when it is done, has given the name a value
fn always(s: &'static Stmt, name: &str) -> bool {
    let any = |body: Body| body.iter().any(|s| always(s, name));
    match s {
        Stmt::If(x) => any(&x.body) && any(&x.orelse),
        Stmt::With(x) => any(&x.body),
        Stmt::For(_) | Stmt::AsyncFor(_) | Stmt::While(_) | Stmt::Try(_) | Stmt::Match(_) | Stmt::AsyncWith(_) => false,
        _ => {
            let mut names = Vec::new();
            bound(s, &mut names);
            names.iter().any(|n| n == name)
        }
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

/// Every function, wherever it is
fn functions_in(body: Body, out: &mut Vec<(&'static ast::Arguments, Body)>) {
    for s in body {
        match s {
            Stmt::FunctionDef(f) => {
                out.push((&f.args, &f.body));
                functions_in(&f.body, out);
            }
            Stmt::AsyncFunctionDef(f) => {
                out.push((&f.args, &f.body));
                functions_in(&f.body, out);
            }
            Stmt::ClassDef(c) => functions_in(&c.body, out),
            _ => blocks(s).into_iter().for_each(|b| functions_in(b, out)),
        }
    }
}

/// Every `try` statement, wherever it is
fn tries_in(body: Body, out: &mut Vec<&'static ast::StmtTry>) {
    for s in body {
        match s {
            Stmt::FunctionDef(f) => tries_in(&f.body, out),
            Stmt::AsyncFunctionDef(f) => tries_in(&f.body, out),
            Stmt::ClassDef(c) => tries_in(&c.body, out),
            _ => {
                if let Stmt::Try(x) = s {
                    out.push(x);
                }
                blocks(s).into_iter().for_each(|b| tries_in(b, out));
            }
        }
    }
}

/// Where a module may raise an `ImportError` of its own making
fn raises_import_error(source: &str, body: Body) -> Option<usize> {
    let named = |e: &Expr| source.get(start_of(e)..end_of(e)).is_none_or(|t| t.contains("ImportError") || t.contains("ModuleNotFoundError"));
    body.iter().find_map(|s| match s {
        Stmt::Raise(x) => x.exc.as_deref().filter(|e| named(e)).map(|_| start_of(s)),
        Stmt::FunctionDef(f) => raises_import_error(source, &f.body),
        Stmt::AsyncFunctionDef(f) => raises_import_error(source, &f.body),
        Stmt::ClassDef(c) => c.bases.iter().any(named).then(|| start_of(s)).or_else(|| raises_import_error(source, &c.body)),
        Stmt::Try(x) => {
            let mut imports = Vec::new();
            local_imports(&x.body, &mut imports);
            let again = |h: &'static ast::ExceptHandler| {
                let ast::ExceptHandler::ExceptHandler(h) = h;
                h.body.iter().any(|s| matches!(s, Stmt::Raise(r) if r.exc.as_deref().is_none_or(|e| matches!(e, Expr::Name(_)))))
            };
            let again = !imports.is_empty() && x.handlers.iter().any(again);
            again.then(|| start_of(s)).or_else(|| blocks(s).into_iter().find_map(|b| raises_import_error(source, b)))
        }
        _ => blocks(s).into_iter().find_map(|b| raises_import_error(source, b)),
    })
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
    /// The `try` statements whose fallback was left out: the module, where
    /// the body starts and ends
    settled: Vec<(usize, usize, usize)>,
    replaced: Vec<Replaced>,
    /// Variables of functions that an import gives a value: nothing else in
    /// the joined program may be called that
    variables: HashSet<String>,
    /// The imports that run code of the program's before they fail
    noisy: HashSet<(usize, usize)>,
}

/// The name a module puts in its own place with its last line,
/// `sys.modules[__name__] = name`, and where
fn gives_way(body: Body) -> Option<(String, usize)> {
    let last = body.last()?;
    let Stmt::Assign(a) = last else { return None };
    let [Expr::Subscript(x)] = a.targets.as_slice() else { return None };
    let Expr::Attribute(modules) = &*x.value else { return None };
    let system = crate::model::name_of(&modules.value)?;
    let sys = |s: &Stmt| matches!(s, Stmt::Import(x) if x.names.iter().any(|n| n.name.as_str() == "sys" && n.asname.as_ref().unwrap_or(&n.name).as_str() == system));
    let mine = modules.attr.as_str() == "modules" && crate::model::name_of(&x.slice) == Some("__name__") && body.iter().any(sys);
    Some((crate::model::name_of(&a.value)?.to_string(), start_of(last))).filter(|_| mine)
}

/// The import by which the module's `__getattr__` finds `name`, where it is
/// `if name == "x": from m import x; return x`
fn made_on_asking(body: Body, name: &str) -> Option<&'static Stmt> {
    let f = body.iter().find_map(|s| match s {
        Stmt::FunctionDef(f) if f.name.as_str() == "__getattr__" => Some(f),
        _ => None,
    })?;
    let asked = f.args.args.first()?.def.arg.as_str();
    for s in &f.body {
        let Stmt::If(x) = s else {
            // a description does nothing
            if matches!(s, Stmt::Expr(e) if matches!(&*e.value, Expr::Constant(_))) {
                continue;
            }
            return None;
        };
        let Expr::Compare(test) = &*x.test else { return None };
        let [Expr::Constant(c)] = test.comparators.as_slice() else { return None };
        let ast::Constant::Str(wanted) = &c.value else { return None };
        if crate::model::name_of(&test.left) != Some(asked) || !matches!(test.ops.as_slice(), [ast::CmpOp::Eq]) || !x.orelse.is_empty() {
            return None;
        }
        if wanted == name {
            let [import @ Stmt::ImportFrom(_), Stmt::Return(back)] = x.body.as_slice() else { return None };
            return back.value.as_deref().and_then(crate::model::name_of).filter(|n| *n == name).map(|_| import);
        }
    }
    None
}

/// `x = importlib.import_module("m")` written as the import it is, with every
/// line where it was
fn as_imports(source: &str, body: Body) -> Option<String> {
    let mut direct = None;
    let mut whole = None;
    for s in body {
        match s {
            Stmt::Import(x) => whole = x.names.iter().find(|a| a.name.as_str() == "importlib").map(|a| a.asname.as_ref().unwrap_or(&a.name).to_string()).or(whole),
            Stmt::ImportFrom(x) if x.module.as_ref().is_some_and(|m| m.as_str() == "importlib") => {
                direct = x.names.iter().find(|a| a.name.as_str() == "import_module").map(|a| a.asname.as_ref().unwrap_or(&a.name).to_string()).or(direct);
            }
            _ => {}
        }
    }
    let asks = |e: &Expr| match e {
        Expr::Name(n) => direct.as_deref() == Some(n.id.as_str()),
        Expr::Attribute(a) => a.attr.as_str() == "import_module" && crate::model::name_of(&a.value).is_some_and(|n| whole.as_deref() == Some(n)),
        _ => false,
    };
    let mut out = source.to_string();
    let mut work: Vec<Body> = vec![body];
    while let Some(block) = work.pop() {
        for s in block {
            work.extend(blocks(s));
            match s {
                Stmt::FunctionDef(f) => work.push(&f.body),
                Stmt::AsyncFunctionDef(f) => work.push(&f.body),
                _ => {}
            }
            let Stmt::Assign(a) = s else { continue };
            let ([Expr::Name(to)], Expr::Call(call)) = (a.targets.as_slice(), &*a.value) else { continue };
            let ([Expr::Constant(c)], true) = (call.args.as_slice(), call.keywords.is_empty() && asks(&call.func)) else { continue };
            let ast::Constant::Str(name) = &c.value else { continue };
            if name.is_empty() || !name.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_')) {
                continue;
            }
            let (from, to_end) = (start_of(s), end_of(s));
            let text = format!("import {name} as {}", to.id);
            let old = &source[from..to_end];
            if text.len() > old.len() || old.contains('\n') {
                continue;
            }
            out.replace_range(from..to_end, &format!("{text}{}", " ".repeat(old.len() - text.len())));
        }
    }
    (out != source).then_some(out)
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
            "uuid" => ("uuid", include_str!("standins/uuid.py"), false),
            "httpx" => ("httpx", include_str!("standins/httpx.py"), true),
            _ => return None,
        };
        let real = match self.file_of(top) {
            None => true,
            Some(_) if top == "dateutil" => ["tz/tz.py", "parser/_parser.py", "relativedelta.py", "rrule.py"].iter().all(|f| self.root.join(top).join(f).is_file()),
            Some(_) if top == "httpx" => ["_client.py", "_models.py", "_transports/base.py"].iter().all(|f| self.root.join(top).join(f).is_file()),
            Some((file, _)) => file.and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| t.contains("Super-special typing primitives")),
        };
        real.then_some((source, package))
    }

    fn load_text(&mut self, name: &str, label: String, source: &str, package: bool) -> Result<usize, Problem> {
        let parsed = |source: String| -> Result<(&'static str, Body), Problem> {
            let source: &'static str = Box::leak(source.into_boxed_str());
            let tree = ast::Suite::parse(source, "<module>").map_err(|e| at_file(&label, line_of(source, e.offset.into()), e.error.to_string()))?;
            Ok((source, Box::leak(tree.into_boxed_slice())))
        };
        let (mut source, mut body) = parsed(source.trim_start_matches('\u{feff}').to_string())?;
        if let Some(plain) = as_imports(source, body) {
            (source, body) = parsed(plain)?;
        }
        let id = self.modules.len();
        let mut changing = HashSet::new();
        declared_global(body, &mut changing);
        let names = changing.iter().map(|n| (n.clone(), Raw::Own)).collect();
        self.modules.push(Module { name: name.to_string(), label: label.clone(), source, body, package, names, all: None, binds: HashMap::new(), changing, imports: HashMap::new(), copies: HashSet::new(), starred: HashSet::new(), all_unknown: false, caught: crate::imports::caught(body), loaded: false, instead: None });
        self.ids.insert(name.to_string(), id);
        if let Some(settled) = self.settle(id)? {
            (source, body) = parsed(settled)?;
            let module = &mut self.modules[id];
            (module.source, module.body, module.caught) = (source, body, crate::imports::caught(body));
        }
        // the line itself has nothing left to do in the joined program
        let other = gives_way(body).filter(|_| id != 0 && !package);
        if let (Some(_), Some(last)) = (&other, body.last()) {
            let (from, to) = (start_of(last), end_of(last));
            (source, body) = parsed(format!("{}pass{}{}", &source[..from], " ".repeat(to - from - 4), &source[to..]))?;
            (self.modules[id].source, self.modules[id].body) = (source, body);
        }
        let mut sets: HashMap<String, usize> = HashMap::new();
        for (i, s) in body.iter().enumerate() {
            self.bind(id, i, s, &mut sets)?;
        }
        for (name, count) in sets {
            if count > 1 {
                self.modules[id].changing.insert(name);
            }
        }
        self.replaced(id)?;
        self.stars_there(id)?;
        // the imports inside functions and classes
        let mut inner = Vec::new();
        imports_in(body, &mut inner);
        for s in inner {
            if !self.modules[id].imports.contains_key(&start_of(s)) {
                let import = self.import(id, s)?;
                self.modules[id].imports.insert(start_of(s), import);
            }
        }
        self.not_defined(id)?;
        if let Some((name, line)) = other {
            let Some(Raw::Module(x)) = self.modules[id].names.get(&name) else {
                return Err(at_file(&label, line_of(source, line as u32), format!("putting {name}, which is not one of the program's modules, in this module's place")));
            };
            self.modules[id].instead = Some(*x);
        }
        self.modules[id].loaded = true;
        Ok(id)
    }

    /// A function or class cannot also be a variable holding an import
    fn not_defined(&self, m: usize) -> Result<(), Problem> {
        let module = &self.modules[m];
        for name in &module.copies {
            let at = module.binds.get(name).into_iter().flatten().find(|i| defines(&module.body[**i], name));
            if let Some(i) = at {
                return Err(self.problem(m, start_of(&module.body[*i]), format!("{name} is both imported and defined here")));
            }
        }
        Ok(())
    }

    /// What `import *` gives beside another meaning of the same name has to be
    /// there when it runs
    fn stars_there(&self, m: usize) -> Result<(), Problem> {
        let module = &self.modules[m];
        for (at, import) in &module.imports {
            for &x in &import.stars {
                let from = &self.modules[x];
                let given = self.exports(x);
                let other = |name: &String| {
                    let this = self.origin(&Raw::From(x, name.clone()));
                    let differs = |i: &Import| i.aliases.iter().any(|a| a.bind == *name && self.origin(&a.target) != this) || i.stars.iter().any(|y| *y != x && self.exports(*y).contains(name) && self.origin(&Raw::From(*y, name.clone())) != this);
                    !self.replaced.iter().any(|r| r.module == m && r.name == *name) && (module.binds.contains_key(name) || module.imports.values().any(differs))
                };
                if let Some(name) = given.iter().find(|n| other(n) && !self.surely(x, n, 0)) {
                    return Err(self.problem(m, *at, format!("`import *` from {}, which may not have {name} then", from.name)));
                }
                // a package has the modules loaded from it too
                let inside = format!("{}.", from.name);
                let parts = self.ids.iter().filter_map(|(n, id)| Some((n.strip_prefix(&inside)?, *id))).filter(|(n, _)| !n.contains('.') && !n.starts_with('_'));
                let before = |n: &str| {
                    let bound = module.binds.get(n).into_iter().flatten().any(|i| start_of(&module.body[*i]) < *at);
                    bound || module.changing.contains(n) || module.imports.iter().any(|(a, i)| a < at && i.aliases.iter().any(|a| a.bind == n))
                };
                let hidden = |n: &str, id: usize| from.all.is_none() && !from.names.contains_key(n) && before(n) && !matches!(module.names.get(n), Some(Raw::Module(y)) if *y == id);
                if let Some((name, _)) = parts.into_iter().find(|(n, id)| hidden(n, *id)) {
                    return Err(self.problem(m, *at, format!("`import *` from {}, which has a module {name} too", from.name)));
                }
            }
        }
        Ok(())
    }

    /// Whether the name is there, whichever way the module went as it loaded
    fn surely(&self, m: usize, name: &str, depth: usize) -> bool {
        depth < 40 && self.modules[m].body.iter().any(|s| self.surely_gives(m, s, name, depth))
    }

    fn surely_gives(&self, m: usize, s: &'static Stmt, name: &str, depth: usize) -> bool {
        let any = |body: Body| body.iter().any(|s| self.surely_gives(m, s, name, depth));
        match s {
            Stmt::Import(_) | Stmt::ImportFrom(_) => self.modules[m].imports.get(&start_of(s)).is_some_and(|i| {
                let there = |a: &Alias| a.bind == name && !matches!(&a.target, Raw::External(spec) if spec.starts_with(FAILED_NAME));
                i.aliases.iter().any(there) || i.stars.iter().any(|x| self.exports(*x).iter().any(|n| n == name) && self.surely(*x, name, depth + 1))
            }),
            Stmt::If(x) => any(&x.body) && any(&x.orelse),
            Stmt::With(x) => any(&x.body) || always(s, name),
            Stmt::Try(x) => {
                let handled = |h: &'static ast::ExceptHandler| {
                    let ast::ExceptHandler::ExceptHandler(h) = h;
                    any(&h.body) || matches!(h.body.last(), Some(Stmt::Raise(_)))
                };
                any(&x.finalbody) || (any(&x.body) || any(&x.orelse)) && x.handlers.iter().all(handled)
            }
            _ => always(s, name),
        }
    }

    /// See to the imports in functions, when all modules are known in full
    fn inner_imports(&mut self) -> Result<(), Problem> {
        for m in 0..self.modules.len() {
            let mut functions = Vec::new();
            functions_in(self.modules[m].body, &mut functions);
            for (args, body) in functions {
                self.function_imports(m, args, body)?;
            }
            self.not_defined(m)?;
        }
        Ok(())
    }

    /// What the imports in a function give a name that is not only theirs: a
    /// name of the module, or a variable that gets other values too
    fn function_imports(&mut self, m: usize, args: &'static ast::Arguments, body: Body) -> Result<(), Problem> {
        let mut imports = Vec::new();
        local_imports(body, &mut imports);
        let mut global = HashSet::new();
        declared_here(body, &mut global);
        let mut names: Vec<String> = params(args).into_iter().map(|p| p.name).collect();
        body.iter().for_each(|s| bound(s, &mut names));
        let given: Vec<(usize, Alias)> = imports.iter().flat_map(|s| self.modules[m].imports.get(&start_of(*s)).into_iter().flat_map(|i| &i.aliases).map(|a| (start_of(*s), a.clone()))).collect();
        for (at, a) in &given {
            let other = || given.iter().any(|(_, b)| b.bind == a.bind && self.origin(&b.target) != self.origin(&a.target));
            let whole = global.contains(&a.bind);
            if a.bind.is_empty() || matches!(a.target, Raw::External(_)) || !whole && !names.contains(&a.bind) && !other() {
                continue;
            }
            let module = &self.modules[m];
            let line = line_of(module.source, *at as u32);
            let value = matches!(&a.target, Raw::From(x, n) if matches!(self.member(*x, n, 0), Some(Found::Own(..))));
            if !value {
                return Err(at_file(&module.label, line, format!("{} means one thing and then, after an import, another", a.bind)));
            }
            // a class cannot be a variable of the function
            if !whole && body.iter().any(|s| defines_class(s, &a.bind)) {
                return Err(at_file(&module.label, line, format!("{} is both imported and defined here", a.bind)));
            }
            if whole {
                self.modules[m].copies.insert(a.bind.clone());
            } else {
                self.variables.insert(a.bind.clone());
                if let Some(import) = self.modules[m].imports.get_mut(at) {
                    import.locals.insert(a.bind.clone());
                }
            }
        }
        Ok(())
    }

    /// The source without the fallbacks for imports that work:
    /// `except ImportError: def name(): ...` never runs, and the name is what
    /// was imported. Everything else stays where it is. `None` if there are none
    fn settle(&mut self, m: usize) -> Result<Option<String>, Problem> {
        let body = self.modules[m].body;
        let mut tries = Vec::new();
        tries_in(body, &mut tries);
        let stars = |t: &ast::StmtTry| t.body.iter().any(|s| matches!(s, Stmt::ImportFrom(x) if x.names.iter().any(|a| a.name.as_str() == "*")));
        tries.retain(|t| stars(t) || !fallbacks(t, true, &[]).is_empty());
        let Some(last) = tries.iter().map(|t| start_of(*t)).max() else { return Ok(None) };
        // in the order Python loads them
        for s in body.iter().filter(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) && start_of(*s) < last) {
            self.import(m, s)?;
        }
        let mut source = self.modules[m].source.to_string();
        for t in tries {
            let mut calm = true;
            let mut works = true;
            let mut starred = Vec::new();
            for s in t.body.iter().filter(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_))) {
                let listed = match s {
                    Stmt::Import(x) => x.names.iter().any(|a| !self.own_module(a.name.as_str()).0 && missing(a.name.as_str(), self.libraries.as_deref()).is_some()),
                    _ => false,
                };
                works = works && !listed && self.failing(m, s)?.is_none();
                if !works {
                    break;
                }
                let import = self.import(m, s)?;
                // what one that is still loading has is not known yet
                works &= import.stars.iter().all(|x| self.modules[*x].loaded);
                starred.extend(import.stars.iter().flat_map(|x| self.exports(*x)));
                for a in &import.aliases {
                    works &= !matches!(&a.target, Raw::From(x, _) if !self.modules[*x].loaded);
                    calm &= a.loads.iter().all(|x| self.quiet(*x, &mut HashSet::new()));
                }
            }
            if works {
                self.settled.extend(t.body.first().zip(t.body.last()).map(|(a, b)| (m, start_of(a), end_of(b))));
            }
            for (_, s) in fallbacks(t, calm, &starred).into_iter().filter(|(never, _)| *never && works) {
                let decorator = match s {
                    Stmt::FunctionDef(f) => f.decorator_list.first(),
                    Stmt::AsyncFunctionDef(f) => f.decorator_list.first(),
                    Stmt::ClassDef(c) => c.decorator_list.first(),
                    _ => None,
                };
                let from = decorator.and_then(|d| source[..start_of(d)].rfind('@')).map_or(start_of(s), |at| at.min(start_of(s)));
                let after = source[end_of(s)..].trim_start_matches([' ', '\t']).starts_with(';');
                // what follows on its last line would start with a space
                if after && source[from..end_of(s)].contains('\n') {
                    continue;
                }
                // it may be inside another that is gone already
                if source[from..end_of(s)] != self.modules[m].source[from..end_of(s)] {
                    continue;
                }
                // the lines and places of all the rest stay the same
                let kept = if end_of(s) - from < 4 { "0" } else { "pass" };
                let gone: String = source[from..end_of(s)].bytes().skip(kept.len()).map(|b| if b == b'\n' { '\n' } else { ' ' }).collect();
                source.replace_range(from..end_of(s), &format!("{kept}{gone}"));
            }
        }
        Ok((source != self.modules[m].source).then_some(source))
    }

    /// A name that an `import` gives and a later statement replaces: the
    /// module's name is what that statement makes it. That nothing which runs
    /// before it uses what was imported is checked when all is loaded. A value
    /// that is used on the way is a copy, like any the module changes
    fn replaced(&mut self, m: usize) -> Result<(), Problem> {
        let module = &self.modules[m];
        let starred = module.starred.iter().filter(|n| module.binds.contains_key(*n) && !module.copies.contains(*n));
        let mut names: Vec<(String, bool)> = module.copies.iter().map(|n| (n.clone(), false)).chain(starred.map(|n| (n.clone(), true))).collect();
        names.sort();
        let mut global = HashSet::new();
        declared_global(module.body, &mut global);
        for (name, star) in names {
            let found = if global.contains(&name) { None } else { self.replaces(m, &name, star) };
            if let Some((from, to)) = found {
                self.replaced.push(Replaced { module: m, name: name.clone(), from, to });
                if !star {
                    self.modules[m].copies.remove(&name);
                    self.modules[m].changing.remove(&name);
                }
            } else if star {
                let module = &self.modules[m];
                let stars = module.imports.values().flat_map(|i| &i.stars).filter(|x| self.exports(**x).contains(&name));
                if !stars.into_iter().all(|x| matches!(self.member(*x, &name, 0), Some(Found::Own(..)))) {
                    let line = module.binds[&name].first().map_or(1, |i| line_of(module.source, start_of(&module.body[*i]) as u32));
                    return Err(at_file(&module.label, line, format!("{name} means one thing and then, after an import, another")));
                }
                self.modules[m].copies.insert(name.clone());
                self.modules[m].changing.insert(name);
            }
        }
        Ok(())
    }

    /// Which statement imports the name and which one surely replaces it
    fn replaces(&self, m: usize, name: &str, star: bool) -> Option<(usize, usize)> {
        let module = &self.modules[m];
        let binds = module.binds.get(name)?;
        let to = *binds.first()?;
        let from: Vec<usize> = (0..module.body.len()).filter(|i| module.imports.get(&start_of(&module.body[*i])).is_some_and(|x| self.gives(x, name))).collect();
        let everywhere = module.imports.values().filter(|i| self.gives(i, name)).count();
        let s = &module.body[to];
        let made = defines(s, name);
        let first = *from.first()?;
        let text = |from: usize, to: usize| module.source.get(from..to).unwrap_or(name).contains(name);
        let unused = match s {
            _ if made => true,
            Stmt::Assign(a) => !text(end_of(&module.body[first]), start_of(s)) && !text(start_of(&*a.value), end_of(&*a.value)),
            Stmt::AnnAssign(a) => !text(end_of(&module.body[first]), start_of(s)) && a.value.as_deref().is_some_and(|v| !text(start_of(v), end_of(v))),
            _ => false,
        };
        let fits = star || made && binds.len() == 1;
        (fits && unused && always(s, name) && everywhere == from.len() && from.iter().all(|i| *i < to)).then_some((first, to))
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
                    let mut imports = Vec::new();
                    local_imports(block, &mut imports);
                    for inner in imports {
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
            // `replaced` sees to what `import *` gave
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
        let imports = self.modules[x].body.iter().filter(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)));
        imports.into_iter().find_map(|s| self.import_fails(x, s, seen))
    }

    fn import_fails(&self, x: usize, s: &'static Stmt, seen: &mut HashSet<usize>) -> Option<Failure> {
        let import = self.modules[x].imports.get(&start_of(s))?;
        let inner = import.aliases.iter().flat_map(|a| &a.loads).find_map(|x| self.fails(*x, seen));
        let outer = || match s {
            _ if import.aliases.iter().all(|a| a.written.is_none()) && !import.star_external => None,
            Stmt::Import(i) => i.names.iter().filter(|a| !self.own_module(a.name.as_str()).0).find_map(|a| missing(a.name.as_str(), self.libraries.as_deref())),
            Stmt::ImportFrom(i) => missing_from(i.module.as_ref()?.as_str(), i.names.iter().map(|a| a.name.as_str()), self.libraries.as_deref()),
            _ => None,
        };
        inner.or_else(outer)
    }

    /// The program's modules that an import which fails gets to
    fn tried(&mut self, m: usize, s: &'static Stmt) -> Result<Vec<usize>, Problem> {
        let names: Vec<String> = match s {
            Stmt::Import(x) => x.names.iter().map(|a| a.name.to_string()).collect(),
            Stmt::ImportFrom(x) if m != 0 || x.level.is_none_or(|l| l.to_u32() == 0) => vec![self.whole_name(m, x)],
            _ => Vec::new(),
        };
        let mut out = Vec::new();
        for mut name in names {
            // as far as there are files for it
            while let (_, Some(part)) = self.own_module(&name) {
                name = part.rsplit_once('.').map_or(String::new(), |p| p.0.to_string());
            }
            if !name.is_empty() {
                out.extend(self.chain(&name)?.unwrap_or_default());
            }
        }
        Ok(out)
    }

    /// Why an import that the code around it is ready for fails, if it does,
    /// and how many of its names come before that
    fn failing(&mut self, m: usize, s: &'static Stmt) -> Result<Option<(Failure, usize)>, Problem> {
        let libraries = self.libraries.clone();
        match s {
            // the converter takes such a list apart
            Stmt::Import(x) if x.names.len() > 1 && x.names.iter().all(|a| !self.own_module(a.name.as_str()).0) => Ok(None),
            Stmt::Import(x) => {
                for (i, a) in x.names.iter().enumerate() {
                    let name = a.name.as_str();
                    let failure = match self.own_module(name) {
                        (false, _) => missing(name, libraries.as_deref()),
                        (true, Some(part)) => {
                            self.lacks_own = true;
                            Some(Failure::no_module(&part))
                        }
                        (true, None) => self.chain(name)?.unwrap_or_default().into_iter().find_map(|x| self.fails(x, &mut HashSet::new())),
                    };
                    if let Some(failure) = failure {
                        return Ok(Some((failure, i)));
                    }
                }
                Ok(None)
            }
            Stmt::ImportFrom(x) => {
                let relative = x.level.is_some_and(|l| l.to_u32() > 0);
                if relative && m == 0 {
                    return Ok(Some((Failure::no_parent(), 0)));
                }
                let full = self.whole_name(m, x);
                match self.own_module(&full) {
                    _ if full.is_empty() => return Ok(None),
                    (false, _) if relative => return Ok(Some((Failure::no_module(&full), 0))),
                    (false, _) => return Ok(failing_name(&full, &x.names, libraries.as_deref()).map(|(i, failure)| (failure, i))),
                    (true, Some(part)) => {
                        self.lacks_own = true;
                        return Ok(Some((Failure::no_module(&part), 0)));
                    }
                    (true, None) => {}
                }
                let loads = self.chain(&full)?.unwrap_or_default();
                if let Some(failure) = loads.iter().find_map(|x| self.fails(*x, &mut HashSet::new())) {
                    return Ok(Some((failure, 0)));
                }
                let Some(source) = loads.last().copied() else { return Ok(None) };
                for (i, name) in x.names.iter().map(|a| a.name.as_str()).enumerate().filter(|(_, n)| *n != "*" && !n.starts_with("__")) {
                    let from = &self.modules[source];
                    let open = !from.loaded || from.names.contains_key("__getattr__") || from.imports.values().any(|i| i.star_external);
                    if open || from.names.contains_key(name) {
                        continue;
                    }
                    let sub = format!("{full}.{name}");
                    if self.standin(&sub).is_none() && self.file_of(&sub).is_none() {
                        return Ok(Some((Failure::no_name(&full, name), i)));
                    }
                    let found = self.chain(&sub)?.unwrap_or_default().into_iter().find_map(|x| self.fails(x, &mut HashSet::new()));
                    if let Some(failure) = found {
                        return Ok(Some((failure, i)));
                    }
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// An import that fails, written so that the converter knows why. `first`
    /// are those of its names that Python still gives a value
    fn failed(&mut self, s: &'static Stmt, failure: Failure, first: Vec<Alias>, tried: Vec<usize>) -> Import {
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
        let mut aliases = first;
        for (name, bind) in names.into_iter().filter(|(name, _)| name != "*") {
            if !aliases.iter().any(|a| a.bind == bind) {
                aliases.push(Alias { bind, target: Raw::External(format!("name {module}.{name}")), loads: Vec::new(), written: Some(name) });
            }
        }
        Import { aliases, from: Some(module), stars: Vec::new(), star_external, tried, locals: HashSet::new() }
    }

    fn import(&mut self, m: usize, s: &'static Stmt) -> Result<Import, Problem> {
        if self.modules[m].caught.contains(&start_of(s)) {
            if let Some((failure, at)) = self.failing(m, s)? {
                let tried = self.tried(m, s)?;
                let mut first = Vec::new();
                if at > 0 {
                    let mut before = s.clone();
                    match &mut before {
                        Stmt::Import(x) => x.names.truncate(at),
                        Stmt::ImportFrom(x) => x.names.truncate(at),
                        _ => {}
                    }
                    first = self.import_as_written(m, Box::leak(Box::new(before)))?.aliases;
                    // the converter takes such a list apart
                    if matches!(s, Stmt::ImportFrom(_)) && first.iter().all(|a| matches!(a.target, Raw::External(_))) {
                        return self.import_as_written(m, s);
                    }
                    first.retain(|a| !self.regiven(m, s, &a.bind));
                }
                return Ok(self.failed(s, failure, first, tried));
            }
        }
        self.import_as_written(m, s)
    }

    /// Whether the handlers that catch the failure of this import all see to
    /// the name themselves
    fn regiven(&self, m: usize, s: &'static Stmt, name: &str) -> bool {
        let mut tries = Vec::new();
        tries_in(self.modules[m].body, &mut tries);
        let around = |t: &&&'static ast::StmtTry| {
            let mut inner = Vec::new();
            local_imports(&t.body, &mut inner);
            inner.iter().any(|x| start_of(*x) == start_of(s))
        };
        let sees_to = |h: &'static ast::ExceptHandler| {
            let ast::ExceptHandler::ExceptHandler(x) = h;
            !catches(h) || x.body.iter().any(|s| always(s, name) || matches!(s, Stmt::Raise(_) | Stmt::Return(_)))
        };
        tries.iter().filter(around).any(|t| t.handlers.iter().all(sees_to))
    }

    fn import_as_written(&mut self, m: usize, s: &'static Stmt) -> Result<Import, Problem> {
        let mut out = Import { from: None, aliases: Vec::new(), stars: Vec::new(), star_external: false, tried: Vec::new(), locals: HashSet::new() };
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
                            let target = Raw::Module(self.stand_in(if asname.is_some() { *loads.last().unwrap_or(&0) } else { loads[0] }));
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
                let source = loads.last().map(|x| self.stand_in(*x));
                for a in &x.names {
                    let name = a.name.to_string();
                    if name == "*" {
                        out.stars.extend(source);
                        out.aliases.push(Alias { bind: String::new(), target: Raw::Own, loads: loads.clone(), written: None });
                        continue;
                    }
                    let bind = a.asname.as_ref().map_or_else(|| name.clone(), |n| n.to_string());
                    let mut loads = loads.clone();
                    let within = source.map_or(full.as_str(), |s| self.modules[s].name.as_str());
                    let sub = if full.is_empty() { name.clone() } else { format!("{within}.{name}") };
                    let has = source.is_some_and(|s| self.modules[s].names.contains_key(&name));
                    let target = match (has, self.standin(&sub).map(|_| ()).or_else(|| self.file_of(&sub).map(|_| ()))) {
                        (false, Some(())) => {
                            let chain = self.chain(&sub)?.unwrap_or_default();
                            let id = *chain.last().unwrap_or(&0);
                            loads = chain;
                            Raw::Module(self.stand_in(id))
                        }
                        _ => match source {
                            Some(s) if !has && made_on_asking(self.modules[s].body, &name).is_some() => {
                                let given = made_on_asking(self.modules[s].body, &name);
                                let import = given.map(|i| self.import_as_written(s, i)).transpose()?;
                                let found = import.and_then(|i| i.aliases.into_iter().find(|a| a.bind == name));
                                loads.extend(found.iter().flat_map(|a| &a.loads));
                                found.map_or(Raw::From(s, name.clone()), |a| a.target)
                            }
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
        let m = self.stand_in(m);
        let sub = format!("{}.{name}", self.modules[m].name);
        self.resolve(m, name, depth).or_else(|| self.ids.get(&sub).map(|id| Found::Module(self.stand_in(*id))))
    }

    /// The module that is found in the place of this one
    fn stand_in(&self, m: usize) -> usize {
        self.modules[m].instead.unwrap_or(m)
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
        let copied = matches!((local, self.modules[m].names.get(first)), (Some(Raw::From(..)), _) | (None, Some(Raw::From(..))));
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
                let taken = matches!(called.as_str(), "set" | "dict" | "list" | "tuple" | "frozenset");
                let simple = |a: X| match a {
                    Expr::Name(_) if taken => self.written_out(m, a).is_some(),
                    _ => matches!(a, Expr::Constant(_) | Expr::Name(_) | Expr::Tuple(_) | Expr::List(_)) && self.pure(m, a),
                };
                harmless && c.args.iter().all(simple) && c.keywords.iter().all(|k| self.pure(m, &k.value))
            }
            _ => false,
        }
    }

    /// The module whose statement writes out the container or text that this
    /// name always stands for, and whether that can change
    fn written_out(&self, m: usize, e: &Expr) -> Option<(usize, bool)> {
        let Some(Found::Own(x, name)) = self.resolve(m, crate::model::name_of(e)?, 0) else { return None };
        let module = &self.modules[x];
        let mut fixed = true;
        for i in module.binds.get(&name).filter(|_| !module.changing.contains(&name))? {
            let value = match &module.body[*i] {
                Stmt::Assign(a) => &*a.value,
                Stmt::AnnAssign(a) => a.value.as_deref()?,
                _ => return None,
            };
            fixed &= matches!(value, Expr::Constant(_) | Expr::Tuple(_));
            let made = matches!(value, Expr::Call(c) if matches!(self.full_name(x, &c.func)?.as_str(), "set" | "dict" | "list" | "tuple" | "frozenset" | "range" | "sorted"));
            if !made && !matches!(value, Expr::Constant(_) | Expr::Tuple(_) | Expr::List(_) | Expr::Set(_) | Expr::Dict(_) | Expr::ListComp(_) | Expr::SetComp(_) | Expr::DictComp(_)) {
                return None;
            }
        }
        Some((x, !fixed))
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
    /// What gives the names of each scope their values
    givers: Vec<Giver>,
    uses: Vec<Use>,
}

#[derive(Clone, Copy)]
enum Giver {
    Loops(&'static [ast::Comprehension]),
    Function(&'static ast::Arguments, Body),
    Other,
}

/// Whether a function inside gives a name of this one a value
fn changed_within(body: Body, name: &str) -> bool {
    body.iter().any(|s| match s {
        Stmt::Nonlocal(x) => x.names.iter().any(|n| n.as_str() == name),
        Stmt::FunctionDef(f) => changed_within(&f.body, name),
        Stmt::AsyncFunctionDef(f) => changed_within(&f.body, name),
        Stmt::ClassDef(c) => changed_within(&c.body, name),
        _ => blocks(s).into_iter().any(|b| changed_within(b, name)),
    })
}

/// Whether the text has `name := ...` or `... as name` in it, wherever that is
fn renamed_in(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(at, _)| {
        let (before, after) = (&text[..at], &text[at + name.len()..]);
        if before.ends_with(word) || after.starts_with(word) {
            return false;
        }
        let kept = before.trim_end();
        let alias = kept.len() < before.len() && kept.strip_suffix("as").is_some_and(|b| !b.ends_with(word));
        alias || after.trim_start().starts_with(":=")
    })
}

/// The `for` statements that give this name its values
fn loops_over(body: Body, name: &str, out: &mut Vec<(X, X)>) {
    for s in body {
        if let Stmt::For(x) = s {
            let mut names = Vec::new();
            targets(&x.target, &mut names);
            if names.iter().any(|n| n == name) {
                out.push((&x.target, &x.iter));
            }
        }
        blocks(s).into_iter().for_each(|b| loops_over(b, name, out));
    }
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

    fn within(&mut self, class: bool, names: HashMap<String, Option<Raw>>, giver: Giver) {
        self.scopes.push((class, names));
        self.givers.push(giver);
    }

    fn leave(&mut self) {
        self.scopes.pop();
        self.givers.pop();
    }

    /// The names a variable can hold, if it is only ever the variable of loops
    /// over names written out
    fn possible(&self, name: &str) -> Option<Vec<String>> {
        let holder = self.scopes.iter().enumerate().rev().find(|(depth, (class, names))| !(*class && depth + 1 != self.scopes.len()) && names.contains_key(name));
        let mut loops = Vec::new();
        let body = match holder.map(|(depth, _)| self.givers[depth]) {
            Some(Giver::Loops(generators)) => {
                for g in generators {
                    let mut names = Vec::new();
                    targets(&g.target, &mut names);
                    if names.iter().any(|n| n == name) {
                        loops.push((&g.target, &g.iter));
                    }
                }
                None
            }
            Some(Giver::Function(args, _)) if params(args).iter().any(|p| p.name == name) => return None,
            Some(Giver::Function(_, body)) if !changed_within(body, name) => Some(body),
            Some(_) => return None,
            None if !self.module.changing.contains(name) => Some(self.module.body),
            None => return None,
        };
        if let Some(body) = body {
            loops_over(body, name, &mut loops);
            let (mut all, mut imports) = (Vec::new(), Vec::new());
            body.iter().for_each(|s| bound(s, &mut all));
            local_imports(body, &mut imports);
            let text = body.first().zip(body.last()).and_then(|(a, b)| self.module.source.get(start_of(a)..end_of(b)));
            if text.is_none_or(|t| renamed_in(t, name)) {
                return None;
            }
            let imported = imports.iter().filter_map(|s| self.module.imports.get(&start_of(*s))).any(|i| i.star_external || !i.stars.is_empty() || i.aliases.iter().any(|a| a.bind == name));
            if imported || all.iter().filter(|n| *n == name).count() != loops.len() {
                return None;
            }
        }
        let mut out: Vec<String> = Vec::new();
        for (target, over) in loops {
            for found in self.written_names(target, over, name)? {
                if !out.contains(&found) {
                    out.push(found);
                }
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// The texts the variable gets in `for target in over`
    fn written_names(&self, target: X, over: X, name: &str) -> Option<Vec<String>> {
        let items = match over {
            Expr::Tuple(x) => &x.elts,
            Expr::List(x) => &x.elts,
            Expr::Set(x) => &x.elts,
            // a tuple of the module's own, which nothing can change
            Expr::Name(n) => {
                let of = n.id.as_str();
                let plain = matches!(self.lookup(of), Some(None)) && !self.module.changing.contains(of) && matches!(self.module.names.get(of), Some(Raw::Own));
                let [at] = self.module.binds.get(of).filter(|_| plain)?.as_slice() else { return None };
                let value = match &self.module.body[*at] {
                    Stmt::Assign(a) if matches!(a.targets.as_slice(), [Expr::Name(_)]) => &*a.value,
                    Stmt::AnnAssign(a) => a.value.as_deref()?,
                    _ => return None,
                };
                let Expr::Tuple(x) = value else { return None };
                &x.elts
            }
            _ => return None,
        };
        let place = match target {
            Expr::Name(_) => None,
            Expr::Tuple(x) => {
                let mut names = Vec::new();
                targets(target, &mut names);
                // `for a, a in ...` leaves the last
                if names.iter().filter(|n| *n == name).count() != 1 || x.elts.iter().any(|e| matches!(e, Expr::Starred(_))) {
                    return None;
                }
                Some((x.elts.iter().position(|e| crate::model::name_of(e) == Some(name))?, x.elts.len()))
            }
            _ => return None,
        };
        let text = |e: &Expr| match (place, e) {
            (None, e) => crate::model::text(e).map(str::to_string),
            (Some((at, size)), Expr::Tuple(x)) if x.elts.len() == size && !x.elts.iter().any(|e| matches!(e, Expr::Starred(_))) => crate::model::text(&x.elts[at]).map(str::to_string),
            _ => None,
        };
        items.iter().map(text).collect()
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
            self.within(false, hidden, Giver::Loops(generators));
            for (i, g) in generators.iter().enumerate() {
                if i > 0 {
                    self.expr(&g.iter);
                }
                self.expr(&g.target);
                g.ifs.iter().for_each(|x| self.expr(x));
            }
            elts.into_iter().for_each(|x| self.expr(x));
            self.leave();
            return;
        }
        if let Some(look) = self.look(e) {
            let Expr::Call(call) = e else { return };
            self.uses.push(look);
            return call.args[1..].iter().for_each(|x| self.expr(x));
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
                self.within(false, list.into_iter().map(|p| (p.name, None)).collect(), Giver::Other);
                self.expr(&l.body);
                self.leave();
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

    /// `getattr(a.b, "name")` and the like, where `a` is not a variable of a function
    fn look(&self, e: X) -> Option<Use> {
        let Expr::Call(call) = e else { return None };
        let (2 | 3, true) = (call.args.len(), call.keywords.is_empty()) else { return None };
        if crate::model::name_of(&call.func) != Some("getattr") || !matches!(self.lookup("getattr"), Some(None)) || self.module.names.contains_key("getattr") {
            return None;
        }
        let (name, possible) = match &call.args[1] {
            Expr::Name(n) => (n.id.to_string(), Some(self.possible(n.id.as_str())?)),
            other => (crate::model::text(other)?.to_string(), None),
        };
        let mut chain = Vec::new();
        let mut inner = &call.args[0];
        while let Expr::Attribute(x) = inner {
            chain.push((x.attr.to_string(), end_of(inner)));
            inner = &x.value;
        }
        let first = crate::model::name_of(inner)?;
        chain.push((first.to_string(), end_of(inner)));
        chain.reverse();
        let local = self.lookup(first)?;
        let default = call.args.get(2).map(|d| (start_of(d), end_of(d)));
        let (start, end) = (start_of(e), end_of(e));
        Some(match possible {
            Some(names) => Use::Ask { start, end, chain, local, by: name, names, default },
            None => Use::Look { start, end, chain, local, name, default },
        })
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
            for (i, a) in self.module.imports.get(&start_of(s)).into_iter().flat_map(|i| i.aliases.iter().map(move |a| (i, a))) {
                let target = match &a.target {
                    Raw::External(_) | Raw::Own => None,
                    _ if i.locals.contains(&a.bind) => None,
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
        self.within(false, names, Giver::Function(args, body));
        body.iter().for_each(|s| self.stmt(s));
        self.leave();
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
                self.within(true, HashMap::new(), Giver::Other);
                for inner in &c.body {
                    self.stmt(inner);
                    let mut names = Vec::new();
                    bound(inner, &mut names);
                    if let Some((_, scope)) = self.scopes.last_mut() {
                        scope.extend(names.into_iter().map(|n| (n, None)));
                    }
                }
                self.leave();
            }
            Stmt::Import(_) | Stmt::ImportFrom(_) => {
                self.uses.push(Use::Import { start: start_of(s), end: end_of(s) });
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
                    self.within(false, own, Giver::Other);
                    h.body.iter().for_each(|s| self.stmt(s));
                    self.leave();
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
    /// Modules that fail while they load
    tried: BTreeSet<usize>,
    kept: BTreeSet<(usize, usize)>,
    uses: HashMap<(usize, usize), Vec<Use>>,
    builtins: HashSet<String>,
    work: Vec<(usize, usize)>,
    /// The names `need` has been asked for
    needed: HashSet<(usize, String)>,
}

impl Linker {
    fn scan(&self, m: usize, s: &'static Stmt) -> Vec<Use> {
        let mut scan = Scan { module: &self.modules[m], scopes: Vec::new(), givers: Vec::new(), uses: Vec::new() };
        scan.stmt(s);
        self.settle_looks(m, scan.uses)
    }

    /// The module of the program a chain of names ends at
    fn module_at(&self, m: usize, chain: &[(String, usize)], local: &Option<Raw>) -> Option<usize> {
        let found = match local {
            Some(Raw::Module(x)) => Some(Found::Module(*x)),
            Some(Raw::From(x, n)) => self.member(*x, n, 0),
            _ => self.resolve(m, &chain[0].0, 0),
        };
        let down = |found: Option<Found>, (name, _): &(String, usize)| match found {
            Some(Found::Module(x)) => self.member(x, name, 0),
            _ => None,
        };
        match chain[1..].iter().fold(found, down) {
            Some(Found::Module(x)) => Some(self.stand_in(x)),
            _ => None,
        }
    }

    /// `getattr(module, "name", default)` is the module's name or the default,
    /// by whether the module has it; on anything but a module it is a call
    /// like any other
    fn settle_looks(&self, m: usize, uses: Vec<Use>) -> Vec<Use> {
        let mut out = Vec::new();
        let mut gone = 0..0;
        for u in uses {
            let at = match &u {
                Use::Name { start, .. } | Use::Look { start, .. } | Use::Ask { start, .. } | Use::Quoted { start, .. } => *start,
                _ => usize::MAX,
            };
            if gone.contains(&at) {
                continue;
            }
            if let Use::Ask { .. } = u {
                self.settle_ask(m, u, &mut out);
                continue;
            }
            let Use::Look { start, end, chain, local, name, default } = u else {
                out.push(u);
                continue;
            };
            let Some(x) = self.module_at(m, &chain, &local) else {
                out.push(Use::Name { start: chain[0].1 - chain[0].0.len(), chain, store: false, local, shown: false });
                continue;
            };
            if self.member(x, &name, 0).is_some() && self.surely(x, &name, 0) {
                gone = start + 1..end;
                let chain = chain.into_iter().chain([(name, end)]).collect();
                out.push(Use::Name { start, chain, store: false, local, shown: false });
                continue;
            }
            let module = &self.modules[x];
            let unsure = module.names.contains_key(&name) || self.may_get(x, &name);
            let closed = default.filter(|(_, to)| self.modules[m].source.get(*to..end).is_some_and(|rest| rest.trim() == ")"));
            match closed {
                Some((from, _)) if !unsure => {
                    gone = start + 1..from;
                    out.push(Use::Default { start, end: from });
                }
                _ => out.push(Use::Look { start, end, chain, local, name, default }),
            }
        }
        out
    }

    /// Whether the module can come to have a name that it does not write
    fn may_get(&self, m: usize, name: &str) -> bool {
        let module = &self.modules[m];
        module.names.contains_key("__getattr__") || name.starts_with("__") || module.imports.values().any(|i| i.star_external) || self.sets_attribute(name)
    }

    /// `getattr(module, by)` where `by` can only be one of a few names
    fn settle_ask(&self, m: usize, u: Use, out: &mut Vec<Use>) {
        let Use::Ask { start, end, chain, local, by, names, default } = u else { return };
        let at = chain[0].1 - chain[0].0.len();
        let reading = |chain: Vec<(String, usize)>| Use::Name { start: at, chain, store: false, local: local.clone(), shown: false };
        let Some(x) = self.module_at(m, &chain, &local) else { return out.push(reading(chain)) };
        let source = self.modules[m].source;
        // what is written out has no effect, so leaving it out changes nothing
        let plain = default.filter(|(from, to)| ast::Expr::parse(&source[*from..*to], "<default>").is_ok_and(|e| matches!(e, Expr::Constant(_))));
        let mut of = Vec::new();
        for name in names {
            let full: Vec<(String, usize)> = chain.iter().cloned().chain([(name.clone(), end)]).collect();
            if matches!(self.member(x, &name, 0), Some(Found::Own(..))) && self.surely(x, &name, 0) {
                of.push((name, Some(full)));
            } else if self.member(x, &name, 0).is_none() && !self.modules[x].names.contains_key(&name) && !self.may_get(x, &name) {
                if default.is_none() {
                    // stops the conversion, and says which name is not there
                    return out.push(reading(full));
                }
                if plain.is_none() {
                    return out.push(reading(chain));
                }
                of.push((name, None));
            } else {
                return out.push(reading(chain));
            }
        }
        if default.is_some() && plain.is_none() || source[end..].trim_start().strip_prefix('=').is_some_and(|rest| !rest.starts_with('=')) {
            return out.push(reading(chain));
        }
        out.extend(of.iter().filter_map(|(_, full)| full.clone()).map(reading));
        out.push(Use::Pick { start, end, by, of, local: local.clone(), default });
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
        let copies = &self.modules[m].copies;
        let listed = import.aliases.iter().filter(|a| copies.contains(&a.bind) || import.locals.contains(&a.bind));
        let listed = listed.filter_map(|a| match &a.target {
            Raw::From(x, n) => Some((a.bind.clone(), *x, n.clone())),
            _ => None,
        });
        let starred = import.stars.iter().flat_map(|x| self.exports(*x).into_iter().filter(|n| copies.contains(n)).map(|n| (n.clone(), *x, n)));
        let own = |(bind, x, n): (String, usize, String)| match self.member(x, &n, 0)? {
            Found::Own(x, n) => Some((bind, x, n)),
            _ => None,
        };
        listed.chain(starred).filter_map(own).collect()
    }

    /// The statements that give this name its value are needed
    fn need(&self, m: usize, name: &str, reach: &mut Reach) {
        if !reach.needed.insert((m, name.to_string())) {
            return;
        }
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
                                let about = matches!(name, "__doc__" | "__package__" | "__path__" | "__spec__" | "__builtins__");
                                let nowhere = name == "__file__" && !self.root.join(&self.modules[m].label).is_file();
                                if m != 0 && (dynamic || about || nowhere) {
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
                        if self.noisy.contains(&(m, *start)) {
                            self.reach_tried(&self.modules[m].imports[start].tried, &mut reach);
                        }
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
            || self.modules[m].loaded && self.modules[m].body.iter().all(|s| self.quiet_statement(m, s, seen))
    }

    fn quiet_statement(&self, m: usize, s: &'static Stmt, seen: &mut HashSet<usize>) -> bool {
        match s {
            Stmt::Import(_) | Stmt::ImportFrom(_) => self.modules[m].imports.get(&start_of(s)).is_none_or(|i| {
                i.aliases.iter().flat_map(|a| &a.loads).chain(&i.tried).all(|x| self.quiet(*x, seen))
                    // a copy is of what it is then
                    && self.copied(m, i).iter().all(|(_, x, name)| !self.modules[*x].changing.contains(name))
            }),
            Stmt::Try(x) => {
                // what it falls back on may never run
                let settled = self.settled.iter().any(|(of, from, _)| *of == m && x.body.first().is_some_and(|s| start_of(s) == *from));
                let caught = x.handlers.iter().any(catches);
                let raised = |s: &Stmt| caught && matches!(s, Stmt::Raise(r) if r.exc.as_deref().is_some_and(|e| matches!(e, Expr::Call(c) if matches!(crate::model::name_of(&c.func), Some("ImportError" | "ModuleNotFoundError")) && c.args.iter().all(|a| matches!(a, Expr::Constant(_))))));
                let handled = x.handlers.iter().filter(|_| !settled).flat_map(|h| {
                    let ast::ExceptHandler::ExceptHandler(h) = h;
                    &h.body
                });
                x.body.iter().filter(|s| !raised(s)).chain(handled).chain(&x.orelse).chain(&x.finalbody).all(|s| self.quiet_statement(m, s, seen))
            }
            _ => self.effect_free(m, s) && self.timeless(m, s),
        }
    }

    /// Whether a statement without effects makes the same whenever it runs: it
    /// reads nothing of another module that can change before that
    fn timeless(&self, m: usize, s: &'static Stmt) -> bool {
        let decorated = |list: &'static [Expr]| list.iter().all(|d| self.steady(m, d));
        let defaults = |args: &'static ast::Arguments| params(args).iter().filter_map(|p| p.default).all(|d| self.steady(m, d));
        match s {
            Stmt::FunctionDef(f) => decorated(&f.decorator_list) && defaults(&f.args),
            Stmt::ClassDef(c) => decorated(&c.decorator_list) && c.body.iter().all(|s| self.timeless(m, s)),
            Stmt::Assign(a) => self.steady(m, &a.value),
            Stmt::AnnAssign(a) => a.value.as_deref().is_none_or(|v| self.steady(m, v)),
            _ => true,
        }
    }

    fn steady(&self, m: usize, e: X) -> bool {
        match e {
            Expr::Lambda(l) => params(&l.args).iter().filter_map(|p| p.default).all(|d| self.steady(m, d)),
            Expr::Name(_) | Expr::Attribute(_) => {
                let Some(name) = crate::model::dotted(e) else { return false };
                let mut pieces = name.split('.');
                let mut found = self.resolve(m, pieces.next().unwrap_or(""), 0);
                while let Some(Found::Module(x)) = found {
                    let Some(piece) = pieces.next() else { return true };
                    found = self.member(x, piece, 0);
                }
                let Some(Found::Own(x, name)) = found else { return true };
                x == m || !self.modules[x].changing.contains(&name) && !pieces.any(|p| self.sets_attribute(p))
            }
            Expr::Call(c) => {
                // a new container holds what the other has at that moment
                let now = |a: &'static Expr| self.written_out(m, a).is_none_or(|(x, changes)| x == m || !changes);
                c.args.iter().all(now) && crate::model::parts(e).into_iter().all(|e| self.steady(m, e))
            }
            _ => crate::model::parts(e).into_iter().all(|e| self.steady(m, e)),
        }
    }

    /// Whether anything in the program gives an attribute of this name a value
    fn sets_attribute(&self, name: &str) -> bool {
        let operators = ["", "+", "-", "*", "/", "%", "&", "|", "^", "@", "**", "//", "<<", ">>"];
        let sets = |text: &str| operators.iter().any(|o| text.trim_start().strip_prefix(o).is_some_and(|rest| rest.starts_with('=') && !rest.starts_with("==")));
        let dotted = format!(".{name}");
        self.modules.iter().any(|m| m.source.match_indices(&dotted).any(|(at, _)| sets(&m.source[at + dotted.len()..])))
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
        let mut taken: HashMap<String, Holder> = reach.builtins.iter().chain(&self.variables).map(|n| (n.clone(), Holder::Builtin)).collect();
        let mut names = Names::default();
        for &m in reach.imported.union(&reach.tried) {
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
        for &m in reach.imported.union(&reach.tried) {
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
        let failed = import.from.as_deref().is_some_and(|f| f.starts_with(FAILED));
        let there = |a: &&Alias| failed && matches!(&a.target, Raw::External(spec) if !spec.starts_with(FAILED_NAME));
        let list: Vec<String> = import
            .aliases
            .iter()
            .filter(|a| !there(a))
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
                let last = if import.locals.contains(&bind) { &bind } else { names.own.get(&(m, bind.clone()))? };
                Some(format!("{last} = {}", names.own.get(&(x, name))?))
            })
        });
        let mut all: Vec<String> = copies.collect();
        if failed {
            let libraries = import.aliases.iter().filter(there).filter_map(|a| {
                let written = a.written.as_ref()?;
                let last = names.and_then(|n| n.external.get(&(m, a.bind.clone()))).unwrap_or(&a.bind);
                Some(if written.split('.').next() == Some(last.as_str()) { format!("import {written}") } else { format!("import {written} as {last}") })
            });
            all.extend(libraries);
            all.extend(external);
        } else {
            all.splice(0..0, external);
        }
        (!all.is_empty()).then(|| all.join("; "))
    }

    /// The statement as it reads in the joined program
    fn write(&self, m: usize, i: usize, reach: &Reach, names: &Names, written: &lazy::Output) -> Result<String, Problem> {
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
        let uses = reach.uses.get(&(m, i)).map_or(&[][..], |u| u.as_slice());
        let picks: Vec<(usize, usize)> = uses.iter().filter_map(|u| if let Use::Pick { start, end, .. } = u { Some((*start, *end)) } else { None }).collect();
        for u in uses {
            match u {
                // `Pick` writes these
                Use::Name { start: from, .. } if picks.iter().any(|(a, b)| a <= from && from < b) => {}
                Use::Pick { start: from, end: to, by, of, local, default } => {
                    let value = |full: &Option<Vec<(String, usize)>>| match full {
                        None => default.map(|(a, b)| source[a..b].to_string()),
                        Some(full) => match self.follow(m, full, false, local) {
                            Ok((Found::Own(x, name), _)) => names.own.get(&(x, name)).cloned(),
                            _ => None,
                        },
                    };
                    let written = of.iter().map(|(name, full)| Some((name, value(full)?))).collect::<Option<Vec<_>>>();
                    let Some(mut written) = written else { return Err(self.problem(m, *from, "getattr() with a module")) };
                    // the last one needs no question
                    let last = written.pop().map(|w| w.1).unwrap_or_default();
                    let with = |quote: char| {
                        let asked: String = written.iter().map(|(name, value)| format!("{value} if {by} == {quote}{name}{quote} else ")).collect();
                        format!("({asked}{last})")
                    };
                    // one of the quotes may be that of an f-string around this
                    let fits = |text: &String| ast::Suite::parse(&format!("{}{text}{}", &source[start..*from], &source[*to..end]), "<statement>").is_ok();
                    let Some(text) = ['"', '\''].into_iter().map(with).find(fits) else { return Err(self.problem(m, *from, "getattr() with a module inside this text")) };
                    edits.push((*from, *to, text));
                }
                Use::Name { start: from, chain, store, local, shown } => {
                    let (found, used) = self.follow(m, chain, *store, local).map_err(|what| self.problem(m, *from, what))?;
                    let last = match found {
                        Found::Own(x, name) => names.own.get(&(x, name)),
                        Found::External(x, name) => names.external.get(&(x, name)),
                        // a variable holds it: a literal here could end an f-string
                        Found::Builtin if m != 0 && matches!(chain[0].0.as_str(), "__name__" | "__file__") => {
                            let name = &chain[0].0;
                            if *shown {
                                return Err(self.problem(m, start, format!("{{{name}=}} in an imported module")));
                            }
                            edits.push((*from, chain[0].1, format!("{name}{MARK}{m}")));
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
                    let mut text = self.calls(m, *from, written);
                    text.extend(module.imports.get(from).and_then(|x| self.write_import(m, x, Some(names))));
                    edits.push((*from, *to, if text.is_empty() { "pass".to_string() } else { text.join("; ") }));
                }
                Use::Look { start: from, .. } | Use::Ask { start: from, .. } => return Err(self.problem(m, *from, "getattr() with a module")),
                Use::Default { start: from, end: to } => edits.push((*from, *to, "(".to_string())),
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
    let mut linker = Linker { root, libraries: libraries.map(Path::to_path_buf), failures: Vec::new(), lacks_own: false, modules: Vec::new(), ids: HashMap::new(), settled: Vec::new(), replaced: Vec::new(), variables: HashSet::new(), noisy: HashSet::new() };
    linker.load("__main__", Some(&entry), false)?;
    if linker.modules.len() == 1 && !linker.lacks_own {
        return whole();
    }
    linker.inner_imports()?;
    linker.noisy = linker.in_order()?;
    let reach = linker.reach()?;
    let names = linker.names(&reach)?;
    let mut out = lazy::Output::default();
    linker.emit(0, &reach, &names, &mut out)?;
    Ok(out.finish(linker.failures.clone()))
}
