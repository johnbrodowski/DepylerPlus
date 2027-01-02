//! What a test tells about the types of the names in it
use crate::mro::Entry;
use super::*;
use rustpython_parser::ast::{self, BoolOp, CmpOp, Constant, UnaryOp};

pub type Facts = Vec<(String, Ty)>;

/// `isinstance` classes that Python calls by these names
/// The name of a type that Python has of its own
pub fn plain_name(ty: &Ty) -> Option<&'static str> {
    Some(match ty {
        Ty::Str => "str",
        Ty::Bytes => "bytes",
        Ty::List(_) => "list",
        Ty::Dict(..) => "dict",
        Ty::Set(_) => "set",
        Ty::Tuple(_) | Ty::VTuple(_) => "tuple",
        Ty::Float => "float",
        Ty::Bool => "bool",
        Ty::Int => "int",
        _ => return None,
    })
}

fn plain_type(name: &str) -> Option<Ty> {
    Some(match name {
        "str" => Ty::Str,
        "bytes" => Ty::Bytes,
        "list" => list(Ty::Any),
        "dict" => dict(Ty::Any, Ty::Any),
        "set" => Ty::Set(Box::new(Ty::Any)),
        "tuple" => Ty::VTuple(Box::new(Ty::Any)),
        "float" => Ty::Float,
        "bool" => Ty::Bool,
        "int" => Ty::Int,
        _ => return None,
    })
}

