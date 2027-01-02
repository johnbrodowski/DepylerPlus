//! Follows the program's modules as Python loads them, to be sure that what
//! was decided about their names without running them is right.
//!
//! While a module loads, a name can be missing or still mean something else.
//! That matters where modules import each other, where a module calls its own
//! functions on the way, and where an import that fails is caught.

use super::{blocks, defines, end_of, imports_in, local_imports, never_runs, raises_import_error, start_of, Found, Import, Linker, Raw, Use};
use crate::model::{params, Body};
use crate::Problem;
use rustpython_parser::ast::{Expr, Stmt};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

/// An imported name that a statement of the module replaces
pub(super) struct Replaced {
    pub module: usize,
    pub name: String,
    /// The statement that imports it, and the one that replaces it
    pub from: usize,
    pub to: usize,
}

/// The modules as they are at one moment
struct Loading {
    /// How far each has come: not at all, at a statement, or to the end
    progress: Vec<Option<usize>>,
    /// The top-level statements, in the order they ran
    log: Vec<(usize, usize)>,
    /// Where in the log each module ends
    ends: HashMap<usize, usize>,
    /// The imports that run code before they fail
    noisy: HashSet<(usize, usize)>,
}

impl Loading {
    fn place(&self, m: usize, i: usize) -> Option<usize> {
        self.log.iter().position(|at| *at == (m, i))
    }

    /// The statements that ran from statement `from` of the module until `to`
    /// was done, in whatever module: where they are in the log
    fn between(&self, m: usize, from: usize, to: usize) -> Range<usize> {
        let start = self.place(m, from);
        let end = self.place(m, to + 1).or_else(|| self.ends.get(&m).copied());
        start.zip(end).filter(|(a, b)| a <= b).map_or(0..0, |(a, b)| a..b)
    }
}

/// What running some statements can come to
#[derive(Default)]
struct Reached {
    /// The names of the program's modules whose value is read
    names: HashSet<(usize, String)>,
    /// The `import` statements that can run
    imports: HashSet<(usize, usize)>,
    /// Those of them whose definitions have been looked at
    followed: HashSet<(usize, String)>,
    /// Those that are used other than by calling them, so that something may
    /// call them later
    handed: HashSet<(usize, String)>,
    /// Every name that follows a dot, and those that are not called there
    attributes: HashSet<String>,
    handed_attributes: HashSet<String>,
    /// Whether anything is called
    calls: bool,
    /// Where in the log it ends: what is defined later cannot be called
    until: usize,
    classes: Vec<(usize, usize)>,
    done: HashSet<(usize, usize)>,
    work: Vec<Piece>,
}

/// Part of a top-level statement: what of it runs
struct Piece {
    module: usize,
    statement: usize,
    from: usize,
    to: usize,
    /// The functions in it are only defined
    defined: bool,
}

/// The bodies of the functions inside these statements
fn function_bodies(body: Body, out: &mut Vec<(usize, usize)>) {
    for s in body {
        let inner = match s {
            Stmt::FunctionDef(f) => &f.body,
            Stmt::AsyncFunctionDef(f) => &f.body,
            Stmt::ClassDef(c) => {
                function_bodies(&c.body, out);
                continue;
            }
            _ => {
                blocks(s).into_iter().for_each(|b| function_bodies(b, out));
                continue;
            }
        };
        out.extend(inner.first().zip(inner.last()).map(|(a, b)| (start_of(a), end_of(b))));
    }
}

/// The annotations in these statements: nothing of the program looks at their
/// values
fn annotations(body: Body, out: &mut Vec<(usize, usize)>) {
    for s in body {
        let (args, returns, inner) = match s {
            Stmt::FunctionDef(f) => (&f.args, &f.returns, &f.body),
            Stmt::AsyncFunctionDef(f) => (&f.args, &f.returns, &f.body),
            Stmt::AnnAssign(a) => {
                out.push((start_of(&*a.annotation), end_of(&*a.annotation)));
                continue;
            }
            Stmt::ClassDef(c) => {
                annotations(&c.body, out);
                continue;
            }
            _ => {
                blocks(s).into_iter().for_each(|b| annotations(b, out));
                continue;
            }
        };
        let given = params(args).into_iter().filter_map(|p| p.ann).chain(returns.as_deref());
        out.extend(given.map(|e| (start_of(e), end_of(e))));
        annotations(inner, out);
    }
}

