//! Imports that fail when the finished program runs. Python tells a program so
//! with an `ImportError`, and many programs have something else to do then.
use crate::model::{dotted, name_of};
use rustpython_ast::text_size::TextRange;
use rustpython_ast::{self as ast, Expr, Fold, Ranged, Stmt};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

/// What a failing import raises
#[derive(Debug, Clone)]
pub struct Failure {
    pub class: &'static str,
    pub text: String,
    /// The `name` of the exception
    pub name: Option<String>,
    /// What to tell the user is not there
    what: String,
}

impl Failure {
    pub fn no_module(name: &str) -> Failure {
        Failure { class: "ModuleNotFoundError", text: format!("No module named '{name}'"), name: Some(name.to_string()), what: name.to_string() }
    }
    pub fn no_parent() -> Failure {
        Failure { class: "ImportError", text: "attempted relative import with no known parent package".to_string(), name: None, what: String::new() }
    }
    pub fn no_name(module: &str, name: &str) -> Failure {
        Failure { class: "ImportError", text: format!("cannot import name '{name}' from '{module}'"), name: Some(module.to_string()), what: format!("{module}.{name}") }
    }
}

/// The module name the linker writes for an import that it found to fail
pub const FAILED: &str = "__failed_import_";

/// The names of a module of Python 3.12; `None` if it cannot be listed
type Names = Option<HashSet<&'static str>>;

struct Python {
    modules: HashMap<&'static str, Names>,
    failures: HashMap<&'static str, Failure>,
}

/// Modules and names of Python 3.12 on the system that converts
fn python() -> &'static Python {
    static PYTHON: OnceLock<Python> = OnceLock::new();
    PYTHON.get_or_init(|| {
        let absent = if cfg!(windows) { '-' } else { '+' };
        let here = |word: &'static str| (!word.starts_with(absent)).then(|| word.trim_start_matches(['+', '-']));
        let mut python = Python { modules: HashMap::new(), failures: HashMap::new() };
        for line in include_str!("python312.txt").lines().filter(|l| !l.starts_with('#')) {
            if let Some(line) = line.strip_prefix('!') {
                let mut parts = line.splitn(4, ' ');
                let mut next = || parts.next().unwrap_or("");
                let (module, class, name, text) = (next(), next(), next(), next());
                let class = if class == "ImportError" { "ImportError" } else { "ModuleNotFoundError" };
                if cfg!(windows) {
                    let name = Some(name).filter(|n| *n != "-").map(str::to_string);
                    python.failures.insert(module, Failure { class, text: text.to_string(), name, what: module.to_string() });
                }
                continue;
            }
            let mut words = line.split(' ');
            let Some(module) = words.next().and_then(here) else { continue };
            let names: HashSet<&str> = words.filter_map(here).collect();
            python.modules.insert(module, (!names.contains("*")).then_some(names));
        }
        python
    })
}

/// Whether the folder has a stand-in crate for the library
pub fn stand_in(libraries: Option<&Path>, name: &str) -> bool {
    libraries.is_some_and(|l| l.join(name).join("src/lib.rs").is_file())
}

/// Why an import of `module` fails when the program runs, if it does
pub fn missing(module: &str, libraries: Option<&Path>) -> Option<Failure> {
    let python = python();
    let top = module.split('.').next().unwrap_or(module);
    if stand_in(libraries, top) {
        return None;
    }
    for end in module.match_indices('.').map(|(i, _)| i).chain([module.len()]) {
        let part = &module[..end];
        if let Some(failure) = python.failures.get(part) {
            return Some(failure.clone());
        }
        if python.modules.contains_key(part) {
            continue;
        }
        // `os.path` is a module under another name; some packages are not listed
        let (package, last) = part.rsplit_once('.').unwrap_or((part, ""));
        if part == "os.path" || (part != top && python.modules.get(top).is_some_and(Option::is_none) && !python.modules.keys().any(|m| m.starts_with(&format!("{top}.")))) {
            return None;
        }
        let mut failure = Failure::no_module(part);
        if !last.is_empty() && !python.modules.keys().any(|m| m.strip_prefix(package).is_some_and(|rest| rest.starts_with('.'))) {
            failure.text.push_str(&format!("; '{package}' is not a package"));
        }
        return Some(failure);
    }
    None
}