impl Gen {
    /// A name for storage whose type a test can pin down: `x`, `x.y`, `x[0]`
    pub fn narrow_path(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Name(n) => Some(n.id.to_string()),
            Expr::Attribute(a) => Some(format!("{}.{}", self.narrow_path(&a.value)?, a.attr)),
            Expr::Subscript(s) => match &*s.slice {
                Expr::Constant(c) => match &c.value {
                    Constant::Int(i) => Some(format!("{}[{i}]", self.narrow_path(&s.value)?)),
                    Constant::Str(t) => Some(format!("{}[{t:?}]", self.narrow_path(&s.value)?)),
                    _ => None,
                },
                _ => None,
            },
            Expr::NamedExpr(n) => self.narrow_path(&n.target),
            _ => None,
        }
    }

    /// Apply what is known about `path` to the value just read from it
    pub fn narrowed(&mut self, path: &str, base: E) -> R<E> {
        let Some((_, to)) = self.cx.narrow.iter().rev().find(|(p, _)| p == path).cloned() else { return Ok(base) };
        let from = self.t.see(&base.ty);
        let target = self.full(&to);
        match (&from, &target) {
            (_, Ty::None) if matches!(from, Ty::Opt(_) | Ty::Any) => Ok(E::atom("()", Ty::None)),
            // "none or anything" is written as anything: no `Option` to open
            (Ty::Opt(inner), _) if self.full(inner) == Ty::Any => Ok(E { ty: Ty::Any, ..base }),
            (Ty::Opt(inner), t) if !matches!(t, Ty::Opt(_)) => {
                let some = E::atom(self.up(&format!("py::some({})", base.own())), (**inner).clone());
                Ok(match (self.t.see(inner), t) {
                    (Ty::Class(_), Ty::Class(_)) => E { ty: to, ..some },
                    _ => some,
                })
            }
            (Ty::Any, t) if *t != Ty::Any => self.coerce(base, &to),
            (Ty::Class(_), Ty::Class(_)) => Ok(E { ty: to, ..base }),
            _ => Ok(base),
        }
    }

    pub fn with_facts<T>(&mut self, facts: Facts, f: impl FnOnce(&mut Gen) -> R<T>) -> R<T> {
        let mark = self.cx.narrow.len();
        let ready = self.cx.assigned.clone();
        self.cx.narrow.extend(facts);
        let out = f(self);
        self.cx.narrow.truncate(mark);
        self.cx.assigned = ready;
        out
    }

    /// Drop what was known about names that now hold something else
    pub fn forget(&mut self, names: &[String]) {
        self.cx.narrow.retain(|(path, _)| {
            !names.iter().any(|n| path == n || path.strip_prefix(n.as_str()).is_some_and(|r| r.starts_with(['.', '['])))
        });
    }

    /// Facts that hold when the test is true, and when it is false
    pub fn learn(&mut self, e: X) -> R<(Facts, Facts)> {
        Ok(match e {
            Expr::UnaryOp(u) if u.op == UnaryOp::Not => {
                let (yes, no) = self.learn(&u.operand)?;
                (no, yes)
            }
            Expr::BoolOp(b) => {
                let mark = self.cx.narrow.len();
                let mut all = Vec::new();
                for v in &b.values {
                    let (yes, no) = self.learn(v)?;
                    let known = if b.op == BoolOp::And { yes } else { no };
                    self.cx.narrow.extend(known.clone());
                    all.extend(known);
                }
                self.cx.narrow.truncate(mark);
                if b.op == BoolOp::And { (all, Vec::new()) } else { (Vec::new(), all) }
            }
            Expr::Compare(c) if c.ops.len() == 1 && is_none(&c.comparators[0]) => {
                let (yes, no) = self.none_facts(&c.left)?;
                match c.ops[0] {
                    CmpOp::Is | CmpOp::Eq => (yes, no),
                    CmpOp::IsNot | CmpOp::NotEq => (no, yes),
                    _ => Default::default(),
                }
            }
            Expr::Call(c) if self.path(&c.func).as_deref() == Some("isinstance") && c.args.len() == 2 => self.instance_facts(c)?,
            Expr::Name(_) | Expr::Attribute(_) | Expr::Subscript(_) | Expr::NamedExpr(_) => {
                let (_, no) = self.none_facts(e)?;
                (no, Vec::new())
            }
            _ => Default::default(),
        })
    }

    /// The type at a path, without what is already known about it
    fn path_type(&mut self, e: X) -> R<Option<(String, Ty)>> {
        let Some(path) = self.narrow_path(e) else { return Ok(None) };
        let e = if let Expr::NamedExpr(n) = e { &*n.target } else { e };
        if self.path(e).is_some() || name_of(e).is_some_and(|n| self.only_tested(n)) {
            return Ok(None);
        }
        let made = self.value(e)?;
        Ok(Some((path, self.t.see(&made.ty))))
    }

    fn none_facts(&mut self, e: X) -> R<(Facts, Facts)> {
        Ok(match self.path_type(e)? {
            Some((path, Ty::Opt(inner))) => (vec![(path.clone(), Ty::None)], vec![(path, *inner)]),
            Some((path, Ty::Any)) => (vec![(path, Ty::None)], Vec::new()),
            _ => Default::default(),
        })
    }

    fn instance_facts(&mut self, c: &'static ast::ExprCall) -> R<(Facts, Facts)> {
        let Some((path, have)) = self.path_type(&c.args[0])? else { return Ok(Default::default()) };
        let Some(name) = dotted(&c.args[1]) else { return Ok(Default::default()) };
        if let Some(class) = self.m.class_ids.get(&name).copied() {
            let rest = match &have {
                Ty::Opt(inner) if self.full(inner) == Ty::Class(class) => vec![(path.clone(), Ty::None)],
                _ => Vec::new(),
            };
            return Ok((vec![(path, Ty::Class(class))], rest));
        }
        let have = if let Ty::Opt(inner) = have { self.t.see(&inner) } else { have };
        Ok(match (have, plain_type(&name)) {
            // A bool also counts as an int, so "int" says too little
            (Ty::Any, Some(ty)) if ty != Ty::Int => (vec![(path, ty)], Vec::new()),
            (Ty::Any | Ty::Class(_), _) => Default::default(),
            (other, Some(_)) => (vec![(path, other)], Vec::new()),
            _ => Default::default(),
        })
    }

    /// `isinstance(x, C)`: "true" or "false" when the types already decide it
    pub fn instance_test(&mut self, c: &'static ast::ExprCall) -> R<String> {
        let e = self.value(&c.args[0])?;
        let classes: Vec<X> = match &c.args[1] {
            Expr::Tuple(t) => t.elts.iter().collect(),
            Expr::BinOp(b) => vec![&b.left, &b.right],
            one => vec![one],
        };
        let mut tests = Vec::new();
        for class in classes {
            tests.push(self.instance_of(&e, class)?);
        }
        if tests.iter().any(|t| t == "true") {
            return Ok("true".to_string());
        }
        tests.retain(|t| t != "false");
        Ok(if tests.is_empty() { "false".to_string() } else { tests.join(" || ") })
    }

    fn instance_of(&mut self, e: &E, class: X) -> R<String> {
        let mut name = dotted(class).unwrap_or_default();
        if matches!(name.as_str(), "IOError" | "EnvironmentError") && !self.m.class_ids.contains_key(&name) {
            name = "OSError".to_string();
        }
        if self.m.protocols.contains(&name) {
            return self.no(at(class), format!("isinstance with the protocol {name}"));
        }
        // the abstract classes are not names of types, so comparing names would
        // answer `False` for what Python says is one
        let mut alias = None;
        if let Some(path) = self.path(class) {
            if let Some((module, kind)) = path.rsplit_once('.') {
                // whatever name the program imported it by
                alias = match path.as_str() {
                    "collections.Counter" => Some("Counter"),
                    "collections.defaultdict" => Some("defaultdict"),
                    "collections.deque" => Some("deque"),
                    _ => None,
                };
                if matches!(module, "collections.abc" | "typing" | "numbers" | "types") {
                    alias = match (module, kind) {
                        ("typing", "List") => Some("list"),
                        ("typing", "Dict") => Some("dict"),
                        ("typing", "Set") => Some("set"),
                        ("typing", "Tuple") => Some("tuple"),
                        ("typing", "Deque") => Some("collections.deque"),
                        _ => None,
                    };
                    if alias.is_none() {
                        return match self.abstract_test(e, kind) {
                            Some(test) => Ok(test),
                            None => self.no(at(class), format!("isinstance of this value with {path}")),
                        };
                    }
                }
            }
        }
        let mut id = self.m.class_ids.get(&name).copied();
        // a class, or several, held in a variable
        if name.split('.').next().is_some_and(|first| !first.is_empty() && self.is_variable(first)) {
            let held = self.value(class)?;
            match self.t.see(&held.ty) {
                Ty::Unknown => return Ok("true && true".to_string()),
                Ty::Type(c) => id = Some(c),
                _ => {
                    let held = self.coerce(held, &Ty::Any)?;
                    let object = self.coerce(e.clone(), &Ty::Any)?;
                    return Ok(format!("{}.is_instance({})", object.head(), held.by_ref()));
                }
            }
        }
        if id.is_some_and(|c| self.class(c).local) {
            return self.no(at(class), format!("isinstance with {name}, a class that each call of its function makes anew"));
        }
        if let Some(want) = id.filter(|c| self.class(*c).hooked) {
            // the hook only adds to what is based on the class
            let based = matches!(self.t.see(&e.ty), Ty::Class(have) if self.t.is_sub(have, want));
            return match based && self.class(want).hook_only_adds {
                true => Ok("true".to_string()),
                false => self.no(at(class), format!("isinstance with {name}, which decides by its own __subclasshook__")),
            };
        }
        let second = self.path(class).and_then(|p| match p.as_str() {
            "struct.error" => Some("struct.error"),
            "binascii.Error" => Some("binascii.Error"),
            "re.error" => Some("re.error"),
            "sqlite3.Row" => Some("sqlite3.Row"),
            "sqlite3.Connection" => Some("sqlite3.Connection"),
            "sqlite3.Cursor" => Some("sqlite3.Cursor"),
            _ => super::net::exception_name(&p).or_else(|| super::web::CLASSES.iter().find(|(full, ..)| *full == p).map(|(_, class, _)| *class)),
        });
        let short = second.unwrap_or_else(|| alias.unwrap_or_else(|| name.rsplit('.').next().unwrap_or(""))).to_string();
        let short = if short == "deque" { "collections.deque".to_string() } else { short };
        let short = if id.is_some() { crate::link::identity(&short) } else { short };
        let seen = self.t.see(&e.ty);
        Ok(match (&seen, id) {
            (Ty::Unknown, _) => "true && true".to_string(),
            (Ty::Class(have), Some(want)) => self.class_test(e, *have, want),
            (Ty::Opt(inner), _) if short != "object" => {
                let v = self.temp("v");
                let test = self.instance_of(&E::new(v.clone(), (**inner).clone(), Kind::Ref), class)?;
                match test.as_str() {
                    "true" => format!("{}.is_some()", e.head()),
                    "false" => test,
                    _ => format!("{}.as_ref().is_some_and(|{v}| {test})", e.head()),
                }
            }
            (Ty::Any, _) => format!("{}.is_a({short:?})", e.head()),
            (Ty::Exc, _) => format!("{}.is({short:?})", e.head()),
            // the object may be of a subclass, which can have more parents
            (Ty::Class(have), _) => {
                let family = self.family(*have);
                let based: Vec<usize> = family.iter().copied().filter(|c| self.has_builtin(*c, &short)).collect();
                if based.len() == family.len() {
                    "true".to_string()
                } else if based.is_empty() {
                    "false".to_string()
                } else {
                    let ids: Vec<String> = based.iter().map(usize::to_string).collect();
                    format!("matches!({}.class_id(), {})", e.head(), ids.join(" | "))
                }
            }
            (Ty::Dict(..), _) if short == "defaultdict" => format!("{}.is_defaulting()", e.head()),
            (Ty::Dict(..), _) if short == "Counter" => format!("{}.is_counter()", e.head()),
            (known, _) => {
                let same = match (known, short.as_str()) {
                    (_, "object") | (Ty::Bool, "int" | "bool") | (Ty::Int, "int") | (Ty::Float, "float") | (Ty::Str, "str") | (Ty::Bytes, "bytes") => true,
                    (Ty::List(_), "list") | (Ty::Dict(..), "dict") | (Ty::Set(_), "set") => true,
                    (Ty::Tuple(_) | Ty::VTuple(_), "tuple") | (Ty::Deque(_), "collections.deque") => true,
                    (Ty::Native("url parts"), "tuple") => true,
                    (Ty::Native("url parts"), _) => return Ok(format!("{}.is_called({short:?})", e.head())),
                    (Ty::Native(_), _) if super::web::CLASSES.iter().any(|(_, class, ty)| *class == short && *ty == *known) => true,
                    (Ty::Native(n), _) => *n == short.to_lowercase().replace("sqlite3.", "sqlite "),
                    _ => false,
                };
                same.to_string()
            }
        })
    }
    /// `isinstance` with an abstract base class; `None` where the type does
    /// not tell
    fn abstract_test(&mut self, e: &E, kind: &str) -> Option<String> {
        let data = |name: &str| crate::runtime::data_kinds(name).contains(&kind);
        let unsure = matches!(kind, "FunctionType" | "MethodType");
        let yes = match self.t.see(&e.ty) {
            Ty::Unknown => return Some("true && true".to_string()),
            Ty::Any => return Some(format!("{}.is_kind({kind:?})", e.head())),
            Ty::Opt(inner) => {
                let v = self.temp("v");
                let test = self.abstract_test(&E::new(v.clone(), (*inner).clone(), Kind::Ref), kind)?;
                let none = kind == "NoneType" || kind == "Hashable";
                return Some(match (test.as_str(), none) {
                    ("false", false) => test,
                    ("false", true) => format!("{}.is_none()", e.head()),
                    ("true", false) => format!("{}.is_some()", e.head()),
                    ("true", true) => test,
                    (_, false) => format!("{}.as_ref().is_some_and(|{v}| {test})", e.head()),
                    (_, true) => format!("{}.as_ref().is_none_or(|{v}| {test})", e.head()),
                });
            }
            Ty::List(_) => data("list"),
            Ty::Tuple(_) | Ty::VTuple(_) => data("tuple"),
            Ty::Str | Ty::Bytes => data("str"),
            Ty::Deque(_) => data("deque"),
            Ty::Dict(..) => data("dict"),
            Ty::Set(_) => data("set"),
            Ty::Int | Ty::Bool => data("int"),
            Ty::Float => data("float"),
            Ty::None => kind == "NoneType" || data("None"),
            Ty::Func(..) if !unsure => data("function"),
            Ty::Type(_) => matches!(kind, "Callable" | "Hashable"),
            Ty::Class(have) => {
                let family = self.family(have);
                let is: Vec<usize> = family.iter().copied().filter(|c| self.kinds_of(*c).contains(&kind)).collect();
                if !is.is_empty() && is.len() < family.len() {
                    let ids: Vec<String> = is.iter().map(usize::to_string).collect();
                    return Some(format!("matches!({}.class_id(), {})", e.head(), ids.join(" | ")));
                }
                !is.is_empty()
            }
            _ => return None,
        };
        Some(yes.to_string())
    }

    /// The abstract base classes objects of a class of the program satisfy
    pub fn kinds_of(&self, class: usize) -> Vec<&'static str> {
        let mut out = Vec::new();
        for entry in &self.class(class).order {
            if let Entry::Builtin(b) = entry {
                out.extend(crate::runtime::data_kinds(b).iter().filter(|k| **k != "Hashable"));
            }
        }
        let has = |name: &str| self.method(class, name).is_some();
        if has("__iter__") {
            out.push("Iterable");
            if has("__next__") {
                out.push("Iterator");
            }
        }
        if has("__len__") {
            out.push("Sized");
        }
        if has("__contains__") {
            out.push("Container");
        }
        if has("__call__") {
            out.push("Callable");
        }
        if has("__reversed__") && has("__iter__") {
            out.push("Reversible");
        }
        if has("__len__") && has("__iter__") && has("__contains__") {
            out.push("Collection");
        }
        if !self.unhashable(class) {
            out.push("Hashable");
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether a built-in class is among those `class` is based on
    fn has_builtin(&self, class: usize, name: &str) -> bool {
        name == "object" || self.class(class).order.iter().any(|e| matches!(e, Entry::Builtin(b) if b == name))
    }

    /// `issubclass` of classes that are written by name
    pub fn subclass_test(&mut self, c: &'static ast::ExprCall) -> R<String> {
        let [first, second] = c.args.as_slice() else { return self.no(c.range.start().into(), "issubclass with these arguments") };
        let wanted: Vec<X> = match second {
            Expr::Tuple(t) => t.elts.iter().collect(),
            Expr::BinOp(b) => vec![&b.left, &b.right],
            one => vec![one],
        };
        if let Some(name) = name_of(first).filter(|n| self.only_tested(n)) {
            let held = self.read(name, at(first))?;
            let exc = self.temp("exc");
            let mut tests = Vec::new();
            for class in wanted {
                tests.push(self.handler_test(Some(class), &exc, at(class))?.0);
            }
            let test = tests.join(" || ");
            let error = self.throw("py::Exc::new(\"TypeError\", \"issubclass() arg 1 must be a class\")");
            return Ok(match self.t.see(&held.ty) {
                Ty::Opt(_) => format!("match &{} {{ Some({exc}) => {test}, None => {error} }}", held.head()),
                _ => format!("{{ let {exc} = &{}; {test} }}", held.head()),
            });
        }
        let (from, order) = match name_of(first).and_then(|n| self.m.class_ids.get(n).copied()) {
            Some(id) => (Some(id), self.class(id).order.clone()),
            None => match self.path(first).as_deref().filter(|n| crate::runtime::is_exception(n)) {
                Some(n) => (None, crate::mro::builtin(n)),
                None => return self.no(at(first), "issubclass of a class that is not written by name"),
            },
        };
        let mut found = false;
        for class in wanted {
            let name = dotted(class).unwrap_or_default();
            let name = self.path(class).filter(|full| full == "OSError").unwrap_or(name);
            if self.m.class_ids.get(&name).is_some_and(|c| self.class(*c).local) {
                return self.no(at(class), format!("issubclass with {name}, a class that each call of its function makes anew"));
            }
            if self.m.class_ids.get(&name).is_some_and(|c| self.class(*c).hooked && !(self.class(*c).hook_only_adds && order.contains(&Entry::User(*c)))) {
                return self.no(at(class), format!("issubclass with {name}, which decides by its own __subclasshook__"));
            }
            let want = match self.m.class_ids.get(&name) {
                Some(id) => Entry::User(*id),
                None if name == "object" => return Ok("true".to_string()),
                None if crate::runtime::is_exception(&name) || matches!(name.as_str(), "str" | "int" | "dict" | "list" | "tuple") => {
                    Entry::Builtin(name)
                }
                None => return self.no(at(class), format!("issubclass with {name}")),
            };
            found |= order.contains(&want) || from.is_some_and(|id| want == Entry::User(id));
        }
        Ok(found.to_string())
    }

    fn class_test(&mut self, e: &E, have: usize, want: usize) -> String {
        if self.t.is_sub(have, want) {
            return "true".to_string();
        }
        // a class with both among its parents is an instance of both
        let both: Vec<String> = self.family(want).into_iter().filter(|c| self.t.is_sub(*c, have)).map(|c| c.to_string()).collect();
        if both.is_empty() {
            return "false".to_string();
        }
        let ids = both;
        format!("matches!({}.class_id(), {})", e.head(), ids.join(" | "))
    }
}
