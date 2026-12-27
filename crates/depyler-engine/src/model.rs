//! What the program contains, found before any code is written: functions,
//! classes, imports, and how each function uses its names.
use rustpython_parser::ast::{self, Constant, Ranged};
use rustpython_parser::Parse;
use std::collections::{HashMap, HashSet};

pub type Expr = ast::Expr;
pub type Stmt = ast::Stmt;
/// The syntax tree lives as long as the process
pub type X = &'static Expr;
pub type Body = &'static [Stmt];

#[derive(Clone, Debug)]
pub struct Unsupported {
    pub offset: u32,
    pub what: String,
}
pub type R<T> = Result<T, Unsupported>;

pub fn no<T>(at: u32, what: impl Into<String>) -> R<T> {
    Err(Unsupported { offset: at, what: what.into() })
}
pub fn at(e: &Expr) -> u32 {
    e.range().start().into()
}
pub fn end(s: &Stmt) -> u32 {
    s.range().end().into()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ParamKind {
    Normal,
    KeywordOnly,
    Rest,
    Keywords,
}

#[derive(Clone)]
pub struct Param {
    pub name: String,
    pub ann: Option<X>,
    pub default: Option<X>,
    pub kind: ParamKind,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FnKind {
    Module,
    Plain,
    Method,
    Static,
    ClassMethod,
    Property,
    Setter,
}

pub struct Func {
    pub name: String,
    pub class: Option<usize>,
    pub parent: Option<usize>,
    pub kind: FnKind,
    pub self_name: Option<String>,
    pub params: Vec<Param>,
    pub body: Body,
    pub returns: Option<X>,
    pub offset: u32,
    pub generator: bool,
    /// Added for a base class that calls a method only its subclasses have
    pub stub: bool,
    pub names: HashMap<String, Local>,
    pub globals: HashSet<String>,
    pub nested: HashMap<String, usize>,
}

/// How one function uses one of its own names
#[derive(Clone, Debug)]
pub struct Local {
    pub first: u32,
    pub last: u32,
    /// Times it is given a value; a loop counts as many
    pub sets: usize,
    /// Used by a function that may outlive this moment
    pub captured: bool,
}

#[derive(Clone, Default)]
pub struct DataOpts {
    pub frozen: bool,
    pub order: bool,
    pub no_eq: bool,
}

pub struct FieldDef {
    pub name: String,
    pub ann: Option<X>,
    pub default: Option<X>,
}

/// The settings of a server class; each instance starts with them
#[derive(Clone, Copy)]
pub struct ServerClass {
    pub threading: bool,
    pub daemon_threads: bool,
    pub block_on_close: bool,
    /// `None` leaves what the program set on `TCPServer` itself
    pub reuse_address: Option<bool>,
    pub queue_size: i64,
}

impl Default for ServerClass {
    fn default() -> Self {
        ServerClass { threading: false, daemon_threads: false, block_on_close: true, reuse_address: None, queue_size: 5 }
    }
}

pub struct Class {
    pub name: String,
    /// The class of `threading` or `socketserver` this is based on: `thread`,
    /// `handler` or `stream`
    pub library: Option<&'static str>,
    pub base: Option<usize>,
    /// The built-in exception this is based on
    pub exc_base: Option<String>,
    /// The built-in type this is based on (`str`, `dict`, `list`, `int`)
    pub builtin_base: Option<String>,
    pub is_enum: bool,
    pub int_enum: bool,
    pub is_namedtuple: bool,
    pub is_testcase: bool,
    pub data: Option<DataOpts>,
    pub fields: Vec<FieldDef>,
    pub attrs: Vec<(String, X, Option<X>)>,
    pub methods: Vec<(String, usize)>,
}

#[derive(Default)]
pub struct Model {
    /// Subclasses of `TCPServer`, which only hold settings
    pub server_classes: HashMap<String, ServerClass>,
    pub funcs: Vec<Func>,
    pub classes: Vec<Class>,
    pub class_ids: HashMap<String, usize>,
    pub top_funcs: HashMap<String, usize>,
    pub by_node: HashMap<usize, usize>,
    pub imports: HashMap<String, String>,
    pub aliases: HashMap<String, X>,
    /// Module-level names that functions use
    pub shared_globals: HashSet<String>,
    /// Module-level names that a function changes with `global`
    pub written_globals: HashSet<String>,
}

pub fn text(e: &Expr) -> Option<&str> {
    match e {
        Expr::Constant(c) => match &c.value {
            Constant::Str(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
}
pub fn name_of(e: &Expr) -> Option<&str> {
    match e {
        Expr::Name(n) => Some(n.id.as_str()),
        _ => None,
    }
}
/// `a.b.c` as written
pub fn dotted(e: &Expr) -> Option<String> {
    match e {
        Expr::Name(n) => Some(n.id.to_string()),
        Expr::Attribute(a) => Some(format!("{}.{}", dotted(&a.value)?, a.attr)),
        _ => None,
    }
}
pub fn is_none(e: &Expr) -> bool {
    matches!(e, Expr::Constant(c) if c.value == Constant::None)
}

/// The direct parts of an expression, except those of lambdas and comprehensions
pub fn parts(e: X) -> Vec<X> {
    let some = |o: &'static Option<Box<Expr>>| o.as_deref().into_iter().collect::<Vec<X>>();
    match e {
        Expr::BoolOp(x) => x.values.iter().collect(),
        Expr::NamedExpr(x) => vec![&x.value, &x.target],
        Expr::BinOp(x) => vec![&x.left, &x.right],
        Expr::UnaryOp(x) => vec![&x.operand],
        Expr::IfExp(x) => vec![&x.test, &x.body, &x.orelse],
        Expr::Dict(x) => x.keys.iter().flatten().chain(&x.values).collect(),
        Expr::Set(x) => x.elts.iter().collect(),
        Expr::Await(x) => vec![&x.value],
        Expr::Yield(x) => some(&x.value),
        Expr::YieldFrom(x) => vec![&x.value],
        Expr::Compare(x) => std::iter::once(&*x.left).chain(&x.comparators).collect(),
        Expr::Call(x) => std::iter::once(&*x.func).chain(&x.args).chain(x.keywords.iter().map(|k| &k.value)).collect(),
        Expr::FormattedValue(x) => std::iter::once(&*x.value).chain(some(&x.format_spec)).collect(),
        Expr::JoinedStr(x) => x.values.iter().collect(),
        Expr::Attribute(x) => vec![&x.value],
        Expr::Subscript(x) => vec![&x.value, &x.slice],
        Expr::Starred(x) => vec![&x.value],
        Expr::List(x) => x.elts.iter().collect(),
        Expr::Tuple(x) => x.elts.iter().collect(),
        Expr::Slice(x) => some(&x.lower).into_iter().chain(some(&x.upper)).chain(some(&x.step)).collect(),
        _ => Vec::new(),
    }
}

pub fn comprehension(e: X) -> Option<(Vec<X>, &'static [ast::Comprehension])> {
    match e {
        Expr::ListComp(x) => Some((vec![&*x.elt], &x.generators)),
        Expr::SetComp(x) => Some((vec![&*x.elt], &x.generators)),
        Expr::GeneratorExp(x) => Some((vec![&*x.elt], &x.generators)),
        Expr::DictComp(x) => Some((vec![&*x.key, &*x.value], &x.generators)),
        _ => None,
    }
}

/// Every name a pattern such as `a, (b, c)` gives a value to
pub fn targets(e: X, out: &mut Vec<String>) {
    match e {
        Expr::Name(n) => out.push(n.id.to_string()),
        Expr::Tuple(t) => t.elts.iter().for_each(|x| targets(x, out)),
        Expr::List(t) => t.elts.iter().for_each(|x| targets(x, out)),
        Expr::Starred(s) => targets(&s.value, out),
        _ => {}
    }
}

/// The key function of `sorted` and friends runs at once, so it can borrow
pub fn runs_at_once(call: &ast::ExprCall) -> bool {
    let name = match &*call.func {
        Expr::Name(n) => n.id.as_str(),
        Expr::Attribute(a) => a.attr.as_str(),
        _ => "",
    };
    matches!(name, "sorted" | "min" | "max" | "sort" | "map" | "filter" | "sub")
}

struct Use {
    name: String,
    at: u32,
    set: bool,
    looped: bool,
    captured: bool,
}

/// Collects how a function's body uses names
#[derive(Default)]
struct Walker {
    uses: Vec<Use>,
    hidden: Vec<String>,
    globals: HashSet<String>,
    nonlocals: HashSet<String>,
    defs: Vec<&'static Stmt>,
    loops: usize,
    captured: bool,
    yields: bool,
}

impl Walker {
    fn note(&mut self, name: &str, at: u32, set: bool) {
        if !self.hidden.iter().any(|h| h == name) {
            self.uses.push(Use { name: name.to_string(), at, set, looped: self.loops > 0, captured: self.captured });
        }
    }
    fn expr(&mut self, e: X) {
        if let Some((elts, gens)) = comprehension(e) {
            let mark = self.hidden.len();
            for g in gens {
                self.expr(&g.iter);
                targets(&g.target, &mut self.hidden);
                g.ifs.iter().for_each(|x| self.expr(x));
            }
            elts.into_iter().for_each(|x| self.expr(x));
            self.hidden.truncate(mark);
            return;
        }
        match e {
            Expr::Name(n) => self.note(n.id.as_str(), at(e), !matches!(n.ctx, ast::ExprContext::Load)),
            Expr::Lambda(l) => self.lambda(l, true),
            Expr::Call(c) if runs_at_once(c) => {
                for part in parts(e) {
                    match part {
                        Expr::Lambda(l) => self.lambda(l, false),
                        _ => self.expr(part),
                    }
                }
            }
            _ => {
                self.yields |= matches!(e, Expr::Yield(_) | Expr::YieldFrom(_));
                parts(e).into_iter().for_each(|x| self.expr(x));
            }
        }
    }
    fn lambda(&mut self, l: &'static ast::ExprLambda, kept: bool) {
        let (mark, was) = (self.hidden.len(), self.captured);
        self.hidden.extend(params(&l.args).into_iter().map(|p| p.name));
        self.captured |= kept;
        self.expr(&l.body);
        self.captured = was;
        self.hidden.truncate(mark);
    }
    fn looped(&mut self, body: Body) {
        self.loops += 1;
        self.body(body);
        self.loops -= 1;
    }
    fn body(&mut self, body: Body) {
        body.iter().for_each(|s| self.stmt(s));
    }
    fn stmt(&mut self, s: &'static Stmt) {
        let offset: u32 = s.range().start().into();
        match s {
            Stmt::FunctionDef(f) => {
                self.note(f.name.as_str(), offset, true);
                self.defs.push(s);
            }
            Stmt::ClassDef(_) => self.defs.push(s),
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
                x.value.iter().for_each(|e| self.expr(e));
                self.expr(&x.target);
            }
            Stmt::For(x) => {
                self.expr(&x.iter);
                self.loops += 1;
                self.expr(&x.target);
                self.loops -= 1;
                self.looped(&x.body);
                self.body(&x.orelse);
            }
            Stmt::While(x) => {
                self.loops += 1;
                self.expr(&x.test);
                self.loops -= 1;
                self.looped(&x.body);
                self.body(&x.orelse);
            }
            Stmt::If(x) => {
                self.expr(&x.test);
                self.body(&x.body);
                self.body(&x.orelse);
            }
            Stmt::With(x) => {
                for item in &x.items {
                    self.expr(&item.context_expr);
                    item.optional_vars.iter().for_each(|e| self.expr(e));
                }
                self.body(&x.body);
            }
            Stmt::Raise(x) => x.exc.iter().chain(&x.cause).for_each(|e| self.expr(e)),
            Stmt::Try(x) => {
                self.body(&x.body);
                for ast::ExceptHandler::ExceptHandler(h) in &x.handlers {
                    h.type_.iter().for_each(|e| self.expr(e));
                    if let Some(name) = &h.name {
                        self.note(name.as_str(), h.range.start().into(), true);
                    }
                    self.body(&h.body);
                }
                self.body(&x.orelse);
                self.body(&x.finalbody);
            }
            Stmt::Assert(x) => {
                self.expr(&x.test);
                x.msg.iter().for_each(|e| self.expr(e));
            }
            Stmt::Global(x) => self.globals.extend(x.names.iter().map(|n| n.to_string())),
            Stmt::Nonlocal(x) => self.nonlocals.extend(x.names.iter().map(|n| n.to_string())),
            Stmt::Expr(x) => self.expr(&x.value),
            Stmt::Match(x) => self.expr(&x.subject),
            _ => {}
        }
    }
}

pub fn params(args: &'static ast::Arguments) -> Vec<Param> {
    let one = |a: &'static ast::Arg, default: Option<X>, kind| Param {
        name: a.arg.to_string(),
        ann: a.annotation.as_deref(),
        default,
        kind,
    };
    let many = |list: &'static [ast::ArgWithDefault], kind| {
        list.iter().map(move |a| one(&a.def, a.default.as_deref(), kind)).collect::<Vec<Param>>()
    };
    let mut out = many(&args.posonlyargs, ParamKind::Normal);
    out.extend(many(&args.args, ParamKind::Normal));
    out.extend(args.vararg.iter().map(|a| one(a, None, ParamKind::Rest)));
    out.extend(many(&args.kwonlyargs, ParamKind::KeywordOnly));
    out.extend(args.kwarg.iter().map(|a| one(a, None, ParamKind::Keywords)));
    out
}

impl Model {
    pub fn read(body: Body) -> R<Model> {
        let mut m = Model::default();
        m.collect_imports(body);
        m.collect_namedtuples(body);
        m.func(FnKind::Module, "program", None, None, None, body, None, 0)?;
        for id in 1..m.funcs.len() {
            let own: HashSet<String> = m.funcs[id].globals.clone();
            m.shared_globals.extend(own);
        }
        m.aliases = body.iter().filter_map(|s| m.alias(s)).collect();
        Ok(m)
    }

    fn collect_imports(&mut self, body: Body) {
        for s in body {
            match s {
                Stmt::Import(x) => {
                    for a in &x.names {
                        let full = a.name.to_string();
                        let first = full.split('.').next().unwrap_or("").to_string();
                        match &a.asname {
                            Some(name) => self.imports.insert(name.to_string(), full),
                            None => self.imports.insert(first.clone(), first),
                        };
                    }
                }
                Stmt::ImportFrom(x) => {
                    let module = x.module.as_ref().map_or(String::new(), |m| m.to_string());
                    for a in &x.names {
                        let name = a.asname.as_ref().unwrap_or(&a.name).to_string();
                        self.imports.insert(name, format!("{module}.{}", a.name));
                    }
                }
                Stmt::Try(x) => self.collect_imports(&x.body),
                Stmt::If(x) => self.collect_imports(&x.body),
                Stmt::FunctionDef(x) => self.collect_imports(&x.body),
                _ => {}
            }
        }
    }

    fn namedtuple_fields(&self, expr: &'static Expr) -> Option<Vec<FieldDef>> {
        let Expr::Call(call) = expr else { return None };
        let name = dotted(&call.func)?;
        let full = self.imports.get(&name).cloned().unwrap_or(name);
        if full != "collections.namedtuple" && full != "namedtuple" {
            return None;
        }
        let field_arg = call.args.get(1)?;
        let mut names: Vec<String> = Vec::new();
        match field_arg {
            Expr::Constant(c) => {
                if let Constant::Str(s) = &c.value {
                    names.extend(s.replace(',', " ").split_whitespace().map(str::to_string));
                }
            }
            Expr::List(l) => {
                for e in &l.elts {
                    names.push(text(e)?.to_string());
                }
            }
            Expr::Tuple(t) => {
                for e in &t.elts {
                    names.push(text(e)?.to_string());
                }
            }
            _ => return None,
        }
        let mut defaults: Vec<Option<X>> = vec![None; names.len()];
        if let Some(kw) = call.keywords.iter().find(|k| k.arg.as_deref() == Some("defaults")) {
            let elts: Option<&'static [Expr]> = match &kw.value {
                Expr::Tuple(t) => Some(&t.elts),
                Expr::List(l) => Some(&l.elts),
                _ => None,
            };
            if let Some(elts) = elts {
                let start = names.len().saturating_sub(elts.len());
                for (i, d) in elts.iter().enumerate() {
                    if start + i < defaults.len() {
                        defaults[start + i] = Some(d);
                    }
                }
            }
        }
        Some(names.into_iter().zip(defaults).map(|(name, default)| FieldDef { name, ann: None, default }).collect())
    }

    fn collect_namedtuples(&mut self, body: Body) {
        for s in body {
            let Stmt::Assign(a) = s else { continue };
            let Some(target) = a.targets.first().and_then(name_of) else { continue };
            let Some(fields) = self.namedtuple_fields(&a.value) else { continue };
            let id = self.classes.len();
            self.class_ids.insert(target.to_string(), id);
            self.by_node.insert(s as *const Stmt as usize, id);
            self.classes.push(Class {
                name: target.to_string(),
                library: None,
                base: None,
                exc_base: None,
                builtin_base: None,
                is_enum: false,
                int_enum: false,
                is_namedtuple: true,
                is_testcase: false,
                data: Some(DataOpts { frozen: true, order: true, no_eq: false }),
                fields,
                attrs: Vec::new(),
                methods: Vec::new(),
            });
        }
    }

    /// `Name = int | str` and the like
    fn alias(&self, s: &'static Stmt) -> Option<(String, X)> {
        let Stmt::Assign(a) = s else { return None };
        let name = name_of(a.targets.first()?)?.to_string();
        let is_type = |n: &str| {
            matches!(n, "int" | "float" | "str" | "bytes" | "bool" | "list" | "dict" | "tuple" | "set" | "object")
                || self.class_ids.contains_key(n)
                || self.imports.get(n).is_some_and(|p| p.starts_with("typing."))
        };
        fn holds(e: &Expr, is_type: &dyn Fn(&str) -> bool) -> bool {
            match e {
                Expr::Name(n) => is_type(n.id.as_str()),
                Expr::BinOp(b) => b.op == ast::Operator::BitOr && holds(&b.left, is_type) && holds(&b.right, is_type),
                Expr::Subscript(x) => holds(&x.value, is_type),
                Expr::Constant(c) => c.value == Constant::None,
                _ => false,
            }
        }
        let fits = matches!(&*a.value, Expr::BinOp(_) | Expr::Subscript(_)) && holds(&a.value, &is_type);
        fits.then(|| (name, &*a.value))
    }

    #[allow(clippy::too_many_arguments)]
    fn func(
        &mut self,
        kind: FnKind,
        name: &str,
        class: Option<usize>,
        parent: Option<usize>,
        args: Option<&'static ast::Arguments>,
        body: Body,
        returns: Option<X>,
        offset: u32,
    ) -> R<usize> {
        let mut params = args.map(params).unwrap_or_default();
        let takes_self = matches!(kind, FnKind::Method | FnKind::Property | FnKind::Setter | FnKind::ClassMethod);
        if takes_self && params.is_empty() {
            return no(offset, format!("method {name} has no self parameter"));
        }
        let self_name = takes_self.then(|| params.remove(0).name);
        let mut w = Walker::default();
        w.body(body);
        let id = self.funcs.len();
        let mut names: HashMap<String, Local> = HashMap::new();
        for p in &params {
            names.insert(p.name.clone(), Local { first: offset, last: offset, sets: 1, captured: false });
        }
        for u in w.uses.iter().filter(|u| u.set) {
            if !w.globals.contains(&u.name) && !w.nonlocals.contains(&u.name) {
                names.entry(u.name.clone()).or_insert(Local { first: u.at, last: u.at, sets: 0, captured: false });
            }
        }
        self.funcs.push(Func {
            name: name.to_string(),
            class,
            parent,
            kind,
            self_name,
            params,
            body,
            returns,
            offset,
            generator: w.yields,
            stub: false,
            names,
            globals: HashSet::new(),
            nested: HashMap::new(),
        });
        for u in w.uses {
            if u.set && w.globals.contains(&u.name) {
                self.written_globals.insert(u.name.clone());
            }
            self.use_name(id, &u, false);
        }
        for def in w.defs {
            self.define(id, def)?;
        }
        Ok(id)
    }

    /// Record a use in the function that owns the name
    fn use_name(&mut self, func: usize, u: &Use, from_inner: bool) {
        let captured = u.captured || from_inner;
        if let Some(l) = self.funcs[func].names.get_mut(&u.name) {
            l.first = l.first.min(u.at);
            l.last = l.last.max(u.at);
            l.sets += if u.set { 1 + usize::from(u.looped) } else { 0 };
            l.captured |= captured;
        } else if let Some(parent) = self.funcs[func].parent.filter(|p| *p != 0) {
            self.use_name(parent, u, true);
        } else if func != 0 {
            self.funcs[func].globals.insert(u.name.clone());
        }
    }

    fn define(&mut self, owner: usize, def: &'static Stmt) -> R<()> {
        match def {
            Stmt::FunctionDef(f) => {
                let returns = f.returns.as_deref();
                let start = f.range.start().into();
                let id = self.func(FnKind::Plain, f.name.as_str(), None, Some(owner), Some(&f.args), &f.body, returns, start)?;
                self.by_node.insert(def as *const Stmt as usize, id);
                if owner == 0 {
                    self.top_funcs.insert(f.name.to_string(), id);
                } else {
                    self.funcs[owner].nested.insert(f.name.to_string(), id);
                }
                Ok(())
            }
            Stmt::ClassDef(c) if owner == 0 => self.class(c, def),
            Stmt::ClassDef(c) => no(c.range.start().into(), "a class defined inside a function"),
            _ => Ok(()),
        }
    }

    fn class(&mut self, c: &'static ast::StmtClassDef, def: &'static Stmt) -> R<()> {
        let offset: u32 = c.range.start().into();
        let id = self.classes.len();
        let mut class = Class {
            name: c.name.to_string(),
            library: None,
            base: None,
            exc_base: None,
            builtin_base: None,
            is_enum: false,
            int_enum: false,
            is_namedtuple: false,
            is_testcase: false,
            data: None,
            fields: Vec::new(),
            attrs: Vec::new(),
            methods: Vec::new(),
        };
        if self.server_class(c)? {
            return Ok(());
        }
        for base in &c.bases {
            if let Some(nt_fields) = self.namedtuple_fields(base) {
                class.is_namedtuple = true;
                class.data = Some(DataOpts { frozen: true, order: true, no_eq: false });
                class.fields.extend(nt_fields);
                continue;
            }
            let name = dotted(base).unwrap_or_default();
            let full = self.imports.get(&name).cloned().unwrap_or(name.clone());
            match full.as_str() {
                "object" | "abc.ABC" | "ABC" => {}
                "enum.Enum" => class.is_enum = true,
                "enum.IntEnum" => (class.is_enum, class.int_enum) = (true, true),
                "unittest.TestCase" | "TestCase" => class.is_testcase = true,
                "argparse.ArgumentParser" => {}
                "threading.Thread" => class.library = Some("thread"),
                "socketserver.BaseRequestHandler" => class.library = Some("handler"),
                "socketserver.StreamRequestHandler" => class.library = Some("stream"),
                "str" | "dict" | "list" | "int" => class.builtin_base = Some(full),
                _ if self.class_ids.contains_key(&name) && class.base.is_none() => class.base = self.class_ids.get(&name).copied(),
                _ if crate::runtime::is_exception(&name) => class.exc_base = Some(name),
                _ => return no(offset, format!("class {} based on {name}", c.name)),
            }
        }
        if let Some(base) = class.base {
            class.exc_base = self.classes[base].exc_base.clone();
            class.builtin_base = self.classes[base].builtin_base.clone();
            class.library = self.classes[base].library;
        }
        let mut total_order = false;
        for d in &c.decorator_list {
            let name = dotted(d).unwrap_or_default();
            if self.imports.get(&name).unwrap_or(&name) == "functools.total_ordering" {
                total_order = true;
                continue;
            }
            class.data = Some(self.dataclass(d)?);
        }
        self.class_ids.insert(class.name.clone(), id);
        self.by_node.insert(def as *const Stmt as usize, id);
        self.classes.push(class);
        for s in &c.body {
            match method_alias(s, &c.body) {
                Some((alias, f)) => self.alias_method(id, alias, f, s.range().start().into())?,
                None => self.member(id, s)?,
            }
        }
        self.library_rules(id, c)?;
        if total_order {
            self.total_ordering(id, offset)?;
        }
        Ok(())
    }

    fn full_name(&self, base: &Expr) -> String {
        let name = dotted(base).unwrap_or_default();
        match name.split_once('.') {
            Some((first, rest)) => format!("{}.{rest}", self.imports.get(first).map_or(first, String::as_str)),
            None => self.imports.get(&name).cloned().unwrap_or(name),
        }
    }

    /// A subclass of a `socketserver` server is kept as its settings. One that
    /// has methods or attributes of its own is refused
    fn server_class(&mut self, c: &'static ast::StmtClassDef) -> R<bool> {
        let offset: u32 = c.range.start().into();
        let mut settings = ServerClass::default();
        let (mut server, mut mixin, mut other) = (false, false, false);
        for base in &c.bases {
            let full = self.full_name(base);
            match full.as_str() {
                "socketserver.TCPServer" => server = true,
                "socketserver.ThreadingTCPServer" => (server, settings.threading) = (true, true),
                "socketserver.ThreadingMixIn" => mixin = true,
                _ => match self.server_classes.get(&full) {
                    Some(found) => (server, settings) = (true, *found),
                    None => other = true,
                },
            }
        }
        if !server && !mixin {
            return Ok(false);
        }
        if !server || other || !c.decorator_list.is_empty() {
            return no(offset, format!("class {} mixing ThreadingMixIn or a server with other classes", c.name));
        }
        settings.threading |= mixin;
        for s in &c.body {
            let set = match s {
                Stmt::Pass(_) => continue,
                Stmt::Expr(e) if text(&e.value).is_some() => continue,
                Stmt::Assign(a) if a.targets.len() == 1 => name_of(&a.targets[0]).zip(match &*a.value {
                    Expr::Constant(v) => Some(&v.value),
                    _ => None,
                }),
                _ => None,
            };
            match set {
                Some(("daemon_threads", Constant::Bool(v))) => settings.daemon_threads = *v,
                Some(("block_on_close", Constant::Bool(v))) => settings.block_on_close = *v,
                Some(("allow_reuse_address", Constant::Bool(v))) => settings.reuse_address = Some(*v),
                Some(("request_queue_size", Constant::Int(v))) if i64::try_from(v.clone()).is_ok() => {
                    settings.queue_size = i64::try_from(v.clone()).unwrap_or(5);
                }
                _ => return no(s.range().start().into(), "a server subclass with more than class settings of its own"),
            }
        }
        self.server_classes.insert(c.name.to_string(), settings);
        Ok(true)
    }

    /// What a subclass of a library class must and must not define
    fn library_rules(&self, id: usize, c: &'static ast::StmtClassDef) -> R<()> {
        let class = &self.classes[id];
        let Some(library) = class.library else { return Ok(()) };
        let offset: u32 = c.range.start().into();
        if class.data.is_some() || class.exc_base.is_some() || class.builtin_base.is_some() {
            return no(offset, format!("class {} mixing a thread or handler with other kinds of class", class.name));
        }
        let Some((_, init)) = class.methods.iter().find(|(n, _)| n == "__init__") else { return Ok(()) };
        if library != "thread" {
            return no(offset, "a request handler with its own __init__; use setup()");
        }
        let calls = self.funcs[*init].body.iter().any(|s| {
            let Stmt::Expr(e) = s else { return false };
            let Expr::Call(call) = &*e.value else { return false };
            let Expr::Attribute(a) = &*call.func else { return false };
            let base = matches!(&*a.value, Expr::Call(c) if name_of(&c.func) == Some("super"))
                || self.full_name(&a.value) == "threading.Thread";
            a.attr.as_str() == "__init__" && base
        });
        if !calls {
            return no(offset, "a Thread subclass whose __init__ does not call Thread.__init__");
        }
        Ok(())
    }

    /// `functools.total_ordering`: write the comparisons the class does not
    /// have, each from the one it does, as Python defines them
    fn total_ordering(&mut self, class: usize, offset: u32) -> R<()> {
        let mut has = HashSet::new();
        let mut next = Some(class);
        while let Some(c) = next {
            has.extend(self.classes[c].methods.iter().map(|(n, _)| n.clone()));
            next = self.classes[c].base;
        }
        let ordered = self.classes[class].data.as_ref().is_some_and(|d| d.order);
        if ordered {
            return Ok(());
        }
        let derived: [(&str, [(&str, &str); 3]); 4] = [
            ("__lt__", [("__gt__", "not self < other and self != other"), ("__le__", "self < other or self == other"), ("__ge__", "not self < other")]),
            ("__le__", [("__ge__", "not self <= other or self == other"), ("__lt__", "self <= other and self != other"), ("__gt__", "not self <= other")]),
            ("__gt__", [("__lt__", "not self > other and self != other"), ("__ge__", "self > other or self == other"), ("__le__", "not self > other")]),
            ("__ge__", [("__le__", "not self >= other or self == other"), ("__gt__", "self >= other and self != other"), ("__lt__", "not self >= other")]),
        ];
        let Some((_, rest)) = derived.iter().find(|(root, _)| has.contains(*root)) else {
            return no(offset, "total_ordering on a class with none of <, <=, > and >=");
        };
        let source: String = rest
            .iter()
            .filter(|(name, _)| !has.contains(*name))
            .map(|(name, body)| format!("def {name}(self, other):\n    return {body}\n"))
            .collect();
        let Ok(tree) = ast::Suite::parse(&source, "<total_ordering>") else { return no(offset, "total_ordering here") };
        let body: Body = Box::leak(tree.into_boxed_slice());
        for s in body {
            self.member(class, s)?;
        }
        Ok(())
    }

    fn dataclass(&self, d: X) -> R<DataOpts> {
        let (func, keywords): (X, &[ast::Keyword]) = match d {
            Expr::Call(c) => (&c.func, &c.keywords),
            other => (other, &[]),
        };
        let name = dotted(func).unwrap_or_default();
        let full = self.imports.get(&name).cloned().unwrap_or(name);
        if !full.ends_with("dataclass") {
            return no(at(d), format!("class decorator {full}"));
        }
        let on = |want: &str, value: bool| {
            keywords.iter().any(|k| {
                k.arg.as_ref().is_some_and(|a| a.as_str() == want)
                    && matches!(&k.value, Expr::Constant(c) if c.value == Constant::Bool(value))
            })
        };
        Ok(DataOpts { frozen: on("frozen", true), order: on("order", true), no_eq: on("eq", false) })
    }

    fn method_def(&mut self, class: usize, name: &str, f: &'static ast::StmtFunctionDef) -> R<()> {
        let mut kind = FnKind::Method;
        for d in &f.decorator_list {
            kind = match dotted(d).unwrap_or_default().rsplit('.').next().unwrap_or("") {
                "staticmethod" => FnKind::Static,
                "classmethod" => FnKind::ClassMethod,
                "property" | "cached_property" => FnKind::Property,
                "setter" => FnKind::Setter,
                "abstractmethod" | "override" => kind,
                _ => kind,
            };
        }
        let start = f.range.start().into();
        let id = self.func(kind, name, Some(class), None, Some(&f.args), &f.body, f.returns.as_deref(), start)?;
        let key = if kind == FnKind::Setter { format!("{name}=") } else { name.to_string() };
        self.classes[class].methods.push((key, id));
        Ok(())
    }

    /// `other = method` in a class body. It is written again under its new
    /// name, so that overriding either name leaves the other as it was
    fn alias_method(&mut self, class: usize, alias: &str, f: &'static ast::StmtFunctionDef, offset: u32) -> R<()> {
        let args = params(&f.args);
        let kept = args.iter().filter_map(|p| p.default).any(|d| !matches!(d, Expr::Constant(_)));
        let nested = f.body.iter().any(|s| matches!(s, Stmt::FunctionDef(_) | Stmt::ClassDef(_)));
        if kept || nested || f.decorator_list.iter().any(|d| dotted(d).is_none_or(|n| n.ends_with(".setter"))) {
            return no(offset, format!("another name for the method {}", f.name));
        }
        self.method_def(class, alias, f)
    }

    fn member(&mut self, class: usize, s: &'static Stmt) -> R<()> {
        match s {
            Stmt::FunctionDef(f) => {
                self.method_def(class, f.name.as_str(), f)?;
            }
            Stmt::AnnAssign(a) => {
                let Some(name) = name_of(&a.target) else { return no(at(&a.target), "this class-level statement") };
                let shared = dotted(&a.annotation).or_else(|| match &*a.annotation {
                    Expr::Subscript(x) => dotted(&x.value),
                    _ => None,
                });
                let shared = shared.is_some_and(|n| n.ends_with("ClassVar"));
                match (&a.value, self.classes[class].data.is_some() && !shared) {
                    (value, true) => {
                        let field = FieldDef { name: name.to_string(), ann: Some(&a.annotation), default: value.as_deref() };
                        self.classes[class].fields.push(field);
                    }
                    (Some(value), false) => self.classes[class].attrs.push((name.to_string(), value, Some(&a.annotation))),
                    (None, false) => {
                        let field = FieldDef { name: name.to_string(), ann: Some(&a.annotation), default: None };
                        self.classes[class].fields.push(field);
                    }
                }
            }
            Stmt::Assign(a) => {
                let Some(name) = a.targets.first().and_then(name_of) else { return no(at(&a.value), "this class-level statement") };
                if name != "__slots__" {
                    self.classes[class].attrs.push((name.to_string(), &a.value, None));
                }
            }
            Stmt::Expr(e) if matches!(&*e.value, Expr::Constant(_)) => {}
            Stmt::Pass(_) => {}
            other => return no(other.range().start().into(), "this statement inside a class"),
        }
        Ok(())
    }
}

/// `alias = name` where `name` is a method the class body defined above
fn method_alias(s: &'static Stmt, body: Body) -> Option<(&'static str, &'static ast::StmtFunctionDef)> {
    let Stmt::Assign(a) = s else { return None };
    let [Expr::Name(alias)] = a.targets.as_slice() else { return None };
    let name = name_of(&a.value)?;
    let above = body.iter().take_while(|other| !std::ptr::eq(*other, s));
    let found = above.filter_map(|other| match other {
        Stmt::FunctionDef(f) if f.name.as_str() == name => Some(f),
        _ => None,
    });
    found.last().map(|f| (alias.id.as_str(), f))
}

/// `with suppress(...)` and `with self.assertRaises(...)` carry on after an
/// exception
fn swallows(context: &Expr) -> bool {
    let Expr::Call(c) = context else { return false };
    let name = dotted(&c.func).unwrap_or_default();
    matches!(name.rsplit('.').next(), Some("suppress" | "assertRaises"))
}

/// Whether running these statements can never reach what follows them
pub fn diverges(body: Body) -> bool {
    stops(body, true)
}
/// Whether only a caught or suppressed exception lets these statements reach
/// what follows them
pub fn ends_only_when_caught(body: Body) -> bool {
    !stops(body, true) && stops(body, false)
}
fn stops(body: Body, catching: bool) -> bool {
    body.iter().any(|s| match s {
        Stmt::Return(_) | Stmt::Raise(_) | Stmt::Break(_) | Stmt::Continue(_) => true,
        Stmt::If(x) => stops(&x.body, catching) && stops(&x.orelse, catching),
        Stmt::While(x) => is_true(&x.test) && !has_break(&x.body),
        Stmt::With(x) => stops(&x.body, catching) && !(catching && x.items.iter().any(|i| swallows(&i.context_expr))),
        Stmt::Try(x) => {
            let handled = !catching || x.handlers.iter().all(|ast::ExceptHandler::ExceptHandler(h)| stops(&h.body, catching));
            stops(&x.finalbody, catching) || (handled && (stops(&x.body, catching) || stops(&x.orelse, catching)))
        }
        Stmt::Expr(x) => matches!(&*x.value, Expr::Call(c) if matches!(dotted(&c.func).as_deref(), Some("sys.exit" | "exit" | "quit"))),
        _ => false,
    })
}
pub fn is_true(e: &Expr) -> bool {
    matches!(e, Expr::Constant(c) if matches!(&c.value, Constant::Bool(true)) || c.value == Constant::Int(1.into()))
}
/// Whether a `break` in these statements leaves the loop around them
pub fn has_break(body: Body) -> bool {
    body.iter().any(|s| match s {
        Stmt::Break(_) => true,
        Stmt::If(x) => has_break(&x.body) || has_break(&x.orelse),
        Stmt::With(x) => has_break(&x.body),
        Stmt::For(x) => has_break(&x.orelse),
        Stmt::While(x) => has_break(&x.orelse),
        Stmt::Try(x) => {
            let handlers = x.handlers.iter().any(|ast::ExceptHandler::ExceptHandler(h)| has_break(&h.body));
            handlers || has_break(&x.body) || has_break(&x.orelse) || has_break(&x.finalbody)
        }
        _ => false,
    })
}

/// Every outside name an expression uses, in order
pub fn names_in(e: X) -> Vec<String> {
    let mut w = Walker::default();
    w.expr(e);
    unique(w.uses.into_iter().map(|u| u.name))
}
/// Every outside name a function uses, functions inside it included
pub fn names_used(args: &'static ast::Arguments, body: Body) -> Vec<String> {
    let mut w = Walker::default();
    w.body(body);
    let mut own: HashSet<String> = params(args).into_iter().map(|p| p.name).collect();
    let outer: HashSet<String> = w.globals.iter().chain(&w.nonlocals).cloned().collect();
    own.extend(w.uses.iter().filter(|u| u.set && !outer.contains(&u.name)).map(|u| u.name.clone()));
    let mut all: Vec<String> = w.uses.into_iter().map(|u| u.name).collect();
    for def in w.defs {
        if let Stmt::FunctionDef(f) = def {
            all.extend(names_used(&f.args, &f.body));
        }
    }
    unique(all.into_iter().filter(|n| !own.contains(n)))
}
fn unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    names.filter(|n| seen.insert(n.clone())).collect()
}

/// Whether evaluating this can run other code
pub fn has_call(e: X) -> bool {
    matches!(e, Expr::Call(_) | Expr::Await(_)) || comprehension(e).is_some() || parts(e).into_iter().any(has_call)
}