/// Why `from module import name` fails, if the module is there and lacks the name
fn lacks(module: &str, name: &str) -> Option<Failure> {
    let names = python().modules.get(module)?.as_ref()?;
    let there = name == "*" || name.starts_with("__") || names.contains(name) || python().modules.contains_key(format!("{module}.{name}").as_str());
    let own = || python().failures.get(format!("{module}.{name}").as_str()).cloned();
    (!there).then(|| own().unwrap_or_else(|| Failure::no_name(module, name)))
}

/// Why `from module import names` fails, if it does
pub fn missing_from<'a>(module: &str, names: impl Iterator<Item = &'a str>, libraries: Option<&Path>) -> Option<Failure> {
    let top = module.split('.').next().unwrap_or(module);
    missing(module, libraries).or_else(|| {
        let mut names = names;
        names.find_map(|n| lacks(module, n).filter(|_| !stand_in(libraries, top)))
    })
}

/// Which of the names in `from module import ...` is the first that is not
/// there, and why
pub fn failing_name(module: &str, names: &[ast::Alias], libraries: Option<&Path>) -> Option<(usize, Failure)> {
    (0..names.len()).find_map(|i| Some((i, missing_from(module, std::iter::once(names[i].name.as_str()), libraries)?)))
}

/// Whether the handler is there for an import that fails
pub fn catches(handler: &ast::ExceptHandler) -> bool {
    let ast::ExceptHandler::ExceptHandler(h) = handler;
    h.type_.as_deref().is_none_or(|e| match e {
        Expr::Tuple(t) => t.elts.iter().any(is_import_error),
        e => is_import_error(e),
    })
}
fn is_import_error(e: &Expr) -> bool {
    dotted(e).is_some_and(|n| matches!(n.trim_start_matches("builtins."), "ImportError" | "ModuleNotFoundError" | "Exception" | "BaseException"))
}
fn suppresses(x: &ast::StmtWith) -> bool {
    x.items.iter().any(|i| match &i.context_expr {
        Expr::Call(c) => dotted(&c.func).is_some_and(|n| n.rsplit('.').next() == Some("suppress")) && c.args.iter().any(is_import_error),
        _ => false,
    })
}

/// The blocks of a statement, and whether an `ImportError` in each is caught;
/// a function or class is a block of its own
fn each_block(s: &mut Stmt, caught: bool, f: &mut dyn FnMut(&mut Vec<Stmt>, bool)) {
    match s {
        Stmt::Try(x) => {
            f(&mut x.body, caught || x.handlers.iter().any(catches));
            for ast::ExceptHandler::ExceptHandler(h) in &mut x.handlers {
                f(&mut h.body, caught);
            }
            f(&mut x.orelse, caught);
            f(&mut x.finalbody, caught);
        }
        Stmt::If(x) => {
            f(&mut x.body, caught);
            f(&mut x.orelse, caught);
        }
        Stmt::For(x) => {
            f(&mut x.body, caught);
            f(&mut x.orelse, caught);
        }
        Stmt::While(x) => {
            f(&mut x.body, caught);
            f(&mut x.orelse, caught);
        }
        Stmt::With(x) => {
            let quiet = suppresses(x);
            f(&mut x.body, caught || quiet);
        }
        _ => {}
    }
}