/// The names after a dot in a piece of source, each with whether it is called
fn attributes(text: &str) -> impl Iterator<Item = (String, bool)> + '_ {
    text.split('.').skip(1).map(|rest| {
        let rest = rest.trim_start();
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let called = rest[name.len()..].trim_start().starts_with('(');
        (name, called)
    })
}

fn decorators(s: &'static Stmt) -> &'static [Expr] {
    match s {
        Stmt::FunctionDef(f) => &f.decorator_list,
        Stmt::AsyncFunctionDef(f) => &f.decorator_list,
        Stmt::ClassDef(c) => &c.decorator_list,
        _ => &[],
    }
}

fn method_name(s: &Stmt) -> Option<&str> {
    match s {
        Stmt::FunctionDef(f) => Some(f.name.as_str()),
        Stmt::AsyncFunctionDef(f) => Some(f.name.as_str()),
        _ => None,
    }
}

/// Finds what running statements can come to, without following values: a
/// class that is mentioned may have any of its methods called that is
/// mentioned too
struct Runs<'a> {
    linker: &'a Linker,
    loading: &'a Loading,
    places: HashMap<(usize, usize), usize>,
    scans: HashMap<(usize, usize), Rc<Vec<Use>>>,
}

impl Runs<'_> {
    fn scan(&mut self, m: usize, i: usize) -> Rc<Vec<Use>> {
        let linker = self.linker;
        self.scans.entry((m, i)).or_insert_with(|| Rc::new(linker.scan(m, &linker.modules[m].body[i]))).clone()
    }

    /// What this part of the log can come to
    fn of(&mut self, ran: Range<usize>) -> Reached {
        let loading = self.loading;
        self.all(ran.end, &loading.log[ran])
    }

    /// The same, where it may also call the functions of this module that the
    /// module has given to something before
    fn with_handed(&mut self, ran: Range<usize>, m: usize) -> Reached {
        let mut out = self.of(ran.clone());
        if out.calls {
            let before: Vec<(usize, usize)> = self.loading.log[..ran.start].iter().filter(|s| s.0 == m).copied().collect();
            let before = self.all(ran.start, &before);
            for name in before.handed.iter().filter(|h| h.0 == m).map(|h| &h.1) {
                for i in self.linker.modules[m].binds.get(name).into_iter().flatten() {
                    if defines(&self.linker.modules[m].body[*i], name) {
                        self.reach(m, *i, &mut out);
                    }
                }
            }
            out.attributes.extend(before.handed_attributes);
            out.classes.extend(before.classes.into_iter().filter(|c| c.0 == m));
            self.finish(&mut out);
        }
        out
    }

    fn all(&mut self, until: usize, seeds: &[(usize, usize)]) -> Reached {
        let mut out = Reached { until, ..Reached::default() };
        for &(m, i) in seeds {
            self.seed(m, i, &mut out);
        }
        self.finish(&mut out);
        out
    }

    fn finish(&mut self, out: &mut Reached) {
        loop {
            while let Some(piece) = out.work.pop() {
                self.follow(&piece, true, out);
            }
            self.methods(out);
            if out.work.is_empty() {
                return;
            }
        }
    }

    /// A top-level statement that runs as its module loads
    fn seed(&mut self, m: usize, i: usize, out: &mut Reached) {
        let linker = self.linker;
        let s = &linker.modules[m].body[i];
        if matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
            return;
        }
        let first = decorators(s).first().map_or(start_of(s), start_of).min(start_of(s));
        let piece = Piece { module: m, statement: i, from: first, to: end_of(s), defined: true };
        // one that calls nothing still reads the names in it
        if linker.effect_free(m, s) {
            self.follow(&piece, false, out);
            return;
        }
        out.work.push(piece);
        // the program's own decorators may call what they are given
        let own = |e: &Expr| {
            let name = crate::model::dotted(if let Expr::Call(c) = e { &c.func } else { e });
            name.is_some_and(|n| matches!(linker.resolve(m, n.split('.').next().unwrap_or(""), 0), Some(Found::Own(..) | Found::Module(_))))
        };
        let inside: Body = if let Stmt::ClassDef(c) = s { &c.body } else { &[] };
        for d in std::iter::once(s).chain(inside).filter(|s| decorators(s).iter().any(own)) {
            if matches!(d, Stmt::ClassDef(_)) {
                self.reach(m, i, out);
            } else {
                out.work.push(Piece { module: m, statement: i, from: start_of(d), to: end_of(d), defined: false });
            }
        }
        if matches!(s, Stmt::ClassDef(c) if c.bases.iter().any(|b| linker.hooked(m, b, 0))) {
            self.reach(m, i, out);
        }
    }

    /// Something mentions what this top-level statement defines
    fn reach(&mut self, m: usize, i: usize, out: &mut Reached) {
        if self.places.get(&(m, i)).is_none_or(|at| *at >= out.until) {
            return;
        }
        let s = &self.linker.modules[m].body[i];
        let class = matches!(s, Stmt::ClassDef(_));
        if class && !out.classes.contains(&(m, i)) {
            out.classes.push((m, i));
        }
        if out.done.insert((m, start_of(s))) {
            out.work.push(Piece { module: m, statement: i, from: start_of(s), to: end_of(s), defined: class });
        }
    }

    /// The methods of the classes reached that something may call
    fn methods(&mut self, out: &mut Reached) {
        for (m, i) in out.classes.clone() {
            let Stmt::ClassDef(c) = &self.linker.modules[m].body[i] else { continue };
            for s in &c.body {
                let called = method_name(s).is_some_and(|n| n.starts_with("__") && n.ends_with("__") || out.attributes.contains(n));
                if called && out.done.insert((m, start_of(s))) {
                    out.work.push(Piece { module: m, statement: i, from: start_of(s), to: end_of(s), defined: false });
                }
            }
        }
    }

    /// Note what a piece reads and, if it `calls`, where that leads
    fn follow(&mut self, piece: &Piece, calls: bool, out: &mut Reached) {
        let linker = self.linker;
        let m = piece.module;
        let module = &linker.modules[m];
        let mut skipped = Vec::new();
        let whole = std::slice::from_ref(&module.body[piece.statement]);
        annotations(whole, &mut skipped);
        if piece.defined {
            function_bodies(whole, &mut skipped);
        }
        let runs = |at: usize| (piece.from..piece.to).contains(&at) && !skipped.iter().any(|(from, to)| (*from..*to).contains(&at));
        for used in self.scan(m, piece.statement).iter() {
            match used {
                Use::Name { start, chain, store, local, .. } if runs(*start) && !*store => {
                    let Ok((Found::Own(x, name), parts)) = linker.follow(m, chain, false, local) else { continue };
                    let after = module.source.get(chain[parts - 1].1..).unwrap_or("");
                    if !after.trim_start().starts_with('(') {
                        out.handed.insert((x, name.clone()));
                    }
                    if calls && out.followed.insert((x, name.clone())) {
                        for i in linker.modules[x].binds.get(&name).into_iter().flatten() {
                            self.reach(x, *i, out);
                        }
                    }
                    out.names.insert((x, name));
                }
                Use::Import { start, .. } if runs(*start) => {
                    out.imports.insert((m, *start));
                }
                _ => {}
            }
        }
        if calls {
            let mut from = piece.from;
            skipped.retain(|(a, _)| (piece.from..piece.to).contains(a));
            skipped.push((piece.to, piece.to));
            skipped.sort_unstable();
            for (a, b) in skipped {
                let text = module.source.get(from..a).unwrap_or("");
                out.calls |= text.contains('(');
                for (name, called) in attributes(text) {
                    if !called {
                        out.handed_attributes.insert(name.clone());
                    }
                    out.attributes.insert(name);
                }
                from = from.max(b);
            }
        }
    }
}

