//! Names, and turning annotations into types
use super::*;
use rustpython_parser::ast::{self, Constant};
use rustpython_parser::Parse;

const TAKEN: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let",
    "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
    "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final",
    "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen", "union", "main", "program", "py",
    "clone", "class_id", "exc_args", "blank", "less_than", "Some", "None", "Ok", "Err", "Option", "Vec", "String", "Result", "Box", "Default", "Clone", "Copy", "Drop",
    "Fn", "FnMut", "FnOnce", "Iterator", "IntoIterator", "ToString", "From", "Into", "PartialEq", "Eq", "Ord", "PartialOrd",
];

/// A Python name as a Rust name
pub fn ident(name: &str) -> String {
    if TAKEN.contains(&name) || name == "_" { format!("{name}_") } else { name.to_string() }
}

pub fn const_name(name: &str) -> String {
    if name.chars().any(|c| c.is_ascii_lowercase()) { format!("C_{name}") } else { ident(name) }
}

impl Gen {
    pub fn local_name(&self, name: &str) -> String {
        if self.consts.iter().any(|c| const_name(c) == name) { format!("{name}_") } else { ident(name) }
    }

    /// The function whose variable this name is, looking outwards; 0 is the module
    pub fn owner(&self, name: &str) -> Option<usize> {
        let mut func = Some(self.cx.func);
        while let Some(f) = func.filter(|f| *f != 0) {
            if self.m.funcs[f].names.contains_key(name) {
                return Some(f);
            }
            func = self.m.funcs[f].parent;
        }
        self.m.funcs[0].names.contains_key(name).then_some(0)
    }

    /// Whether the name is a variable here, not a function, class or module
    pub fn is_variable(&self, name: &str) -> bool {
        if self.cx.layers.iter().any(|l| l.contains_key(name)) || self.m.funcs[self.cx.func].self_name.as_deref() == Some(name) {
            return true;
        }
        if self.is_outer_self(name) {
            return true;
        }
        match self.owner(name) {
            Some(0) => !self.m.top_funcs.contains_key(name) && !self.m.aliases.contains_key(name) && !self.m.class_ids.contains_key(name),
            other => other.is_some(),
        }
    }

    /// The `self` of the method this function is written inside
    fn is_outer_self(&self, name: &str) -> bool {
        if self.cx.me.is_empty() || self.owner(name).is_some() {
            return false;
        }
        let mut func = self.m.funcs[self.cx.func].parent;
        while let Some(f) = func.filter(|f| *f != 0) {
            if self.m.funcs[f].class.is_some() {
                return self.m.funcs[f].self_name.as_deref() == Some(name);
            }
            func = self.m.funcs[f].parent;
        }
        false
    }

    /// The full dotted name of something imported or built in
    pub fn path(&self, e: &Expr) -> Option<String> {
        let written = dotted(e)?;
        let (first, rest) = written.split_once('.').map_or((written.as_str(), None), |(a, b)| (a, Some(b)));
        if self.is_variable(first) || self.m.class_ids.contains_key(first) || self.m.top_funcs.contains_key(first) {
            return None;
        }
        let base = match self.m.imports.get(first) {
            Some(full) => full.clone(),
            None if rest.is_none() || matches!(first, "str" | "int" | "float" | "bytes" | "dict") => first.to_string(),
            None => return None,
        };
        if matches!(base.as_str(), "IOError" | "EnvironmentError") {
            return Some("OSError".to_string());
        }
        Some(rest.map_or(base.clone(), |r| format!("{base}.{r}")))
    }

    pub fn global_key(name: &str) -> Key {
        (Slot::Global, 0, name.to_string())
    }