/// Whether the program is ready for an `ImportError` from something it calls:
/// then one in a function may be caught by whoever called it
fn expects_from_calls(body: &[Stmt]) -> bool {
    struct Finder(bool);
    impl Fold<TextRange> for Finder {
        type TargetU = TextRange;
        type Error = ();
        type UserContext = ();
        fn will_map_user(&mut self, _: &TextRange) {}
        fn map_user(&mut self, user: TextRange, (): ()) -> Result<TextRange, ()> {
            Ok(user)
        }
        fn fold_stmt_try(&mut self, x: ast::StmtTry) -> Result<ast::StmtTry, ()> {
            let names_it = x.handlers.iter().any(|ast::ExceptHandler::ExceptHandler(h)| {
                let one = |e: &Expr| dotted(e).is_some_and(|n| matches!(n.as_str(), "ImportError" | "ModuleNotFoundError"));
                h.type_.as_deref().is_some_and(|e| matches!(e, Expr::Tuple(t) if t.elts.iter().any(one)) || one(e))
            });
            self.0 |= names_it && Look::at(&x.body).calls;
            ast::fold::fold_stmt_try(self, x)
        }
    }
    let mut finder = Finder(false);
    for s in body {
        let _ = finder.fold_stmt(s.clone());
    }
    finder.0
}

/// Where the imports are whose failure the code around them catches
pub fn caught(body: &[Stmt]) -> HashSet<usize> {
    fn walk(body: &mut Vec<Stmt>, caught: bool, out: &mut HashSet<usize>) {
        for s in body {
            match s {
                Stmt::Import(_) | Stmt::ImportFrom(_) if caught => {
                    out.insert(s.range().start().to_usize());
                }
                Stmt::FunctionDef(x) => walk(&mut x.body, false, out),
                Stmt::AsyncFunctionDef(x) => walk(&mut x.body, false, out),
                Stmt::ClassDef(x) => walk(&mut x.body, caught, out),
                _ => each_block(s, caught, &mut |b, c| walk(b, c, out)),
            }
        }
    }
    let mut out = HashSet::new();
    walk(&mut body.to_vec(), false, &mut out);
    out
}

/// What a piece of code mentions and gives a value
#[derive(Default)]
struct Look {
    /// Every name in it, also in the functions inside it
    mentions: HashSet<String>,
    /// The names it binds in its own scope, and whether only ever to `None`
    binds: HashMap<String, bool>,
    /// `self.x = ...`, in the same way
    attributes: HashMap<(String, String), bool>,
    yields: bool,
    calls: bool,
    /// A `return` with a value, and one with a value other than `None`
    returns: bool,
    useful: bool,
    declared: Vec<Stmt>,
    /// Inside a function in it
    inner: usize,
}

fn is_none(e: &Expr) -> bool {
    matches!(e, Expr::Constant(c) if c.value == ast::Constant::None)
}

impl Look {
    fn at(body: &[Stmt]) -> Look {
        let mut look = Look::default();
        for s in body {
            let _ = look.fold_stmt(s.clone());
        }
        look
    }
    fn bind(&mut self, name: &str, none: bool) {
        if self.inner == 0 {
            *self.binds.entry(name.to_string()).or_insert(true) &= none;
        }
    }
    fn target(&mut self, e: &Expr, none: bool) {
        match e {
            Expr::Name(n) => self.bind(n.id.as_str(), none),
            Expr::Attribute(a) if self.inner == 0 => {
                if let Some(of) = name_of(&a.value) {
                    *self.attributes.entry((of.to_string(), a.attr.to_string())).or_insert(true) &= none;
                }
            }
            Expr::Tuple(t) => t.elts.iter().for_each(|e| self.target(e, false)),
            Expr::List(t) => t.elts.iter().for_each(|e| self.target(e, false)),
            Expr::Starred(x) => self.target(&x.value, false),
            _ => {}
        }
    }
    fn inside(&mut self, s: Stmt) -> Result<Stmt, ()> {
        self.inner += 1;
        let out = ast::fold::fold_stmt(self, s);
        self.inner -= 1;
        out
    }
}