impl Linker {
    /// Follow the imports in the order Python runs them. Gives the imports
    /// that run code before they fail
    pub(super) fn in_order(&self) -> Result<HashSet<(usize, usize)>, Problem> {
        let mut loading = Loading { progress: vec![None; self.modules.len()], log: Vec::new(), ends: HashMap::new(), noisy: HashSet::new() };
        self.start(0, false, &mut loading)?;
        // those in functions run when everything is there
        for m in 0..self.modules.len() {
            let mut inner: Vec<(&usize, &Import)> = self.modules[m].imports.iter().collect();
            inner.sort_by_key(|i| *i.0);
            for (at, import) in inner {
                if self.settled_at(m, *at) {
                    self.start_all(m, *at, import, true, &mut loading)?;
                }
                self.fails_silently(m, *at, import, &mut loading);
            }
        }
        let places = loading.log.iter().enumerate().map(|(at, s)| (*s, at)).collect();
        let mut runs = Runs { linker: self, loading: &loading, places, scans: HashMap::new() };
        self.replaced_unseen(&loading, &mut runs)?;
        self.functions_wait(&loading, &mut runs)?;
        Ok(loading.noisy)
    }

    /// Whether an import is in a `try` whose fallback was left out
    fn settled_at(&self, m: usize, at: usize) -> bool {
        self.settled.iter().any(|(of, from, to)| *of == m && (*from..*to).contains(&at))
    }