    /// Read a variable
    pub fn read(&mut self, name: &str, offset: u32) -> R<E> {
        for layer in self.cx.layers.iter().rev() {
            if let Some((code, ty)) = layer.get(name) {
                let base = E::place(code.clone(), ty.clone());
                return self.narrowed(name, base);
            }
        }
        if self.m.funcs[self.cx.func].self_name.as_deref() == Some(name) || self.is_outer_self(name) {
            return self.read_self();
        }
        let Some(func) = self.owner(name) else { return self.no(offset, format!("the name '{name}'")) };
        if func == 0 && (self.cx.func != 0 || self.m.shared_globals.contains(name)) {
            return self.read_global(name);
        }
        let key = local(func, name);
        let (code, ty) = (self.local_name(name), self.fact(&key));
        let id = (func, name.to_string());
        if self.shared.contains(&id) {
            let read = if func == 0 { "get_defined" } else { "get" };
            let read = self.up(&format!("{code}.{read}({name:?})"));
            return self.narrowed(name, E::atom(read, ty));
        }
        let ready = func != self.cx.func || self.cx.assigned.as_ref().is_none_or(|a| a.contains(name));
        if !ready {
            self.note_maybe(func, name);
        }
        if self.maybe.contains(&id) {
            let read = if func == 0 { "defined" } else { "bound" };
            let read = self.up(&format!("py::{read}(&{code}, {name:?})"));
            return self.narrowed(name, E::atom(read, ty));
        }
        self.narrowed(name, E::place(code, ty))
    }

    pub fn read_self(&mut self) -> R<E> {
        let f = &self.m.funcs[self.cx.func];
        let class = f.class.or_else(|| self.outer_class());
        let Some(class) = class else { return self.no(f.offset, "self outside a class") };
        if f.kind == FnKind::ClassMethod {
            return Ok(E::atom("()", Ty::Type(class)));
        }
        let me = self.cx.me.clone();
        let kind = if me == "self" { Kind::Ref } else { Kind::Place };
        Ok(E::new(me, Ty::Class(class), kind))
    }
    fn outer_class(&self) -> Option<usize> {
        let mut func = Some(self.cx.func);
        while let Some(f) = func {
            if self.m.funcs[f].class.is_some() {
                return self.m.funcs[f].class;
            }
            func = self.m.funcs[f].parent;
        }
        None
    }

    fn read_global(&mut self, name: &str) -> R<E> {
        let ty = self.fact(&Self::global_key(name));
        if self.consts.contains(name) {
            return Ok(E::atom(const_name(name), ty));
        }
        let code = self.up(&format!("py::global(&G_{name}, {name:?})"));
        self.narrowed(name, E::atom(code, ty))
    }

    /// Stop here, or in the learning passes carry on with an unknown value
    pub fn no<T>(&self, offset: u32, what: impl Into<String>) -> R<T> {
        no(offset, what)
    }

    /// The Rust name of the type
    pub fn rust(&self, ty: &Ty) -> String {
        match self.full(ty) {
            Ty::Unknown | Ty::Never | Ty::None | Ty::Var(_) | Ty::Type(_) => "()".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Int => "i64".to_string(),
            Ty::Float => "f64".to_string(),
            Ty::Str => "py::Str".to_string(),
            Ty::Bytes => "py::Bytes".to_string(),
            Ty::List(t) => format!("py::List<{}>", self.rust(&t)),
            Ty::Set(t) => format!("py::Set<{}>", self.rust(&t)),
            Ty::Deque(t) => format!("py::Deque<{}>", self.rust(&t)),
            Ty::Iter(t) => format!("py::Iter<{}>", self.rust(&t)),
            Ty::VTuple(t) => format!("py::Tup<{}>", self.rust(&t)),
            Ty::Opt(t) => format!("Option<{}>", self.rust(&t)),
            Ty::Dict(k, v) => format!("py::Dict<{}, {}>", self.rust(&k), self.rust(&v)),
            Ty::Tuple(items) if items.len() == 1 => format!("({},)", self.rust(&items[0])),
            Ty::Tuple(items) => format!("({})", items.iter().map(|t| self.rust(t)).collect::<Vec<_>>().join(", ")),
            Ty::Func(params, ret) => {
                let params: Vec<String> = params.iter().map(|t| self.rust(t)).collect();
                format!("std::rc::Rc<dyn Fn({}) -> py::Res<{}>>", params.join(", "), self.rust(&ret))
            }
            Ty::Class(c) => ident(&self.class(self.root(c)).name),
            Ty::Any => "py::Value".to_string(),
            Ty::Exc => "py::Exc".to_string(),
            Ty::Native(name) => NATIVES.iter().find(|(n, _)| *n == name).map_or(String::new(), |(_, path)| path.to_string()),
            Ty::Ext(path) => format!("py::Handle<{path}>"),
        }
    }