impl Fold<TextRange> for Look {
    type TargetU = TextRange;
    type Error = ();
    type UserContext = ();
    fn will_map_user(&mut self, _: &TextRange) {}
    fn map_user(&mut self, user: TextRange, (): ()) -> Result<TextRange, ()> {
        Ok(user)
    }
    fn fold_stmt(&mut self, s: Stmt) -> Result<Stmt, ()> {
        match &s {
            Stmt::FunctionDef(f) => {
                self.bind(f.name.as_str(), false);
                return self.inside(s);
            }
            Stmt::AsyncFunctionDef(f) => {
                self.bind(f.name.as_str(), false);
                return self.inside(s);
            }
            Stmt::ClassDef(c) => {
                self.bind(c.name.as_str(), false);
                return self.inside(s);
            }
            Stmt::Import(x) => {
                for a in &x.names {
                    let name = a.asname.as_ref().map_or_else(|| a.name.split('.').next().unwrap_or(""), |n| n.as_str());
                    self.bind(name, false);
                }
            }
            Stmt::ImportFrom(x) => x.names.iter().for_each(|a| self.bind(a.asname.as_ref().unwrap_or(&a.name).as_str(), false)),
            Stmt::Assign(x) => x.targets.iter().for_each(|t| self.target(t, is_none(&x.value))),
            Stmt::AnnAssign(x) if x.value.is_some() => self.target(&x.target, false),
            Stmt::AugAssign(x) => self.target(&x.target, false),
            Stmt::For(x) => self.target(&x.target, false),
            Stmt::With(x) => x.items.iter().filter_map(|i| i.optional_vars.as_deref()).for_each(|e| self.target(e, false)),
            Stmt::Return(x) if self.inner == 0 => {
                self.returns |= x.value.is_some();
                self.useful |= x.value.as_deref().is_some_and(|e| !is_none(e));
            }
            Stmt::Global(_) | Stmt::Nonlocal(_) if self.inner == 0 => self.declared.push(s.clone()),
            _ => {}
        }
        ast::fold::fold_stmt(self, s)
    }
    fn fold_expr(&mut self, e: Expr) -> Result<Expr, ()> {
        match &e {
            Expr::Name(n) => {
                self.mentions.insert(n.id.to_string());
            }
            Expr::NamedExpr(x) => self.target(&x.target, false),
            Expr::Call(_) => self.calls |= self.inner == 0,
            Expr::Yield(_) | Expr::YieldFrom(_) => self.yields |= self.inner == 0,
            _ => {}
        }
        ast::fold::fold_expr(self, e)
    }
}

/// The statements of the handlers of `try: import x` that give a name of those
/// imports another value, each with whether it never runs, when all of the
/// imports work. `calm` says that running what is imported raises nothing, and
/// `starred` are the names that `import *` gives
pub fn fallbacks<'a>(x: &'a ast::StmtTry, calm: bool, starred: &[String]) -> Vec<(bool, &'a Stmt)> {
    let (imports, others): (Vec<&Stmt>, Vec<&Stmt>) = x.body.iter().partition(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)));
    let names: HashSet<String> = imports.into_iter().flat_map(|s| Look::at(std::slice::from_ref(s)).binds.into_keys()).chain(starred.iter().cloned()).collect();
    // whether the rest of the `try` raises nothing, or at least no `ImportError`
    let plain = |s: &Stmt, any_value: bool| match s {
        Stmt::Pass(_) => true,
        Stmt::Assign(a) => (any_value || matches!(*a.value, Expr::Constant(_))) && a.targets.iter().all(|t| matches!(t, Expr::Name(_))),
        Stmt::Expr(e) => any_value || matches!(*e.value, Expr::Constant(_)),
        _ => false,
    };
    let silent = calm && others.iter().all(|s| plain(s, false));
    let no_import_error = others.iter().all(|s| plain(s, true) && !Look::at(std::slice::from_ref(*s)).calls);
    let mut out = Vec::new();
    for ast::ExceptHandler::ExceptHandler(h) in &x.handlers {
        let one = |e: &Expr| dotted(e).is_some_and(|n| matches!(n.as_str(), "ImportError" | "ModuleNotFoundError"));
        let only = h.type_.as_deref().is_some_and(|e| matches!(e, Expr::Tuple(t) if t.elts.iter().all(one)) || one(e));
        let again = h.body.iter().filter(|s| Look::at(std::slice::from_ref(*s)).binds.keys().any(|n| names.contains(n)));
        out.extend(again.map(|s| (silent || only && no_import_error, s)));
    }
    out
}

