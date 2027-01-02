//! Changing a value from one type to another
use super::*;

impl Gen {
    /// Whether a value of type `from` can be stored as `to` without widening `to`
    pub fn fits(&self, from: &Ty, to: &Ty) -> bool {
        match (self.full(from), self.full(to)) {
            (a, b) if a == b => true,
            (Ty::Unknown | Ty::Never | Ty::Any, _) | (_, Ty::Any | Ty::Unknown) => true,
            (Ty::None, b) => matches!(b, Ty::Opt(_)),
            (Ty::Opt(a), Ty::Opt(b)) => self.fits(&a, &b),
            (Ty::Opt(a), b) => self.fits(&a, &b),
            (a, Ty::Opt(b)) => self.fits(&a, &b),
            (Ty::Bool, Ty::Int | Ty::Float) | (Ty::Int, Ty::Float) => true,
            (Ty::Tuple(a), Ty::Tuple(b)) => a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| self.fits(x, y)),
            (Ty::Tuple(a), Ty::VTuple(b)) => a.iter().all(|x| self.fits(x, &b)),
            (Ty::VTuple(a), Ty::VTuple(b)) | (Ty::List(a), Ty::List(b)) | (Ty::Set(a), Ty::Set(b)) | (Ty::Deque(a), Ty::Deque(b)) => {
                self.fits(&a, &b)
            }
            // a set or a deque kept in a list's place would have to be copied
            // and would then behave as a list, so the place becomes "any"
            (Ty::Iter(a) | Ty::VTuple(a), Ty::List(b)) | (Ty::List(a), Ty::Iter(b)) => self.fits(&a, &b),
            (Ty::Dict(k, v), Ty::Dict(k2, v2)) => self.fits(&k, &k2) && self.fits(&v, &v2),
            (Ty::Iter(a), Ty::Iter(b)) => self.fits(&a, &b),
            (Ty::Class(a), Ty::Class(b)) => self.root(a) == self.root(b),
            (Ty::Class(a), Ty::Exc) => self.class(a).exc_base.is_some(),
            (Ty::Func(p, _), Ty::Func(q, _)) => p.len() == q.len(),
            (Ty::Ext(_), Ty::Ext(_)) => false,
            _ => false,
        }
    }

    /// Code for a closure body: exceptions leave the closure, not the function
    pub fn in_closure<T>(&mut self, f: impl FnOnce(&mut Gen) -> R<T>) -> R<T> {
        self.cx.frames.push(Frame { kind: FrameKind::Func, label: String::new(), used: [false; 3], flag: None });
        let out = f(self);
        self.cx.frames.pop();
        out
    }

    /// `|v| Ok(<v as the other type>)`
    pub(super) fn item_closure(&mut self, from: &Ty, to: &Ty) -> R<String> {
        let v = self.temp("v");
        let ty = self.rust(from);
        let body = self.in_closure(|g| g.coerce(E::atom(v.clone(), from.clone()), to))?;
        Ok(format!("|{v}: {ty}| Ok({})", body.own()))
    }

    pub fn coerce(&mut self, e: E, to: &Ty) -> R<E> {
        self.t.flow(&e.ty, to);
        let (from, to) = (self.full(&e.ty), self.full(to));
        if from == to || from == Ty::Never {
            return Ok(e);
        }
        // Where the two are written the same, the value is taken as it is
        if holds_mutable(&from) && holds_mutable(&to) && self.rust(&from) == self.rust(&to) {
            return Ok(E { ty: to, ..e });
        }
        let done = |code: String| Ok(E::atom(code, to.clone()));
        match (&from, &to) {
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(E { ty: to.clone(), ..e }),
            (Ty::Class(c), Ty::Str | Ty::Int | Ty::Float) if self.also_plain(*c) => {
                let plain = self.as_plain(e);
                self.coerce(plain, &to)
            }
            // a class kept where its type is not followed: it can be named and
            // compared, and stops the program if more is asked of it
            (Ty::Type(c), Ty::Any) => done(self.class_value_code(*c)),
            // as a value of unknown type it would not behave as bytes
            (Ty::Native("bytearray"), Ty::Any) => self.no(0, "a bytearray where values of other types also go"),
            (_, Ty::Any) => {
                if let Ty::Class(c) = self.t.see(&from) {
                    let family = self.family(c);
                    self.untyped.extend(family);
                }
                Ok(self.to_any(e, &from))
            }
            (Ty::Any, _) => {
                let ty = self.rust(&to);
                done(self.up(&format!("py::cast::<{ty}>({})", e.by_ref())))
            }
            (Ty::None, Ty::Opt(_)) if e.code == "()" => done("None".to_string()),
            (Ty::None, Ty::Opt(_)) => done(format!("{{ {}; None }}", e.code)),
            (Ty::Opt(a), Ty::Opt(b)) => {
                let v = self.temp("v");
                let inner = self.coerce(E::atom(v.clone(), (**a).clone()), b)?;
                done(format!("match {} {{ Some({v}) => Some({}), None => None }}", e.own(), inner.own()))
            }
            (_, Ty::Opt(b)) => {
                let inner = self.coerce(E { ty: from.clone(), ..e }, b)?;
                done(format!("Some({})", inner.own()))
            }
            (Ty::Opt(a), _) => {
                let some = self.up(&format!("py::some({})", e.own()));
                self.coerce(E::atom(some, (**a).clone()), &to)
            }
            (Ty::Int, Ty::Float) => Ok(match e.code.trim_end_matches("i64").parse::<i64>() {
                // `-8.0f64.powi(-2)` would be -(8^-2), so a negative number needs brackets
                Ok(n) if n < 0 => E::low(format!("{n}.0f64"), Ty::Float),
                Ok(n) => E::atom(format!("{n}.0f64"), Ty::Float),
                Err(_) => E::low(format!("{} as f64", e.head()), Ty::Float),
            }),
            (Ty::Bool, Ty::Int) => Ok(E::low(format!("{} as i64", e.head()), Ty::Int)),
            (Ty::Bool, Ty::Float) => Ok(E::low(format!("{} as i64 as f64", e.head()), Ty::Float)),
            (Ty::Tuple(a), Ty::Tuple(b)) if a.len() == b.len() => {
                let (names, parts) = self.open_tuple(a, b)?;
                let comma = if a.len() == 1 { "," } else { "" };
                done(format!("{{ let ({names}{comma}) = {}; ({}{comma}) }}", e.own(), parts.join(", ")))
            }
            (Ty::Tuple(a), Ty::VTuple(b)) => {
                let (names, parts) = self.open_tuple(a, &vec![(**b).clone(); a.len()])?;
                let comma = if a.len() == 1 { "," } else { "" };
                done(format!("{{ let ({names}{comma}) = {}; py::Tup::new(vec![{}]) }}", e.own(), parts.join(", ")))
            }
            (Ty::VTuple(a), Ty::VTuple(b)) => {
                let each = self.item_closure(a, b)?;
                let ty = self.rust(b);
                let code = self.up(&format!("{}.iter().map({each}).collect::<py::Res<Vec<{ty}>>>()", e.head()));
                done(format!("py::Tup::new({code})"))
            }
            (Ty::List(a), Ty::List(b)) | (Ty::Set(a), Ty::Set(b)) => {
                let each = self.item_closure(a, b)?;
                done(self.up(&format!("{}.convert({each})", owned(&e))))
            }
            (Ty::Dict(k, v), Ty::Dict(k2, v2)) => {
                let pair = |a: &Ty, b: &Ty| Ty::Tuple(vec![a.clone(), b.clone()]);
                let each = self.item_closure(&pair(k, v), &pair(k2, v2))?;
                done(self.up(&format!("{}.convert({each})", owned(&e))))
            }
            (Ty::Set(a) | Ty::Iter(a) | Ty::VTuple(a) | Ty::Deque(a), Ty::List(b)) => {
                // a list made from one of these is another object, which
                // nobody can tell only when nothing else holds the first
                let code = match &from {
                    Ty::Set(_) | Ty::Deque(_) => format!("py::List::collect({}.unshared().iter())", owned(&e)),
                    Ty::Iter(_) => {
                        let left = self.up(&format!("{}.unshared().rest()", owned(&e)));
                        format!("py::List::collect({left}.into_iter())")
                    }
                    _ => format!("py::List::collect({}.iter())", e.head()),
                };
                self.coerce(E::atom(code, list((**a).clone())), &list((**b).clone()))
            }
            // read one at a time as they are asked for, so that changes are seen
            (Ty::List(a), Ty::Iter(b)) => {
                let made = format!("py::Iter::over({}.iter())", owned(&e));
                self.coerce(E::atom(made, Ty::Iter(a.clone())), &Ty::Iter(b.clone()))
            }
            // taken one at a time still, each value changed as it comes
            (Ty::Iter(a), Ty::Iter(b)) => {
                let each = self.item_closure(a, b)?;
                done(format!("{}.convert({each})", e.head()))
            }
            (Ty::Class(a), Ty::Class(b)) if self.root(*a) == self.root(*b) => Ok(E { ty: to.clone(), ..e }),
            (Ty::Class(_), Ty::Exc) => done(format!("py::Exc::user({})", e.by_ref())),
            (Ty::Func(p, r), Ty::Func(q, s)) if p.len() == q.len() => self.adapt(&e, (p, r), (q, s)),
            _ => {
                let what = format!("a value of type {} where {} is expected", self.show(&from), self.show(&to));
                self.no(0, what)
            }
        }
    }

    fn open_tuple(&mut self, a: &[Ty], b: &[Ty]) -> R<(String, Vec<String>)> {
        let names: Vec<String> = a.iter().map(|_| self.temp("v")).collect();
        let mut parts = Vec::new();
        for ((name, x), y) in names.iter().zip(a).zip(b) {
            parts.push(self.coerce(E::atom(name.clone(), x.clone()), y)?.own());
        }
        Ok((names.join(", "), parts))
    }

    /// Wrap a function so it takes and gives other types
    fn adapt(&mut self, e: &E, from: (&Vec<Ty>, &Ty), to: (&Vec<Ty>, &Ty)) -> R<E> {
        let f = self.temp("f");
        let names: Vec<String> = to.0.iter().map(|_| self.temp("v")).collect();
        let code = self.in_closure(|g| {
            let mut args = Vec::new();
            for ((name, have), want) in names.iter().zip(to.0).zip(from.0) {
                args.push(g.coerce(E::atom(name.clone(), have.clone()), want)?.own());
            }
            let made = E::atom(format!("{f}({})?", args.join(", ")), from.1.clone());
            Ok(g.coerce(made, to.1)?.own())
        })?;
        let head: Vec<String> = names.iter().zip(to.0).map(|(n, t)| format!("{n}: {}", self.rust(t))).collect();
        let ty = Ty::Func(to.0.clone(), Box::new(to.1.clone()));
        let kind = self.rust(&ty);
        Ok(E::atom(format!("{{ let {f} = {}; std::rc::Rc::new(move |{}| Ok({code})) as {kind} }}", e.own(), head.join(", ")), ty))
    }

    pub(super) fn to_any(&mut self, e: E, from: &Ty) -> E {
        let code = match from {
            Ty::None if e.code == "()" => "py::Value::None".to_string(),
            Ty::None => format!("{{ {}; py::Value::None }}", e.code),
            Ty::Bool => format!("py::Value::Bool({})", e.code),
            Ty::Int => format!("py::Value::Int({})", e.code),
            Ty::Float => format!("py::Value::Float({})", e.code),
            Ty::Str => format!("py::Value::Str({})", e.own()),
            Ty::Bytes => format!("py::Value::Bytes({})", e.own()),
            Ty::List(t) if **t == Ty::Any => format!("py::Value::List({})", e.own()),
            Ty::VTuple(t) if **t == Ty::Any => format!("py::Value::Tuple({})", e.own()),
            Ty::Dict(k, v) if **k == Ty::Any && **v == Ty::Any => format!("py::Value::Dict({})", e.own()),
            // the types say which classes they are
            Ty::Tuple(items) if !items.is_empty() && items.iter().all(|t| matches!(self.t.see(t), Ty::Type(_))) => {
                let classes: Vec<String> = items
                    .iter()
                    .filter_map(|t| match self.t.see(t) {
                        Ty::Type(c) => Some(self.class_value_code(c)),
                        _ => None,
                    })
                    .collect();
                format!("{{ let _ = {}; py::Value::Tuple(py::Tup::new(vec![{}])) }}", e.own(), classes.join(", "))
            }
            // handed over: a container that only this holds can be rebuilt
            _ if holds_mutable(from) => format!("py::give({})", owned(&e)),
            _ => format!("py::value({})", e.by_ref()),
        };
        E::atom(code, Ty::Any)
    }

    /// `e` as a value of unknown type for a receiver that only reads it while
    /// it is passed, as `json.dumps` does: a typed container stays as it is
    pub fn look(&mut self, e: E) -> R<E> {
        let from = self.full(&e.ty);
        if holds_mutable(&from) {
            return Ok(E::atom(format!("py::look({})", e.by_ref()), Ty::Any));
        }
        self.coerce(e, &Ty::Any)
    }

    /// A type in Python's words, for messages
    pub fn show(&self, ty: &Ty) -> String {
        let many = |items: &[Ty]| items.iter().map(|t| self.show(t)).collect::<Vec<_>>().join(", ");
        match self.full(ty) {
            Ty::Unknown | Ty::Var(_) => "unknown".into(),
            Ty::Never => "never".into(),
            Ty::None => "None".into(),
            Ty::Bool => "bool".into(),
            Ty::Int => "int".into(),
            Ty::Float => "float".into(),
            Ty::Str => "str".into(),
            Ty::Bytes => "bytes".into(),
            Ty::List(t) => format!("list[{}]", self.show(&t)),
            Ty::Set(t) => format!("set[{}]", self.show(&t)),
            Ty::Deque(t) => format!("deque[{}]", self.show(&t)),
            Ty::Iter(t) => format!("Iterator[{}]", self.show(&t)),
            Ty::Dict(k, v) => format!("dict[{}, {}]", self.show(&k), self.show(&v)),
            Ty::Tuple(items) => format!("tuple[{}]", many(&items)),
            Ty::VTuple(t) => format!("tuple[{}, ...]", self.show(&t)),
            Ty::Opt(t) => format!("{} | None", self.show(&t)),
            Ty::Func(p, r) => format!("Callable[[{}], {}]", many(&p), self.show(&r)),
            Ty::Class(c) => self.class(c).name.clone(),
            Ty::Type(c) => format!("type[{}]", self.class(c).name),
            Ty::Any => "Any".into(),
            Ty::Exc => "Exception".into(),
            Ty::Native(n) => n.into(),
            Ty::Ext(path) => path,
        }
    }
}

/// Whether a value of this type is, or has inside, something that can change
/// and is not an object of a class
pub fn holds_mutable(ty: &Ty) -> bool {
    matches!(ty, Ty::List(_) | Ty::Set(_) | Ty::Dict(..) | Ty::Deque(_) | Ty::Iter(_))
        || matches!(ty, Ty::Tuple(_) | Ty::VTuple(_) | Ty::Opt(_)) && ty.children().into_iter().any(holds_mutable)
}

/// The value of `e` with a handle of its own
fn owned(e: &E) -> String {
    let own = e.own();
    if e.kind == Kind::Low { format!("({own})") } else { own }
}
