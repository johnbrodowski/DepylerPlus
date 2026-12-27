//! What a test tells about the types of the names in it
use super::*;
use rustpython_parser::ast::{self, BoolOp, CmpOp, Constant, UnaryOp};

pub type Facts = Vec<(String, Ty)>;

/// `isinstance` classes that Python calls by these names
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
        if self.path(e).is_some() {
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
        let name = dotted(class).unwrap_or_default();
        let id = self.m.class_ids.get(&name).copied();
        let second = self.path(class).and_then(|p| super::net::exception_name(&p));
        let short = second.unwrap_or_else(|| name.rsplit('.').next().unwrap_or("")).to_string();
        let short = if short == "deque" { "collections.deque".to_string() } else { short };
        let short = if id.is_some() { crate::link::identity(&short) } else { short };
        let seen = self.t.see(&e.ty);
        Ok(match (&seen, id) {
            (Ty::Unknown, _) => "true && true".to_string(),
            (Ty::Class(have), Some(want)) => self.class_test(e, *have, want),
            (Ty::Opt(inner), Some(_)) => {
                let v = self.temp("v");
                let test = self.instance_of(&E::new(v.clone(), (**inner).clone(), Kind::Ref), class)?;
                format!("{}.as_ref().is_some_and(|{v}| {test})", e.head())
            }
            (Ty::Opt(inner), None) => {
                let test = self.instance_of(&E::place("v", (**inner).clone()), class)?;
                if test == "true" { format!("{}.is_some()", e.head()) } else { "false".to_string() }
            }
            (Ty::Any, _) => format!("{}.is_a({short:?})", e.head()),
            (Ty::Exc, _) => format!("{}.is({short:?})", e.head()),
            (known, _) => {
                let same = match (known, short.as_str()) {
                    (_, "object") | (Ty::Bool, "int" | "bool") | (Ty::Int, "int") | (Ty::Float, "float") | (Ty::Str, "str") | (Ty::Bytes, "bytes") => true,
                    (Ty::List(_), "list") | (Ty::Dict(..), "dict") | (Ty::Set(_), "set") => true,
                    (Ty::Tuple(_) | Ty::VTuple(_), "tuple") | (Ty::Deque(_), "collections.deque") => true,
                    (Ty::Class(c), _) => {
                        (self.class(*c).exc_base.is_some() && self.based_on(*c, &short))
                            || self.class(*c).builtin_base.as_deref() == Some(short.as_str())
                    }
                    (Ty::Native(n), _) => *n == short.to_lowercase(),
                    _ => false,
                };
                same.to_string()
            }
        })
    }
    pub fn based_on(&self, class: usize, exc: &str) -> bool {
        self.class(class).exc_base.as_deref().is_some_and(|b| crate::runtime::exception_is(b, exc))
    }

    fn class_test(&mut self, e: &E, have: usize, want: usize) -> String {
        if self.t.is_sub(have, want) {
            return "true".to_string();
        }
        if !self.t.is_sub(want, have) {
            return "false".to_string();
        }
        let ids: Vec<String> = self.family(want).iter().map(|c| c.to_string()).collect();
        format!("matches!({}.class_id(), {})", e.head(), ids.join(" | "))
    }
}