/// What the rest of a function or of the module says, needed to see what the
/// code that never runs would still have meant
struct Scope {
    module: bool,
    /// Without the code that never runs
    left: Look,
}

/// Makes each import that fails, in a `try` that catches it, raise what Python
/// raises. What follows it in the block never runs. The part of that which
/// needs the library goes; its names stay as variables that never get a value
pub struct Missing<'a> {
    pub libraries: Option<&'a Path>,
    /// What the linker found, by the number in the name it wrote
    pub failures: &'a [Failure],
    /// Leave out all that never runs, also what does not need the library
    pub drop_all: bool,
    /// The names of what is not there
    pub found: Vec<String>,
    /// What the module itself gives a value, as in `Look`
    given: HashMap<String, bool>,
    /// An import that fails in a function may be caught by what called it
    from_calls: bool,
    /// Looking ahead, without functions
    ahead: bool,
    /// What the handlers around this give a value when an import fails
    regiven: HashSet<String>,
    /// What the module gives a value other than by an import
    own: HashSet<String>,
    pub names: HashSet<String>,
    /// What cannot be converted, and where
    pub clash: Option<(u32, String)>,
}

const NEVER: &str = "never_given";

impl<'a> Missing<'a> {
    pub fn new(libraries: Option<&'a Path>, failures: &'a [Failure], drop_all: bool) -> Missing<'a> {
        Missing { libraries, failures, drop_all, found: Vec::new(), given: HashMap::new(), from_calls: false, ahead: false, regiven: HashSet::new(), own: HashSet::new(), names: HashSet::new(), clash: None }
    }

    pub fn program(&mut self, body: &mut Vec<Stmt>) {
        self.from_calls = expects_from_calls(body);
        self.scope(body, None);
    }

    /// The module, or a function with these parameters
    fn scope(&mut self, body: &mut Vec<Stmt>, args: Option<&ast::Arguments>) {
        let module = args.is_none();
        let mut trial = body.clone();
        let was = std::mem::replace(&mut self.ahead, true);
        let empty = Scope { module, left: Look::default() };
        let caught = self.from_calls && !module;
        self.block(&mut trial, caught, &empty);
        self.ahead = was;
        let scope = Scope { module, left: Look::at(&trial) };
        if module {
            self.given = scope.left.binds.clone();
            let mut own = HashSet::new();
            self.taken(&mut trial, &mut own, true);
            self.own = own;
        }
        self.block(body, caught, &scope);
        let mut own: HashSet<String> = args.into_iter().flat_map(every_arg).map(|a| a.arg.to_string()).collect();
        own.extend(scope.left.declared.iter().flat_map(declares).filter(|n| !module && self.own.contains(*n)).map(str::to_string));
        self.taken(body, &mut own, false);
    }

    /// Notes what these statements give a value other than by an import. A
    /// library's name that comes after such a value would not be seen
    fn taken(&mut self, body: &mut Vec<Stmt>, own: &mut HashSet<String>, module: bool) {
        for s in body {
            let binds = Look::at(std::slice::from_ref(s)).binds;
            let mut imported = HashSet::new();
            match s {
                Stmt::Import(_) | Stmt::ImportFrom(_) => {
                    let mut names: Vec<&String> = binds.keys().filter(|n| own.contains(*n) && !module).collect();
                    names.sort();
                    if let Some(name) = names.first().filter(|_| self.clash.is_none()) {
                        self.clash = Some((s.range().start().into(), format!("{name} is given a value here and then, by an import, another")));
                    }
                    continue;
                }
                Stmt::If(x) if matches!(&*x.test, Expr::Constant(c) if c.value == ast::Constant::Bool(false)) => {
                    self.taken(&mut x.orelse, own, module);
                    continue;
                }
                Stmt::FunctionDef(_) | Stmt::AsyncFunctionDef(_) | Stmt::ClassDef(_) => {}
                _ => each_block(s, false, &mut |b, _| {
                    imported_in(b, &mut imported);
                    self.taken(b, own, module);
                }),
            }
            own.extend(binds.into_keys().filter(|n| !imported.contains(n)));
        }
    }

    fn block(&mut self, body: &mut Vec<Stmt>, caught: bool, scope: &Scope) {
        for i in 0..body.len() {
            if let Some((before, failed, failure)) = Some(&body[i]).filter(|_| caught).and_then(|s| self.failing(s)) {
                let tail = body.split_off(i + 1);
                let whole = body.pop();
                let hides = |s: &Stmt| Look::at(std::slice::from_ref(s)).binds.keys().any(|n| scope.left.binds.contains_key(n));
                // what nothing may need is left out too, if it hides nothing
                let left_out = self.drop_all && before.as_ref().is_some_and(|s| matches!(s, Stmt::ImportFrom(_)) && (self.ahead || !hides(s)));
                let (before, failed) = if left_out { (None, whole.unwrap_or(failed)) } else { (before, failed) };
                body.extend(before);
                self.leave(body, &failed, &failure, tail, scope);
                return;
            }
            self.inside(&mut body[i], caught, scope);
        }
    }

    fn inside(&mut self, s: &mut Stmt, caught: bool, scope: &Scope) {
        let around = self.regiven.clone();
        if let Stmt::Try(x) = s {
            self.settle(x);
            for ast::ExceptHandler::ExceptHandler(h) in x.handlers.iter().filter(|h| catches(h)) {
                self.regiven.extend(Look::at(&h.body).binds.into_keys());
            }
        }
        match s {
            Stmt::FunctionDef(x) if !self.ahead => self.scope(&mut x.body, Some(&x.args)),
            Stmt::AsyncFunctionDef(x) if !self.ahead => self.scope(&mut x.body, Some(&x.args)),
            Stmt::ClassDef(x) => self.block(&mut x.body, caught, scope),
            // only for annotations, which then say nothing
            Stmt::If(x) if dotted(&x.test).is_some_and(|n| matches!(n.as_str(), "TYPE_CHECKING" | "typing.TYPE_CHECKING")) => {
                let (gone, mut kept): (Vec<Stmt>, Vec<Stmt>) = std::mem::take(&mut x.body).into_iter().partition(|s| self.failing(s).is_some());
                self.names.extend(Look::at(&gone).binds.into_keys());
                if kept.is_empty() {
                    kept.push(Stmt::Pass(ast::StmtPass { range: x.range }));
                }
                x.body = kept;
                x.test = Box::new(constant(x.range, ast::Constant::Bool(false)));
                self.block(&mut x.orelse, caught, scope);
            }
            _ => each_block(s, caught, &mut |b, c| self.block(b, c, scope)),
        }
        self.regiven = around;
    }

    /// `except ImportError: json = None` after an import that works never runs,
    /// so the name is the library's and nothing else
    fn settle(&mut self, x: &mut ast::StmtTry) {
        let imports: Vec<&Stmt> = x.body.iter().filter(|s| matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_))).collect();
        if imports.is_empty() || imports.iter().any(|s| self.failing(s).is_some()) {
            return;
        }
        let found: Vec<(bool, TextRange)> = fallbacks(x, true, &[]).into_iter().map(|(never, s)| (never, s.range())).collect();
        if let Some((_, range)) = found.iter().find(|(never, _)| !never) {
            // something else in the `try` may get here
            self.clash = Some((range.start().into(), "a library's name given another value where the import worked".to_string()));
            return;
        }
        for ast::ExceptHandler::ExceptHandler(h) in &mut x.handlers {
            h.body.retain(|s| !found.iter().any(|(_, range)| *range == s.range()));
            if h.body.is_empty() {
                h.body.push(Stmt::Pass(ast::StmtPass { range: h.range }));
            }
        }
    }

    /// The failure, and after it what the code that never runs still means
    fn leave(&mut self, body: &mut Vec<Stmt>, failed: &Stmt, failure: &Failure, tail: Vec<Stmt>, scope: &Scope) {
        let range = failed.range();
        body.push(raise(range, failure));
        if self.ahead {
            return;
        }
        self.found.extend(Some(failure.what.clone()).filter(|w| !w.is_empty()));
        let mut gone = vec![failed.clone()];
        let mut needs: HashSet<String> = Look::at(&gone).binds.into_keys().collect();
        let mut kept = Vec::new();
        for mut s in tail {
            let look = Look::at(std::slice::from_ref(&s));
            if matches!(s, Stmt::Global(_) | Stmt::Nonlocal(_)) {
                body.push(s);
            } else if self.drop_all || !look.mentions.is_disjoint(&needs) || self.failing(&s).is_some() || undone(&s, &look, scope) {
                needs.extend(look.binds.into_keys());
                gone.push(s);
            } else {
                self.inside(&mut s, true, scope);
                kept.push(s);
            }
        }
        let look = Look::at(&gone);
        let globals: HashSet<&str> = scope.left.declared.iter().chain(&look.declared).flat_map(declares).collect();
        let (mut binds, mut attributes): (Vec<_>, Vec<_>) = (look.binds.into_keys().collect(), look.attributes.into_keys().collect());
        binds.sort();
        attributes.sort();
        for name in binds.into_iter().filter(|n| n != "*") {
            self.names.insert(name.clone());
            let (global, given) = (scope.module || globals.contains(name.as_str()), scope.left.binds.get(&name));
            let given = if global { given.into_iter().chain(self.given.get(&name)).all(|none| *none) } else { given.is_none_or(|none| *none) };
            if given && !(global && builtin(&name)) {
                body.push(unset(range, named(range, &name, true)));
            }
        }
        for key in attributes {
            if scope.left.attributes.get(&key).is_none_or(|none| *none) {
                let of = Box::new(named(range, &key.0, false));
                body.push(unset(range, Expr::Attribute(ast::ExprAttribute { range, value: of, attr: key.1.into(), ctx: ast::ExprContext::Store })));
            }
        }
        body.extend(look.declared);
        let (yields, returns) = (look.yields && !scope.left.yields, look.returns && !scope.left.useful);
        if yields || returns {
            body.push(unset(range, named(range, NEVER, true)));
            let value = || Some(Box::new(named(range, NEVER, false)));
            if yields {
                let given = Expr::Yield(ast::ExprYield { range, value: value() });
                body.push(Stmt::Expr(ast::StmtExpr { range, value: Box::new(given) }));
            }
            if returns && !look.yields && !scope.left.yields {
                kept.push(Stmt::Return(ast::StmtReturn { range, value: value() }));
            }
        }
        body.extend(kept);
    }

    /// The import of what is there, if that comes first, the rest, and why it
    /// fails
    fn failing(&self, s: &Stmt) -> Option<(Option<Stmt>, Stmt, Failure)> {
        match s {
            Stmt::Import(x) => {
                let (at, what) = x.names.iter().enumerate().find_map(|(i, a)| Some((i, missing(a.name.as_str(), self.libraries)?)))?;
                let some = |names: &[ast::Alias]| Stmt::Import(ast::StmtImport { range: x.range, names: names.to_vec() });
                Some(((at > 0).then(|| some(&x.names[..at])), some(&x.names[at..]), what))
            }
            Stmt::ImportFrom(x) if x.level.as_ref().is_some_and(|l| l.to_u32() > 0) => Some((None, s.clone(), Failure::no_parent())),
            Stmt::ImportFrom(x) => {
                let module = x.module.as_ref()?.as_str();
                if let Some(known) = module.strip_prefix(FAILED).and_then(|n| self.failures.get(n.parse::<usize>().ok()?)) {
                    return Some((None, s.clone(), known.clone()));
                }
                let (at, what) = failing_name(module, &x.names, self.libraries)?;
                // those before it are there, unless a handler sees to them
                let (first, rest): (Vec<_>, Vec<_>) = x.names.iter().cloned().enumerate().partition(|(i, a)| *i < at && !self.regiven.contains(a.asname.as_ref().unwrap_or(&a.name).as_str()));
                let some = |names: Vec<(usize, ast::Alias)>| Stmt::ImportFrom(ast::StmtImportFrom { range: x.range, module: x.module.clone(), names: names.into_iter().map(|n| n.1).collect(), level: x.level });
                Some(((!first.is_empty()).then(|| some(first)), some(rest), what))
            }
            _ => None,
        }
    }
}