    /// Run a module as far as its imports go. `caught` is set where an
    /// `ImportError` does not end the program
    fn start(&self, m: usize, caught: bool, loading: &mut Loading) -> Result<(), Problem> {
        if loading.progress[m].is_some() {
            return Ok(());
        }
        let module = &self.modules[m];
        if caught && !self.quiet(m, &mut HashSet::new()) {
            if let Some(at) = raises_import_error(module.source, module.body) {
                return Err(self.problem(m, at, "an ImportError raised where importing this has something to fall back on"));
            }
        }
        for (i, s) in module.body.iter().enumerate() {
            loading.progress[m] = Some(i);
            loading.log.push((m, i));
            if m != 0 && never_runs(s) {
                continue;
            }
            let mut imports = Vec::new();
            local_imports(std::slice::from_ref(s), &mut imports);
            for s in imports {
                let at = start_of(s);
                let Some(import) = module.imports.get(&at) else { continue };
                self.fails_silently(m, at, import, loading);
                self.start_all(m, at, import, caught || module.caught.contains(&at), loading)?;
            }
        }
        loading.progress[m] = Some(usize::MAX);
        loading.ends.insert(m, loading.log.len());
        Ok(())
    }

    fn start_all(&self, m: usize, at: usize, import: &Import, caught: bool, loading: &mut Loading) -> Result<(), Problem> {
        for a in &import.aliases {
            for x in &a.loads {
                self.start(*x, caught, loading)?;
            }
        }
        let wanted = import.aliases.iter().filter_map(|a| match &a.target {
            Raw::From(x, name) => Some((*x, name.clone())),
            _ => None,
        });
        let starred = import.stars.iter().flat_map(|x| self.exports(*x).into_iter().map(|n| (*x, n)));
        for (x, name) in wanted.chain(starred) {
            // it is still loading: what it has now is not what it will have
            let Some(reached) = loading.progress[x].filter(|i| *i != usize::MAX) else { continue };
            let changes = self.replaced.iter().any(|r| r.module == x && r.name == name && reached < r.to);
            if changes || caught && self.first_given(x, &name).is_none_or(|i| i >= reached) {
                return Err(self.still_loads(m, at, x));
            }
        }
        Ok(())
    }

    fn still_loads(&self, m: usize, at: usize, x: usize) -> Problem {
        self.problem(m, at, format!("importing {} while it is still loading, where that decides what a name means", self.modules[x].name))
    }