    /// The type an annotation stands for. It stays the same one place for every
    /// pass, so that what is learned about it is kept
    pub fn annotation(&mut self, e: X) -> R<Ty> {
        let site = e as *const Expr as usize;
        if let Some(ty) = self.annotated.get(&site) {
            return Ok(ty.clone());
        }
        let written = self.written_type(e)?;
        let held = self.t.hold(&written);
        self.t.declare(&held);
        self.annotated.insert(site, held.clone());
        Ok(held)
    }

    fn written_type(&mut self, e: X) -> R<Ty> {
        match e {
            Expr::Constant(c) => match &c.value {
                Constant::None => Ok(Ty::None),
                Constant::Str(text) => match Expr::parse(text, "<annotation>") {
                    Ok(inner) => self.annotation(Box::leak(Box::new(inner))),
                    Err(_) => self.no(at(e), "this annotation"),
                },
                Constant::Ellipsis => Ok(Ty::Any),
                _ => self.no(at(e), "this annotation"),
            },
            Expr::BinOp(b) if b.op == ast::Operator::BitOr => {
                let (x, y) = (self.annotation(&b.left)?, self.annotation(&b.right)?);
                Ok(self.union(x, y))
            }
            Expr::Subscript(s) => {
                let args: Vec<X> = match &*s.slice {
                    Expr::Tuple(t) => t.elts.iter().collect(),
                    one => vec![one],
                };
                self.generic(&s.value, args, e)
            }
            Expr::Name(_) | Expr::Attribute(_) => self.generic(e, Vec::new(), e),
            _ => self.no(at(e), "this annotation"),
        }
    }

    /// `int | float` stays "any": the two print differently
    fn union(&mut self, x: Ty, y: Ty) -> Ty {
        let base = |t: &Ty| if let Ty::Opt(inner) = t { (**inner).clone() } else { t.clone() };
        match (base(&x), base(&y)) {
            (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int) => Ty::Any,
            _ => self.t.join(&x, &y),
        }
    }