/// A definition that is never reached defines nothing; an import may stay where
/// it hides no other, so that what is used after a check converts
fn undone(s: &Stmt, look: &Look, scope: &Scope) -> bool {
    match s {
        Stmt::Import(_) | Stmt::ImportFrom(_) => !scope.module || look.binds.keys().any(|n| scope.left.binds.contains_key(n)),
        Stmt::FunctionDef(_) | Stmt::AsyncFunctionDef(_) | Stmt::ClassDef(_) => true,
        _ => false,
    }
}

fn every_arg(args: &ast::Arguments) -> impl Iterator<Item = &ast::Arg> {
    let plain = args.posonlyargs.iter().chain(&args.args).chain(&args.kwonlyargs).map(|a| &a.def);
    plain.chain(args.vararg.as_deref()).chain(args.kwarg.as_deref())
}

/// The names that the `import` statements in this block and those inside it give
fn imported_in(body: &mut Vec<Stmt>, out: &mut HashSet<String>) {
    for s in body {
        if matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
            out.extend(Look::at(std::slice::from_ref(s)).binds.into_keys());
        } else {
            each_block(s, false, &mut |b, _| imported_in(b, out));
        }
    }
}

fn declares(s: &Stmt) -> Vec<&str> {
    match s {
        Stmt::Global(x) => x.names.iter().map(|n| n.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// At the top of a program such a name still means the built-in one
fn builtin(name: &str) -> bool {
    python().modules.get("builtins").and_then(Option::as_ref).is_some_and(|names| names.contains(name))
}

fn named(range: TextRange, name: &str, store: bool) -> Expr {
    let ctx = if store { ast::ExprContext::Store } else { ast::ExprContext::Load };
    Expr::Name(ast::ExprName { range, id: name.into(), ctx })
}
fn constant(range: TextRange, value: ast::Constant) -> Expr {
    Expr::Constant(ast::ExprConstant { range, value, kind: None })
}

/// `target: object = None`, where it never runs
fn unset(range: TextRange, target: Expr) -> Stmt {
    let simple = matches!(target, Expr::Name(_));
    let (target, annotation) = (Box::new(target), Box::new(named(range, "object", false)));
    Stmt::AnnAssign(ast::StmtAnnAssign { range, target, annotation, value: Some(Box::new(constant(range, ast::Constant::None))), simple })
}

/// `raise ModuleNotFoundError("No module named '...'", name='...')`
fn raise(range: TextRange, failure: &Failure) -> Stmt {
    let keywords = failure.name.iter().map(|name| ast::Keyword { range, arg: Some("name".into()), value: constant(range, ast::Constant::Str(name.clone())) });
    let made = Expr::Call(ast::ExprCall {
        range,
        func: Box::new(named(range, failure.class, false)),
        args: vec![constant(range, ast::Constant::Str(failure.text.clone()))],
        keywords: keywords.collect(),
    });
    Stmt::Raise(ast::StmtRaise { range, exc: Some(Box::new(made)), cause: None })
}