    /// The first top-level statement of the module that gives it the name
    fn first_given(&self, m: usize, name: &str) -> Option<usize> {
        let module = &self.modules[m];
        let given = |s: &'static Stmt| {
            let mut imports = Vec::new();
            local_imports(std::slice::from_ref(s), &mut imports);
            imports.iter().filter_map(|s| module.imports.get(&start_of(*s))).any(|i| self.gives(i, name))
        };
        let bound = module.binds.get(name).and_then(|b| b.iter().min()).copied();
        module.body.iter().position(given).into_iter().chain(bound).min()
    }

    /// Whether the `import` gives its module this name
    pub(super) fn gives(&self, import: &Import, name: &str) -> bool {
        import.aliases.iter().any(|a| a.bind == name) || import.stars.iter().any(|x| self.exports(*x).iter().any(|n| n == name))
    }

    /// An import known to fail is not run at all, unless Python does
    /// something before it fails
    fn fails_silently(&self, m: usize, at: usize, import: &Import, loading: &mut Loading) {
        if !import.tried.iter().all(|x| self.silent(*x, &mut HashSet::new())) {
            loading.noisy.insert((m, at));
        }
    }

    /// Whether loading the module does nothing until an import in it fails
    fn silent(&self, m: usize, seen: &mut HashSet<usize>) -> bool {
        if !seen.insert(m) {
            return true;
        }
        for s in self.modules[m].body {
            if matches!(s, Stmt::Import(_) | Stmt::ImportFrom(_)) {
                let loads = self.modules[m].imports.get(&start_of(s)).into_iter().flat_map(|i| &i.aliases).flat_map(|a| &a.loads);
                if !loads.into_iter().all(|x| self.silent(*x, seen)) {
                    return false;
                }
                if self.import_fails(m, s, &mut HashSet::new()).is_some() {
                    return true;
                }
            } else if !self.quiet_statement(m, s, &mut HashSet::new()) {
                return false;
            }
        }
        true
    }

    /// What runs between an import and the statement that replaces a name of
    /// it must not use that name
    fn replaced_unseen(&self, loading: &Loading, runs: &mut Runs) -> Result<(), Problem> {
        for r in &self.replaced {
            let reached = runs.with_handed(loading.between(r.module, r.from, r.to), r.module);
            if reached.names.contains(&(r.module, r.name.clone())) {
                let what = if defines(&self.modules[r.module].body[r.to], &r.name) { "imported and defined" } else { "imported and given a value" };
                return Err(self.problem(r.module, start_of(&self.modules[r.module].body[r.to]), format!("{} is both {what} here", r.name)));
            }
        }
        Ok(())
    }

    /// A function may run while the module it imports from is still loading:
    /// that must not happen before the name is there
    fn functions_wait(&self, loading: &Loading, runs: &mut Runs) -> Result<(), Problem> {
        let mut known: HashMap<(usize, usize), HashSet<(usize, usize)>> = HashMap::new();
        for (m, module) in self.modules.iter().enumerate() {
            let Some(begins) = loading.place(m, 0) else { continue };
            let mut inner = Vec::new();
            imports_in(module.body, &mut inner);
            let mut top = Vec::new();
            local_imports(module.body, &mut top);
            for s in inner {
                let at = start_of(s);
                if top.iter().any(|t| start_of(*t) == at) {
                    continue;
                }
                for a in module.imports.get(&at).into_iter().flat_map(|i| &i.aliases) {
                    let Raw::From(x, name) = &a.target else { continue };
                    let Some(given) = self.first_given(*x, name).filter(|_| *x != 0) else { continue };
                    let ran = loading.between(*x, 0, given);
                    if begins >= ran.end {
                        continue;
                    }
                    if known.entry((*x, given)).or_insert_with(|| runs.of(ran).imports).contains(&(m, at)) {
                        return Err(self.still_loads(m, at, *x));
                    }
                }
            }
        }
        Ok(())
    }
}
