//! Calls into a stand-in library: turning Python values into what its Rust
//! signatures ask for, and its results back into Python values.
use super::call::Arg;
use super::expr::typed;
use super::*;
use crate::layer::{Layer, LayerParam, RType, Sig, Struct};
use std::rc::Rc;

fn short(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// The Python type of a result, and code to make it from the Rust value `code`
fn from_rust(ty: &RType, code: &str) -> Option<(String, Ty)> {
    Some(match ty {
        RType::Int(t) if t == "i64" => (code.to_string(), Ty::Int),
        RType::Int(_) => (format!("({code} as i64)"), Ty::Int),
        RType::Float(t) if t == "f64" => (code.to_string(), Ty::Float),
        RType::Float(_) => (format!("({code} as f64)"), Ty::Float),
        RType::Bool => (code.to_string(), Ty::Bool),
        RType::Str | RType::String => (format!("py::Str::from({code})"), Ty::Str),
        RType::Unit => (code.to_string(), Ty::None),
        RType::Struct(p) => (format!("py::Handle::new({code}, {:?})", short(p)), Ty::Ext(p.clone())),
        RType::Ref(inner) => return from_rust(inner, &format!("({code}).clone()")),
        RType::Option(inner) => {
            let (conv, ty) = from_rust(inner, "x")?;
            let code = if conv == "x" { code.to_string() } else { format!("({code}).map(|x| {conv})") };
            (code, opt(ty))
        }
        RType::Vec(inner) => {
            let (conv, ty) = from_rust(inner, "x")?;
            (format!("py::List::collect(({code}).into_iter().map(|x| {conv}))"), list(ty))
        }
        RType::Tuple(parts) => {
            let made = parts.iter().enumerate().map(|(i, p)| from_rust(p, &format!("t.{i}"))).collect::<Option<Vec<_>>>()?;
            let codes: Vec<&str> = made.iter().map(|(c, _)| c.as_str()).collect();
            let tys = made.iter().map(|(_, t)| t.clone()).collect();
            (format!("{{ let t = {code}; ({}) }}", codes.join(", ")), Ty::Tuple(tys))
        }
        RType::Any(_) | RType::Unknown => return None,
    })
}

/// What to suggest to Python code building an argument for this parameter
fn hint(ty: &RType) -> Ty {
    match ty {
        RType::Int(_) => Ty::Int,
        RType::Float(_) => Ty::Float,
        RType::Bool => Ty::Bool,
        RType::Str | RType::String => Ty::Str,
        RType::Struct(p) => Ty::Ext(p.clone()),
        RType::Ref(inner) | RType::Option(inner) => hint(inner),
        _ => Ty::Unknown,
    }
}

fn left_out(p: &LayerParam) -> Option<String> {
    p.default.clone().or_else(|| match &p.ty {
        RType::Option(_) => Some("None".to_string()),
        RType::Bool => Some("false".to_string()),
        RType::Int(_) => Some("0".to_string()),
        RType::Float(_) => Some("0.0".to_string()),
        _ => None,
    })
}

impl Gen {
    pub fn in_layer(&self, path: &str) -> bool {
        self.layer.as_ref().is_some_and(|l| l.inside(path).is_some())
    }

    fn stand_in(&self, offset: u32) -> R<Rc<Layer>> {
        self.layer.clone().map_or_else(|| no(offset, "a library with no stand-in"), Ok)
    }

    fn shape<'a>(layer: &'a Layer, path: &str, offset: u32) -> R<&'a Struct> {
        layer.structs.get(path).map_or_else(|| no(offset, format!("the type {path}")), Ok)
    }

    /// The function that builds a struct from that many parts, such as `Rect`
    fn builder<'a>(layer: &'a Layer, path: &str, parts: usize) -> Option<&'a Sig> {
        layer.functions.values().find(|s| s.ret == RType::Struct(path.to_string()) && s.params.len() == parts && short(&s.rust) == short(path))
    }

    /// Code giving what `want` asks for from the variable `v`, if it can
    fn to_rust(&mut self, layer: &Layer, v: &str, ty: &Ty, want: &RType) -> R<Option<String>> {
        let seen = self.full(ty);
        let struct_of = |p: &str| layer.structs.get(p);
        Ok(match (want, &seen) {
            (RType::Int(t), Ty::Int | Ty::Bool | Ty::Float) => Some(if t == "i64" && seen == Ty::Int { v.to_string() } else { format!("({v} as {t})") }),
            (RType::Int(t), Ty::Any) => Some(format!("({} as {t})", self.up(&format!("py::int_of(&{v})")))),
            (RType::Float(t), Ty::Int | Ty::Float) => Some(format!("({v} as {t})")),
            (RType::Float(t), Ty::Any) => Some(format!("({} as {t})", self.up(&format!("py::float_of(&{v})")))),
            (RType::Bool, _) => Some(self.truth(&E::place(v, seen.clone()))),
            (RType::Str, Ty::Str) => Some(format!("&*{v}")),
            (RType::String, Ty::Str) => Some(format!("(*{v}).to_string()")),
            (RType::Option(_), Ty::None) => Some("None".to_string()),
            (RType::Option(w), Ty::Opt(x)) => self.to_rust(layer, "x", x, w)?.map(|c| format!("match {v} {{ Some(x) => Some({c}), None => None }}")),
            (RType::Option(w), _) => self.to_rust(layer, v, ty, w)?.map(|c| format!("Some({c})")),
            (RType::Ref(w), Ty::Ext(s)) if **w == RType::Struct(s.clone()) => Some(format!("&*{v}.get()")),
            (RType::Ref(w), _) => self.to_rust(layer, v, ty, w)?.map(|c| format!("&{c}")),
            (RType::Struct(p), Ty::Ext(s)) if p == s && struct_of(s).is_some_and(|x| x.clone) => Some(format!("{v}.get().clone()")),
            (RType::Struct(p), Ty::Tuple(items)) => match Self::builder(layer, p, items.len()) {
                Some(sig) => {
                    let mut parts = Vec::new();
                    for (i, (item, param)) in items.iter().zip(&sig.params).enumerate() {
                        let Some(code) = self.to_rust(layer, &format!("{v}.{i}"), item, &param.ty)? else { return Ok(None) };
                        parts.push(code);
                    }
                    Some(format!("{}({})", sig.rust, parts.join(", ")))
                }
                None => None,
            },
            (RType::Tuple(ws), Ty::Tuple(items)) if ws.len() == items.len() => {
                let mut parts = Vec::new();
                for (i, (item, w)) in items.iter().zip(ws).enumerate() {
                    let Some(code) = self.to_rust(layer, &format!("{v}.{i}"), item, w)? else { return Ok(None) };
                    parts.push(code);
                }
                Some(format!("({})", parts.join(", ")))
            }
            (RType::Any(choices), _) => match self.choose(layer, choices, &seen) {
                Some(RType::Struct(p)) if matches!(&seen, Ty::Ext(s) if *s == p) => {
                    Some(if struct_of(&p).is_some_and(|x| x.clone) { format!("{v}.get().clone()") } else { format!("&*{v}.get()") })
                }
                Some(choice) => self.to_rust(layer, v, ty, &choice)?,
                None => None,
            },
            _ => None,
        })
    }

    /// Which of the types a generic parameter accepts suits this value
    fn choose(&self, layer: &Layer, choices: &[RType], ty: &Ty) -> Option<RType> {
        let int = || choices.iter().find(|c| **c == RType::Int("i32".into())).or_else(|| choices.iter().find(|c| matches!(c, RType::Int(_))));
        let float = || choices.iter().find(|c| matches!(c, RType::Float(_)));
        match ty {
            Ty::Ext(s) => choices.iter().find(|c| **c == RType::Struct(s.clone())),
            Ty::Int | Ty::Bool => int().or_else(float),
            Ty::Float => float().or_else(int),
            Ty::Str => choices
                .iter()
                .find(|c| matches!(c, RType::Str | RType::String))
                .or_else(|| choices.iter().find(|c| matches!(c, RType::Option(x) if matches!(**x, RType::Str | RType::String)))),
            Ty::Tuple(items) => {
                let same = |c: &&RType| matches!(c, RType::Tuple(p) if p.len() == items.len());
                let whole = |c: &&RType| same(c) && matches!(c, RType::Tuple(p) if p.iter().all(|x| *x == RType::Int("i32".into())));
                choices.iter().find(whole).or_else(|| choices.iter().find(same)).or_else(|| {
                    choices.iter().find(|c| matches!(c, RType::Struct(p) if Self::builder(layer, p, items.len()).is_some()))
                })
            }
            _ => None,
        }
        .cloned()
    }

    /// Call a function, or a method of `me`
    fn layer_invoke(&mut self, sig: &Sig, me: Option<E>, args: Vec<Arg>, what: &str, offset: u32) -> R<E> {
        let layer = self.stand_in(offset)?;
        let mut lets = String::new();
        let receiver = me.map(|obj| {
            let name = self.temp("o");
            lets.push_str(&format!("let {name} = {}; ", obj.own()));
            name
        });
        // work everything out in the order it was written
        let mut given: Vec<(Option<String>, E)> = Vec::new();
        let mut position = 0;
        for a in &args {
            if a.star || a.spread {
                return self.no(offset, format!("* in a call of {what}"));
            }
            let slot = match &a.name {
                Some(n) => sig.params.iter().find(|p| p.name == *n),
                None => sig.params.get(position),
            };
            position += usize::from(a.name.is_none());
            let want = slot.map_or(Ty::Unknown, |p| hint(&p.ty));
            let made = self.arg(a, &want)?;
            if self.full(&made.ty) == Ty::Unknown && !self.strict {
                return Ok(E::unknown());
            }
            let name = self.temp("a");
            lets.push_str(&format!("let {name} = {}; ", typed(&made)));
            given.push((a.name.clone(), E::place(name, made.ty)));
        }
        // `Vector2(pos)` and `Rect(pos, size)`: sequences spread over plain parameters
        let parts: Vec<Vec<Ty>> = given
            .iter()
            .map(|(_, e)| match self.full(&e.ty) {
                Ty::Tuple(items) => items,
                _ => Vec::new(),
            })
            .collect();
        let spreads = given.len() < sig.params.len()
            && given.iter().all(|(n, _)| n.is_none())
            && parts.iter().all(|p| !p.is_empty())
            && parts.iter().map(Vec::len).sum::<usize>() == sig.params.len();
        if spreads {
            given = given
                .iter()
                .zip(parts)
                .flat_map(|((_, e), items)| {
                    let code = e.code.clone();
                    items.into_iter().enumerate().map(move |(i, t)| (None, E::place(format!("{code}.{i}"), t)))
                })
                .collect();
        }
        let mut codes: Vec<Option<String>> = vec![None; sig.params.len()];
        for (i, (name, value)) in given.into_iter().enumerate() {
            let at = match &name {
                Some(n) => sig.params.iter().position(|p| p.name == *n),
                None => Some(i).filter(|i| *i < sig.params.len()),
            };
            let Some(at) = at else { return self.no(offset, format!("this argument of {what}")) };
            let want = sig.params[at].ty.clone();
            let Some(code) = self.to_rust(&layer, &value.code, &value.ty, &want)? else {
                return self.no(offset, format!("passing {} to {what}", self.show(&value.ty)));
            };
            codes[at] = Some(code);
        }
        let mut all = Vec::new();
        for (code, p) in codes.into_iter().zip(&sig.params) {
            match code.or_else(|| left_out(p)) {
                Some(code) => all.push(code),
                None => return self.no(offset, format!("calling {what} without {}", p.name)),
            }
        }
        let all = all.join(", ");
        let call = match &receiver {
            Some(o) => format!("{o}.{}().{}({all})", if sig.changes { "change" } else { "get" }, sig.rust),
            None => format!("{}({all})", sig.rust),
        };
        if sig.ret == RType::Unit {
            return Ok(E::atom(format!("{{ {lets}{call}; }}"), Ty::None));
        }
        let result = self.temp("r");
        let Some((made, ty)) = from_rust(&sig.ret, &result) else { return self.no(offset, format!("what {what} gives back")) };
        Ok(E::atom(format!("{{ {lets}let {result} = {call}; {made} }}"), ty))
    }

    pub fn layer_call(&mut self, path: &str, args: Vec<Arg>, offset: u32) -> R<E> {
        let layer = self.stand_in(offset)?;
        let sig = layer.inside(path).and_then(|p| layer.functions.get(p));
        let Some(sig) = sig else { return self.no(offset, format!("{path}, which the stand-in library does not have")) };
        self.layer_invoke(sig, None, args, path, offset)
    }

    pub fn layer_value(&mut self, path: &str) -> Option<R<E>> {
        let layer = self.layer.clone()?;
        let (rust, ty) = layer.constants.get(layer.inside(path)?)?;
        let (code, ty) = from_rust(ty, rust)?;
        Some(Ok(E::atom(code, ty)))
    }

    pub fn layer_method(&mut self, obj: E, path: &str, name: &str, args: Vec<Arg>, offset: u32) -> R<E> {
        let layer = self.stand_in(offset)?;
        let what = format!("{}.{name}", short(path));
        let Some(sig) = Self::shape(&layer, path, offset)?.methods.get(name) else {
            return self.no(offset, format!("{what}, which the stand-in library does not have"));
        };
        self.layer_invoke(sig, Some(obj), args, &what, offset)
    }

    pub fn layer_field(&mut self, obj: E, path: &str, name: &str, offset: u32) -> R<E> {
        let layer = self.stand_in(offset)?;
        let Some((rust, ty)) = Self::shape(&layer, path, offset)?.fields.get(name) else {
            return self.no(offset, format!("{}.{name}, which the stand-in library does not have", short(path)));
        };
        let (o, r) = (self.temp("o"), self.temp("r"));
        let copy = matches!(ty, RType::Int(_) | RType::Float(_) | RType::Bool);
        let read = format!("{o}.get().{rust}{}", if copy { "" } else { ".clone()" });
        let Some((made, ty)) = from_rust(ty, &r) else { return self.no(offset, format!("reading {name}")) };
        Ok(E::atom(format!("{{ let {o} = {}; let {r} = {read}; {made} }}", obj.own()), ty))
    }

    pub fn layer_set(&mut self, obj: E, path: &str, name: &str, value: E, offset: u32) -> R<String> {
        let layer = self.stand_in(offset)?;
        let Some((rust, want)) = Self::shape(&layer, path, offset)?.fields.get(name) else {
            return self.no(offset, format!("setting {}.{name}", short(path)));
        };
        let (o, v) = (self.temp("o"), self.temp("v"));
        let Some(code) = self.to_rust(&layer, &v, &value.ty, want)? else { return self.no(offset, format!("this value for {name}")) };
        Ok(format!("{{ let {o} = {}; let {v} = {}; let new = {code}; {o}.change().{rust} = new; }}", obj.own(), typed(&value)))
    }

    pub fn layer_index(&mut self, obj: E, path: String, index: E, offset: u32) -> R<E> {
        let layer = self.stand_in(offset)?;
        let Some((key, out)) = &Self::shape(&layer, &path, offset)?.index else {
            return self.no(offset, format!("indexing {}", short(&path)));
        };
        let (o, k, r) = (self.temp("o"), self.temp("k"), self.temp("r"));
        let Some(code) = self.to_rust(&layer, &k, &index.ty, key)? else { return self.no(offset, "this index") };
        let out = if let RType::Ref(inner) = out { inner } else { out };
        let Some((made, ty)) = from_rust(out, &r) else { return self.no(offset, "what indexing gives back") };
        Ok(E::atom(format!("{{ let {o} = {}; let {k} = {}; let {r} = {o}.get()[{code}].clone(); {made} }}", obj.own(), typed(&index)), ty))
    }

    pub fn layer_iter(&mut self, e: E, path: &str, offset: u32) -> R<(String, Ty)> {
        let layer = self.stand_in(offset)?;
        let shape = Self::shape(&layer, path, offset)?;
        let mut parts = Vec::new();
        for name in &shape.iter {
            let found = shape.fields.get(name).and_then(|(rust, ty)| from_rust(ty, &format!("v.{rust}")));
            let Some(found) = found else { return self.no(offset, format!("looping over {}", short(path))) };
            parts.push(found);
        }
        let Some((_, ty)) = parts.first().cloned() else { return self.no(offset, format!("looping over {}", short(path))) };
        if parts.iter().any(|(_, t)| *t != ty) {
            return self.no(offset, format!("looping over {}", short(path)));
        }
        let codes: Vec<String> = parts.into_iter().map(|(c, _)| c).collect();
        let (o, r) = (self.temp("o"), self.temp("r"));
        let code = format!("{{ let {o} = {}; let {r} = {{ let v = {o}.get(); [{}] }}; {r}.into_iter() }}", e.own(), codes.join(", "));
        Ok((code, ty))
    }

    pub fn layer_number(&mut self, _e: E, _rust: &str, _ty: Ty, offset: u32) -> R<E> {
        self.no(offset, "a number made from a library object")
    }

    pub fn layer_op(&mut self, op: &str, l: E, r: E, offset: u32) -> R<E> {
        let layer = self.stand_in(offset)?;
        match (self.full(&l.ty), self.full(&r.ty)) {
            (Ty::Ext(a), Ty::Ext(b)) if a == b && Self::shape(&layer, &a, offset)?.operators.contains(op) => {
                let code = format!("py::Handle::new({}.get().clone() {op} {}.get().clone(), {:?})", l.head(), r.head(), short(&a));
                Ok(E::atom(code, Ty::Ext(a)))
            }
            (a, b) if a == Ty::Unknown || b == Ty::Unknown => Ok(E::unknown()),
            _ => self.no(offset, format!("the operator {op} on a library value")),
        }
    }

    /// `==` between two values of the stand-in that compare by content
    pub fn layer_equal(&self, l: &E, r: &E) -> Option<String> {
        match (self.full(&l.ty), self.full(&r.ty)) {
            (Ty::Ext(a), Ty::Ext(b)) if a == b && self.layer.as_ref()?.structs.get(&a)?.compare => {
                Some(format!("*{}.get() == *{}.get()", l.head(), r.head()))
            }
            _ => None,
        }
    }
}