    fn generic(&mut self, name: X, args: Vec<X>, whole: X) -> R<Ty> {
        let written = dotted(name).unwrap_or_default();
        if let Some(alias) = self.m.aliases.get(&written).copied() {
            return self.annotation(alias);
        }
        if let Some(class) = self.m.class_ids.get(&written) {
            return Ok(Ty::Class(*class));
        }
        let full = self.path(name).unwrap_or(written.clone());
        let short = full.rsplit('.').next().unwrap_or("").to_string();
        let site = whole as *const Expr as usize;
        let part = |g: &mut Gen, i: usize| match args.get(i) {
            Some(a) => g.annotation(a),
            None => Ok(g.t.site(site, i)),
        };
        Ok(match short.as_str() {
            "int" => Ty::Int,
            "float" => Ty::Float,
            "str" => Ty::Str,
            "bytes" => Ty::Bytes,
            "bytearray" => Ty::Native("bytearray"),
            "bool" => Ty::Bool,
            "object" | "Any" => Ty::Any,
            "list" | "List" | "Sequence" | "Iterable" | "Collection" | "MutableSequence" => list(part(self, 0)?),
            "set" | "Set" | "frozenset" | "FrozenSet" | "AbstractSet" => Ty::Set(Box::new(part(self, 0)?)),
            "deque" | "Deque" => Ty::Deque(Box::new(part(self, 0)?)),
            "Iterator" | "Generator" => Ty::Iter(Box::new(part(self, 0)?)),
            "Counter" => {
                let keys = part(self, 0)?;
                self.t.counter(keys, site)
            }
            "dict" | "Dict" | "Mapping" | "MutableMapping" | "defaultdict" | "DefaultDict" | "OrderedDict" => {
                dict(part(self, 0)?, part(self, 1)?)
            }
            "tuple" | "Tuple" => match args.as_slice() {
                [] => Ty::VTuple(Box::new(Ty::Any)),
                [one, Expr::Constant(c)] if c.value == Constant::Ellipsis => Ty::VTuple(Box::new(self.annotation(one)?)),
                many => Ty::Tuple(many.iter().map(|a| self.annotation(a)).collect::<R<Vec<Ty>>>()?),
            },
            "Optional" => opt(part(self, 0)?),
            "Final" | "ClassVar" | "Annotated" => part(self, 0)?,
            "Union" => {
                let mut all = Ty::Unknown;
                for a in &args {
                    let one = self.annotation(a)?;
                    all = self.union(all, one);
                }
                all
            }
            "Literal" => args.iter().fold(Ty::Unknown, |t, a| {
                let one = if text(a).is_some() { Ty::Str } else { Ty::Int };
                self.t.join(&t, &one)
            }),
            "Callable" => match args.as_slice() {
                [Expr::List(params), ret] => {
                    let params = params.elts.iter().map(|a| self.annotation(a)).collect::<R<Vec<Ty>>>()?;
                    Ty::Func(params, Box::new(self.annotation(ret)?))
                }
                _ => return self.no(at(whole), "a function type without its parameter types"),
            },
            "type" | "Type" => match part(self, 0)? {
                Ty::Class(c) => Ty::Type(c),
                _ => return self.no(at(whole), "this annotation"),
            },
            "Path" | "PurePath" => Ty::Native("path"),
            "datetime" | "date" => Ty::Native("datetime"),
            _ if full == "datetime.timedelta" => Ty::Native("timedelta"),
            _ if matches!(full.as_str(), "datetime.timezone" | "datetime.tzinfo") => Ty::Native("timezone"),
            _ if full == "random.Random" => Ty::Native("random"),
            _ if full == "pathlib.PurePosixPath" => Ty::Native("posix path"),
            _ if full == "time.struct_time" => Ty::Native("struct_time"),
            "Match" => Ty::Native("match"),
            "Logger" => Ty::Native("logger"),
            "socket" if full == "socket.socket" => Ty::Native("socket"),
            _ if full == "sqlite3.Connection" => super::sqlite::CONNECTION,
            _ if full == "sqlite3.Cursor" => super::sqlite::CURSOR,
            _ if full == "sqlite3.Row" => Ty::Any,
            _ if super::web::class_type(&full).is_some() => super::web::class_type(&full).unwrap_or(Ty::Any),
            _ if full == "threading.Thread" => Ty::Native("thread"),
            _ if matches!(full.as_str(), "threading.Lock" | "threading.RLock" | "threading.Semaphore" | "threading.BoundedSemaphore") => Ty::Native("lock"),
            _ if full == "threading.Event" => Ty::Native("event"),
            _ if full == "queue.Queue" => Ty::Native("queue"),
            _ if full == "argparse.Namespace" => Ty::Native("namespace"),
            _ if full == "argparse.ArgumentParser" => Ty::Native("argparser"),
            _ if full == "argparse._SubParsersAction" => Ty::Native("commands"),
            _ if super::net::exception_name(&full).is_some() => Ty::Exc,
            "Pattern" => match part(self, 0)? {
                Ty::Bytes => Ty::Native("bytes regex"),
                _ => Ty::Native("regex"),
            },
            _ if matches!(full.as_str(), "hashlib._Hash" | "_hashlib.HASH") => Ty::Native("hash"),
            "BinaryIO" => Ty::Native("binary file"),
            "IO" if matches!(whole, Expr::Subscript(_)) && part(self, 0)? == Ty::Bytes => Ty::Native("binary file"),
            "TextIO" | "IO" | "TextIOWrapper" => Ty::Native("file"),
            "NoReturn" | "Never" => Ty::None,
            _ if crate::runtime::is_exception(&short) => Ty::Exc,
            _ => match self.layer.as_ref().and_then(|l| l.type_at(&full)) {
                Some(ty) => ty,
                None if written.split('.').next().is_some_and(|first| self.m.absent.contains(first)) => Ty::Any,
                None => return self.no(at(whole), format!("the type {written}")),
            },
        })
    }
}
