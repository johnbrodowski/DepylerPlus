//! Python's built-in functions, and everything that can be looped over
use super::call::{Arg, ArgValue};
use super::expr::{typed, typed_ref};
use super::*;

/// The arguments of a built-in: positional ones, then named ones
pub struct Given {
    pub at: Vec<Arg>,
    pub named: Vec<Arg>,
    pub offset: u32,
}
impl Given {
    pub fn new(args: Vec<Arg>, offset: u32) -> Given {
        let (named, at) = args.into_iter().partition(|a: &Arg| a.name.is_some() || a.spread);
        Given { at, named, offset }
    }
    pub fn named(&self, name: &str) -> Option<&Arg> {
        self.named.iter().find(|a| a.name.as_deref() == Some(name))
    }
    pub fn get(&self, i: usize, name: &str) -> Option<&Arg> {
        self.at.get(i).or_else(|| self.named(name))
    }
    pub fn need(&self, i: usize) -> R<&Arg> {
        self.at.get(i).map_or_else(|| no(self.offset, "a call without enough arguments"), Ok)
    }
}

impl Gen {
    // ------------------------------------------------------- iterating ----

    /// Rust code that walks over a value, and the type of each item
    pub fn iter(&mut self, e: X) -> R<(String, Ty)> {
        let lazy = std::mem::take(&mut self.header);
        if lazy {
            if let Some(made) = self.walk_view(e)? {
                return Ok(made);
            }
        }
        if let Expr::Call(c) = e {
            // a loop takes `map` and `filter` one value at a time
            if let Some(path) = self.path(&c.func).filter(|p| !(lazy && matches!(p.as_str(), "map" | "filter"))) {
                self.header = lazy && matches!(path.as_str(), "enumerate" | "zip" | "itertools.chain");
                let made = self.iter_builtin(&path, Given::new(call::args_of(c), at(e)));
                self.header = false;
                if let Some(made) = made? {
                    return Ok(made);
                }
            }
        }
        if let Expr::Tuple(t) = e {
            let part = self.t.site(e as *const Expr as usize, 9);
            let items = self.sequence(&t.elts, &part)?;
            return Ok((format!("{items}.into_iter()"), self.t.see(&part)));
        }
        // taken in full here and now, a generator expression is just a list
        self.drain = !lazy && matches!(e, Expr::GeneratorExp(_));
        let made = self.environ_read(e).map_or_else(|| self.value(e), Ok);
        self.drain = false;
        let made = made?;
        self.header = lazy;
        self.iter_of(made, at(e))
    }
    /// `d.items()` and the like in a loop: walked live, as Python's views are
    fn walk_view(&mut self, e: X) -> R<Option<(String, Ty)>> {
        let Expr::Call(c) = e else { return Ok(None) };
        let Expr::Attribute(a) = &*c.func else { return Ok(None) };
        let view = a.attr.as_str();
        if !matches!(view, "items" | "keys" | "values") || !c.args.is_empty() || !c.keywords.is_empty() || self.path(&c.func).is_some() {
            return Ok(None);
        }
        let obj = self.value(&a.value)?;
        let Ty::Dict(k, v) = self.t.see(&obj.ty) else { return Ok(None) };
        self.walks = true;
        let (k, v) = (self.t.see(&k), self.t.see(&v));
        let (method, item) = match view {
            "items" => ("walk_items", Ty::Tuple(vec![k, v])),
            "keys" => ("walk", k),
            _ => ("walk_values", v),
        };
        Ok(Some((format!("{}.{method}()", obj.head()), item)))
    }

    pub fn iter_arg(&mut self, a: &Arg) -> R<(String, Ty)> {
        match &a.value {
            ArgValue::Written(e) => self.iter(e),
            ArgValue::Done(e) => self.iter_of(e.clone(), 0),
        }
    }

    pub fn iter_of(&mut self, e: E, offset: u32) -> R<(String, Ty)> {
        let lazy = std::mem::take(&mut self.header);
        let e = self.as_sequence(e);
        Ok(match self.t.see(&e.ty) {
            Ty::Unknown => ("std::iter::empty::<()>()".to_string(), Ty::Unknown),
            Ty::Set(t) | Ty::Dict(t, _) if lazy => {
                self.walks = true;
                (format!("{}.walk()", e.head()), self.t.see(&t))
            }
            Ty::List(t) | Ty::Set(t) | Ty::Deque(t) | Ty::VTuple(t) => (format!("{}.iter()", e.head()), self.t.see(&t)),
            Ty::Dict(k, _) => (format!("{}.iter()", e.head()), self.t.see(&k)),
            Ty::Iter(t) if lazy => (e.own(), self.t.see(&t)),
            Ty::Iter(t) => (format!("{}.into_iter()", self.up(&format!("{}.rest()", e.head()))), self.t.see(&t)),
            Ty::Str => (format!("{}.iter()", e.head()), Ty::Str),
            Ty::Bytes => (format!("{}.iter()", e.head()), Ty::Int),
            Ty::Tuple(items) => {
                let one = items.iter().fold(Ty::Unknown, |t, x| self.t.join(&t, x));
                let whole = self.coerce(e, &Ty::VTuple(Box::new(one.clone())))?;
                (format!("{}.iter()", whole.head()), one)
            }
            Ty::Any if lazy => {
                self.walks = true;
                (self.up(&format!("{}.lazy()", e.head())), Ty::Any)
            }
            Ty::Any => (self.up(&format!("{}.iter()", e.head())), Ty::Any),
            Ty::Opt(inner) => {
                let some = self.up(&format!("py::some({})", e.own()));
                self.header = lazy;
                return self.iter_of(E::atom(some, *inner), offset);
            }
            Ty::Native("web headers") => (format!("{}.keys().iter()", e.head()), Ty::Str),
            Ty::Native("file" | "binary file" | "sqlite cursor" | "web response") => {
                self.header = lazy;
                self.walks |= lazy;
                let lines = self.lines_of(&e);
                return self.iter_of(lines, offset);
            }
            Ty::Type(c) if self.class(c).is_enum => (format!("{}::all().into_iter()", self.rust(&Ty::Class(c))), Ty::Class(c)),
            Ty::Class(c) if self.method(c, "__iter__").is_some() => {
                let id = self.method(c, "__iter__").unwrap_or(0);
                let made = self.call_method(e, c, "__iter__", id, Vec::new(), offset)?;
                self.header = lazy;
                return self.iter_of(made, offset);
            }
            Ty::Class(c) if self.class(c).builtin_base.is_some() => {
                let base = self.class(c).builtin_base.clone().unwrap_or_default();
                match base.as_str() {
                    "str" => (format!("{}.__inner().get().iter()", e.head()), Ty::Str),
                    "dict" => (format!("{}.__inner().iter()", e.head()), Ty::Any),
                    "list" => (format!("{}.__inner().iter()", e.head()), Ty::Any),
                    _ => return self.no(offset, format!("looping over {}", self.class(c).name)),
                }
            }
            Ty::Ext(path) => return self.layer_iter(e, &path, offset),
            Ty::None => {
                let stop = self.throw("py::Exc::new(\"TypeError\", \"'NoneType' object is not iterable\")");
                (format!("{{ {}; if true {{ {stop} }} std::iter::empty::<py::Value>() }}", e.own()), Ty::Any)
            }
            other => return self.no(offset, format!("looping over {}", self.show(&other))),
        })
    }

    /// What `a, b = value` takes from: no more than it needs of an iterator
    pub(super) fn unpack_from(&mut self, value: E, offset: u32) -> R<(String, Ty)> {
        match self.t.see(&value.ty) {
            Ty::Any => return Ok((self.up(&format!("{}.unpacked()", value.head())), Ty::Any)),
            Ty::Iter(_) | Ty::Class(_) | Ty::Native("file" | "binary file" | "sqlite cursor" | "web response") => self.header = true,
            _ => {}
        }
        self.iter_of(value, offset)
    }

    /// The lines of a file or rows of a cursor, each read when it is asked for
    fn lines_of(&self, file: &E) -> E {
        if self.full(&file.ty) == super::sqlite::CURSOR {
            return E::atom(format!("{}.rows()", file.head()), Ty::Iter(Box::new(Ty::Any)));
        }
        if self.full(&file.ty) == super::web::RESPONSE {
            return E::atom(format!("{}.lines()", file.head()), Ty::Iter(Box::new(Ty::Bytes)));
        }
        let (method, line) = if self.full(&file.ty) == Ty::Native("file") { ("lines", Ty::Str) } else { ("lines_bytes", Ty::Bytes) };
        E::atom(format!("{}.{method}()", file.head()), Ty::Iter(Box::new(line)))
    }

    /// Change each item to another type
    pub fn convert_items(&mut self, code: String, from: &Ty, slot: &Ty) -> R<String> {
        if matches!(slot, Ty::Var(_)) {
            self.t.merge(slot, from);
        }
        if self.full(from) == self.full(slot) || self.rust(from) == self.rust(slot) {
            self.t.flow(from, slot);
            return Ok(code);
        }
        let (v, out) = (self.temp("v"), self.temp("out"));
        let item = self.coerce(E::atom(v.clone(), from.clone()), slot)?;
        let ty = self.rust(slot);
        Ok(format!("{{ let mut {out} = Vec::<{ty}>::new(); for {v} in {code} {{ {out}.push({}); }} {out}.into_iter() }}", item.own()))
    }
    pub fn iter_as(&mut self, e: X, slot: &Ty) -> R<String> {
        self.iter_arg_as(&Arg { value: ArgValue::Written(e), star: false, name: None, spread: false }, slot)
    }
    pub fn iter_arg_as(&mut self, a: &Arg, slot: &Ty) -> R<String> {
        let shown = a.written().filter(|e| matches!(e, Expr::List(_) | Expr::ListComp(_)));
        let (code, ty) = match shown {
            Some(e) => {
                let made = self.expr(e, &list(slot.clone()))?;
                self.iter_of(made, at(e))?
            }
            None => self.iter_arg(a)?,
        };
        self.convert_items(code, &ty, slot)
    }

    /// Built-ins that give something to loop over
    fn iter_builtin(&mut self, path: &str, g: Given) -> R<Option<(String, Ty)>> {
        let known = ["range", "enumerate", "zip", "reversed", "map", "filter"].contains(&path) || path.starts_with("itertools.");
        if known && g.at.iter().any(|a| a.star) {
            return self.no(g.offset, format!("* in {path}()"));
        }
        Ok(Some(match path {
            "range" => {
                let ints = g.at.iter().map(|a| Ok(self.arg_as(a, &Ty::Int)?)).collect::<R<Vec<E>>>()?;
                let code = match ints.as_slice() {
                    [stop] => format!("(0..{})", stop.head()),
                    [start, stop] => format!("({}..{})", start.head(), stop.head()),
                    [start, stop, step] => self.up(&format!("py::range({}, {}, {})", start.own(), stop.own(), step.own())),
                    _ => return self.no(g.offset, "range with these arguments"),
                };
                (code, Ty::Int)
            }
            "enumerate" => {
                let (items, ty) = self.iter_arg(g.need(0)?)?;
                self.header = false;
                let start = match g.get(1, "start") {
                    Some(a) => self.arg_as(a, &Ty::Int)?.head(),
                    None => "0".to_string(),
                };
                let made = if start == "0" {
                    format!("{items}.enumerate().map(move |(i, x)| (i as i64, x))")
                } else {
                    // worked out before the first step, where it may also fail
                    format!("{items}.enumerate().zip(std::iter::repeat({start})).map(move |((i, x), s)| (i as i64 + s, x))")
                };
                (made, Ty::Tuple(vec![Ty::Int, ty]))
            }
            "zip" => {
                let lazy = std::mem::take(&mut self.header);
                let parts = g
                    .at
                    .iter()
                    .map(|a| {
                        self.header = lazy;
                        self.iter_arg(a)
                    })
                    .collect::<R<Vec<_>>>()?;
                let ty = Ty::Tuple(parts.iter().map(|(_, t)| t.clone()).collect());
                match parts.as_slice() {
                    [(a, _), (b, _)] => (format!("{a}.zip({b})"), ty),
                    [(a, _), (b, _), (c, _)] => (format!("{a}.zip({b}).zip({c}).map(|((a, b), c)| (a, b, c))"), ty),
                    _ => return self.no(g.offset, "zip with this many arguments"),
                }
            }
            "reversed" => {
                let (items, ty) = self.iter_arg(g.need(0)?)?;
                (format!("{items}.collect::<Vec<_>>().into_iter().rev()"), ty)
            }
            "map" => {
                let parts = g.at[1..].iter().map(|a| self.iter_arg(a)).collect::<R<Vec<_>>>()?;
                let types: Vec<Ty> = parts.iter().map(|(_, t)| t.clone()).collect();
                let (first, function) = self.once(g.need(0)?, &types)?;
                let (f, ret) = self.inline(&function, &types, &Ty::Unknown)?;
                let x = self.temp("x");
                let (items, args) = match parts.as_slice() {
                    [(a, _)] => (a.clone(), x.clone()),
                    [(a, _), (b, _)] => (format!("{a}.zip({b})"), format!("{x}.0, {x}.1")),
                    _ => return self.no(g.offset, "map with this many arguments"),
                };
                let ty = self.rust(&ret);
                let all = self.up(&format!("{items}.map(|{x}| ({f})({args})).collect::<py::Res<Vec<{ty}>>>()"));
                (if first.is_empty() { format!("{all}.into_iter()") } else { format!("{{ {first}{all}.into_iter() }}") }, ret)
            }
            "filter" => {
                let (items, ty) = self.iter_arg(g.need(1)?)?;
                let (out, x) = (self.temp("out"), self.temp("x"));
                let mut first = String::new();
                let test = if g.need(0)?.written().is_some_and(is_none) {
                    self.truth(&E::place(x.clone(), ty.clone()))
                } else {
                    let (made_once, function) = self.once(g.need(0)?, std::slice::from_ref(&ty))?;
                    first = made_once;
                    let (f, ret) = self.inline(&function, &[ty.clone()], &Ty::Unknown)?;
                    let kept = self.up(&format!("({f})({x}.clone())"));
                    self.truth(&E::atom(kept, ret))
                };
                let item = self.rust(&ty);
                (format!("{{ {first}let mut {out} = Vec::<{item}>::new(); for {x} in {items} {{ if {test} {{ {out}.push({x}); }} }} {out}.into_iter() }}"), ty)
            }
            "itertools.islice" => {
                // only as much is taken as is asked for
                self.header = true;
                let (items, ty) = self.iter_arg(g.need(0)?)?;
                let mut bounds = Vec::new();
                for a in &g.at[1..] {
                    bounds.push(match a.written() {
                        Some(e) if is_none(e) => None,
                        _ => Some(self.arg_as(a, &Ty::Int)?.own()),
                    });
                }
                let (start, stop, step) = match bounds.as_slice() {
                    [stop] => (None, stop.clone(), None),
                    [start, stop] => (start.clone(), stop.clone(), None),
                    [start, stop, step] => (start.clone(), stop.clone(), step.clone()),
                    _ => return self.no(g.offset, "islice with these arguments"),
                };
                let start = start.unwrap_or("0".to_string());
                let stop = stop.map_or("None".to_string(), |s| format!("Some({s})"));
                let step = step.unwrap_or("1".to_string());
                (self.up(&format!("py::islice({items}, {start}, {stop}, {step})")), ty)
            }
            "itertools.chain" => {
                let lazy = std::mem::take(&mut self.header);
                let part = self.t.site(g.at.first().and_then(Arg::written).map_or(0, |e| e as *const Expr as usize), 11);
                let mut parts = Vec::new();
                for a in g.at {
                    self.header = lazy;
                    parts.push(self.iter_arg_as(&a, &part)?);
                }
                let Some((first, rest)) = parts.split_first() else { return self.no(g.offset, "chain of nothing") };
                (rest.iter().fold(first.clone(), |all, one| format!("{all}.chain({one})")), self.t.see(&part))
            }
            "itertools.count" => {
                let start = match g.get(0, "start") {
                    Some(a) => self.arg_as(a, &Ty::Int)?.own(),
                    None => "0i64".to_string(),
                };
                let step = match g.get(1, "step") {
                    Some(a) => self.arg_as(a, &Ty::Int)?.own(),
                    None => "1i64".to_string(),
                };
                (format!("std::iter::successors(Some({start}), move |x| x.checked_add({step}))"), Ty::Int)
            }
            _ => return Ok(None),
        }))
    }

    /// `map(...)` and `filter(...)` kept as values: nothing runs until asked
    pub fn lazy_call(&mut self, path: &str, g: Given, names: &[String]) -> R<E> {
        let mut sources = Vec::new();
        for a in if path == "map" { &g.at[1..] } else { &g.at[1.min(g.at.len())..] } {
            self.header = true;
            sources.push(self.iter_arg(a)?);
        }
        let src = self.temp("src");
        let types: Vec<Ty> = sources.iter().map(|(_, t)| t.clone()).collect();
        let (items, args) = match sources.as_slice() {
            [(a, _)] => (a.clone(), "x".to_string()),
            [(a, _), (b, _)] if path == "map" => (format!("{a}.zip({b})"), "x.0, x.1".to_string()),
            _ => return self.no(g.offset, format!("{path} with this many arguments")),
        };
        let (made_once, function) = self.once(g.need(0)?, &types)?;
        let test = &function;
        // a lambda's defaults are worked out now, not when it is first called
        let kept = self.default_lets(test, types.len())?;
        let setup = format!("{made_once}let mut {src} = {items}; {kept}");
        let f = self.temp("f");
        self.lazy(false, setup, names, |g, _| {
            let (first, step, item) = if path == "map" {
                let (made, ret) = g.inline_keeping(test, &types, &Ty::Unknown, "")?;
                let call = g.up(&format!("{f}({args})"));
                (format!("let {f} = {made};\n"), format!("if let Some(x) = {src}.next() {{ return Ok(Some({call})); }}"), ret)
            } else if test.written().is_some_and(is_none) {
                let keep = g.truth(&E::place("x", types[0].clone()));
                (String::new(), format!("while let Some(x) = {src}.next() {{ if {keep} {{ return Ok(Some(x)); }} }}"), types[0].clone())
            } else {
                let (made, ret) = g.inline_keeping(test, &types, &Ty::Unknown, "")?;
                let call = g.up(&format!("{f}(x.clone())"));
                let keep = g.truth(&E::atom(call, ret));
                (format!("let {f} = {made};\n"), format!("while let Some(x) = {src}.next() {{ if {keep} {{ return Ok(Some(x)); }} }}"), types[0].clone())
            };
            let check = g.check_generator();
            Ok((format!("{first}{step}{check}"), item))
        })
    }

    /// `zip(...)`, `enumerate(...)` and the like kept as values
    pub fn lazy_iter(&mut self, whole: X) -> R<E> {
        self.header = true;
        let (items, ty) = self.iter(whole)?;
        let src = self.temp("src");
        let setup = format!("let mut {src} = {items}; ");
        self.lazy(false, setup, &[], |g, _| {
            let check = g.check_generator();
            Ok((format!("if let Some(x) = {src}.next() {{ return Ok(Some(x)); }}{check}"), ty))
        })
    }

    /// The function given to `map` or `filter`, made first if a call makes it
    fn once(&mut self, a: &Arg, params: &[Ty]) -> R<(String, Arg)> {
        Ok(match self.made_function(a, params)? {
            Some((first, f)) => (first, Arg::done(f)),
            None => (String::new(), a.clone()),
        })
    }

    // ------------------------------------------------------- functions ----

    /// `any(...)`, `all(...)` and `next(...)` stop at the first hit
    fn first_hit(&mut self, a: &Arg, stop_when: bool) -> R<Option<String>> {
        let Some(Expr::GeneratorExp(x)) = a.written() else { return Ok(None) };
        let (hit, label) = (self.temp("hit"), self.temp("scan"));
        let body = self.loops(&x.generators, &label, &mut |g| {
            let test = g.cond(&x.elt)?;
            let test = if stop_when { test } else { expr::negate(&test) };
            Ok(format!("if {test} {{ {hit} = {stop_when}; break '{label}; }}"))
        })?;
        Ok(Some(format!("{{ let mut {hit} = {}; {body} {hit} }}", !stop_when)))
    }

    /// `iter(function, last)`: what the function gives, until it gives `last`
    fn iter_until(&mut self, g: Given, whole: X) -> R<E> {
        let names = crate::model::names_in(whole);
        let (made_once, function) = self.once(g.need(0)?, &[])?;
        let kept = self.default_lets(&function, 0)?;
        let last = self.arg(g.need(1)?, &Ty::Unknown)?;
        let (f, stop, done) = (self.temp("f"), self.temp("last"), self.temp("done"));
        let setup = format!("{made_once}{kept}let {stop} = {}; let mut {done} = false; ", typed(&last));
        let last = E::place(stop, last.ty);
        self.lazy(false, setup, &names, |g, _| {
            let (made, ret) = g.inline_keeping(&function, &[], &Ty::Unknown, "")?;
            let made_here = g.up("made");
            let call = format!("match {f}() {{ Err(e) if e.is(\"StopIteration\") => {{ {done} = true; return Ok(None); }}, made => {made_here} }}");
            let ends = g.equal(E::place("x", ret.clone()), last)?;
            let check = g.check_generator();
            Ok((format!("if {done} {{ return Ok(None); }}\nlet mut {f} = {made};\nlet x = {call};{check}\nif !({ends}) {{ return Ok(Some(x)); }}\n{done} = true;"), ret))
        })
    }

    /// `iter(x)`: reads `x` as it is asked, and an iterator is its own
    fn iter_made(&mut self, g: Given) -> R<E> {
        let made = self.arg(g.need(0)?, &Ty::Unknown)?;
        if self.t.see(&made.ty) == Ty::Any {
            let code = self.up(&format!("{}.walker()", made.head()));
            return Ok(E::atom(code, Ty::Iter(Box::new(Ty::Any))));
        }
        self.header = true;
        let (items, ty) = self.iter_of(made, g.offset)?;
        Ok(E::atom(format!("py::Iter::over({items})"), Ty::Iter(Box::new(ty))))
    }

    fn next(&mut self, g: Given) -> R<E> {
        let (code, ty) = match g.need(0)?.written() {
            Some(Expr::GeneratorExp(x)) => {
                let (hit, label) = (self.temp("hit"), self.temp("scan"));
                let mut ty = Ty::Unknown;
                let body = self.loops(&x.generators, &label, &mut |g| {
                    let made = g.value(&x.elt)?;
                    ty = made.ty.clone();
                    Ok(format!("{hit} = Some({}); break '{label};", typed(&made)))
                })?;
                (format!("{{ let mut {hit}: Option<{}> = None; {body} {hit} }}", self.rust(&ty)), ty)
            }
            _ => {
                let mut made = self.arg(g.need(0)?, &Ty::Unknown)?;
                if matches!(self.full(&made.ty), Ty::Native("file" | "binary file" | "sqlite cursor" | "web response")) {
                    made = self.lines_of(&made);
                    made.code = made.code.replace(".lines_bytes()", ".more_bytes()");
                }
                match self.t.see(&made.ty) {
                    Ty::Unknown => return Ok(E::unknown()),
                    Ty::Any => made = E::atom(self.up(&format!("{}.stepped()", made.head())), Ty::Iter(Box::new(Ty::Any))),
                    _ => {}
                }
                let Ty::Iter(t) = self.t.see(&made.ty) else { return self.no(g.offset, "next() on this") };
                (self.up(&format!("{}.step()", made.head())), self.t.see(&t))
            }
        };
        match g.at.get(1) {
            None => Ok(E::atom(self.up(&format!("py::next({code})")), ty)),
            Some(d) => {
                let other = self.arg(d, &ty)?;
                self.or_else(code, &ty, other)
            }
        }
    }

    /// An `Option` from the support code, with Python's fallback value
    pub fn or_else(&mut self, code: String, ty: &Ty, other: E) -> R<E> {
        if other.ty == Ty::None && !matches!(self.t.see(ty), Ty::Any | Ty::Opt(_)) {
            return Ok(E::atom(code, Ty::Opt(Box::new(ty.clone()))));
        }
        let all = self.t.join(ty, &other.ty);
        let v = self.temp("v");
        let (some, other) = (self.coerce(E::atom(v.clone(), ty.clone()), &all)?, self.coerce(other, &all)?);
        Ok(E::atom(format!("match {code} {{ Some({v}) => {}, None => {} }}", some.own(), typed(&other)), all))
    }

    fn print(&mut self, g: Given) -> R<E> {
        let text = |gen: &mut Gen, a: &Arg| -> R<String> {
            let made = gen.arg(a, &Ty::Str)?;
            gen.display(made)
        };
        for a in [g.named("sep"), g.named("end")].into_iter().flatten() {
            let made = self.arg(a, &Ty::Str)?;
            if self.full(&made.ty) == Ty::Bytes {
                return self.no(g.offset, "bytes as sep or end of print");
            }
        }
        let sep = g.named("sep").map(|a| text(self, a)).transpose()?.unwrap_or("\" \"".to_string());
        let end = g.named("end").map(|a| text(self, a)).transpose()?.unwrap_or("\"\\n\"".to_string());
        let literal = |code: &str| code.strip_prefix('"').and_then(|c| c.strip_suffix('"')).map(|c| c.replace('{', "{{").replace('}', "}}"));
        let mut args = Vec::new();
        let mut pattern = String::new();
        // Python works out every value before it writes any of them down, so
        // one that a later argument changes is shown as changed
        let live = |a: &Arg| !matches!(a.written(), Some(Expr::Constant(_)));
        let hold = g.at.iter().all(|a| !a.star)
            && g.at.iter().enumerate().any(|(i, a)| a.written().is_some_and(may_change) && g.at[..i].iter().any(live));
        let mut held = String::new();
        for (i, a) in g.at.iter().enumerate() {
            if i > 0 {
                match literal(&sep) {
                    Some(sep) => pattern.push_str(&sep),
                    None => {
                        pattern.push_str("{}");
                        args.push(sep.clone());
                    }
                }
            }
            let code = if a.star {
                let (items, ty) = self.iter_arg(a)?;
                let one = self.to_text(E::place("x", ty))?;
                let sep = if sep.starts_with('"') { format!("py::s({sep})") } else { sep.clone() };
                format!("{sep}.join({items}.map(|x| {}))", one.own())
            } else if hold {
                let made = self.arg(a, &Ty::Str)?;
                let made = self.some_value(made);
                let name = self.temp("p");
                held.push_str(&format!("let {name} = {}; ", typed(&made)));
                self.display(E::place(name, made.ty))?
            } else {
                text(self, a)?
            };
            match literal(&code).filter(|_| code.starts_with('"')) {
                Some(code) => pattern.push_str(&code),
                None => {
                    pattern.push_str("{}");
                    args.push(code);
                }
            }
        }
        match literal(&end) {
            Some(end) => pattern.push_str(&end),
            None => {
                pattern.push_str("{}");
                args.push(end);
            }
        }
        let args: String = args.iter().map(|a| format!(", {a}")).collect();
        let whole = format!("&format!(\"{pattern}\"{args})");
        let code = match g.named("file").and_then(Arg::written).and_then(|e| self.path(e)).as_deref() {
            Some("sys.stderr") => format!("py::print_err({whole})"),
            Some("sys.stdout") => format!("py::print({whole})"),
            _ => match g.named("file") {
                Some(f) => {
                    let file = self.arg_as(f, &Ty::Native("file"))?;
                    format!("drop({})", self.up(&format!("{}.write({whole})", file.head())))
                }
                None => format!("py::print({whole})"),
            },
        };
        let code = if held.is_empty() { code } else { format!("{{ {held}{code} }}") };
        Ok(E::atom(code, Ty::None))
    }

    fn extreme(&mut self, name: &str, g: Given, want: &Ty) -> R<E> {
        let star = g.at.iter().any(|a| a.star);
        if g.at.len() > 1 && g.named("key").is_none() && !star {
            let items = g.at.iter().map(|a| self.arg(a, want)).collect::<R<Vec<E>>>()?;
            let items = items.into_iter().map(|e| self.unopt(e)).collect::<Vec<E>>();
            let ty = items.iter().fold(Ty::Unknown, |t, e| self.t.join(&t, &e.ty));
            let items = items.into_iter().map(|e| self.coerce(e, &ty)).collect::<R<Vec<E>>>()?;
            if matches!(self.full(&ty), Ty::Int | Ty::Float) {
                let first = if items[0].kind == Kind::Low || items[0].code.starts_with('-') { format!("({})", typed(&items[0])) } else { typed(&items[0]) };
                return Ok(E::atom(items[1..].iter().fold(first, |all, e| format!("{all}.{name}({})", typed(e))), ty));
            }
            let codes: Vec<String> = items.iter().map(typed).collect();
            return Ok(E::atom(self.up(&format!("py::{name}([{}].into_iter())", codes.join(", "))), ty));
        }
        let (items, ty) = if star {
            let part = self.t.site(g.need(0)?.written().map_or(0, |e| e as *const Expr as usize), 12);
            let all = self.temp("all");
            let mut steps = String::new();
            for a in &g.at {
                if a.star {
                    steps.push_str(&format!("{all}.extend({}); ", self.iter_arg_as(a, &part)?));
                } else {
                    let made = self.arg(a, &Ty::Unknown)?;
                    steps.push_str(&format!("{all}.push({}); ", typed(&self.put_made(made, &part)?)));
                }
            }
            let item = self.rust(&part);
            let several = self.up(&format!("py::several({{ let mut {all} = Vec::<{item}>::new(); {steps}{all} }}, {name:?})"));
            (format!("{several}.into_iter()"), self.t.see(&part))
        } else if g.at.len() > 1 {
            let part = self.t.site(g.need(0)?.written().map_or(0, |e| e as *const Expr as usize), 12);
            let codes = g.at.iter().map(|a| Ok(typed(&{ let m = self.arg(a, &Ty::Unknown)?; self.put_made(m, &part)? }))).collect::<R<Vec<String>>>()?;
            (format!("[{}].into_iter()", codes.join(", ")), self.t.see(&part))
        } else {
            self.iter_arg(g.need(0)?)?
        };
        let default = g.named("default").map(|d| self.arg(d, &ty)).transpose()?;
        let opt = if default.is_some() { "_opt" } else { "" };
        let call = match g.named("key").filter(|k| !k.written().is_some_and(is_none)) {
            Some(k) => {
                let (f, _) = self.inline(k, &[ty.clone()], &Ty::Unknown)?;
                self.up(&format!("py::{name}{opt}_by({items}, {f})"))
            }
            None => self.up(&format!("py::{name}{opt}({items})")),
        };
        match default {
            Some(d) => self.or_else(call, &ty, d),
            None => Ok(E::atom(call, ty)),
        }
    }

    fn sum(&mut self, g: Given) -> R<E> {
        let (mut items, mut ty) = self.iter_arg(g.need(0)?)?;
        if let Ty::Class(c) = self.full(&ty) {
            if self.also_plain(c) {
                items = format!("{items}.map(|x| x.value())");
                ty = self.fact(&(Slot::Attr, c, "value".to_string()));
            }
        }
        let start = g.get(1, "start").map(|a| self.arg(a, &ty)).transpose()?;
        let made = match self.full(&ty) {
            Ty::Unknown => return Ok(E::unknown()),
            Ty::Int => E::atom(format!("py::sum_int({items})"), Ty::Int),
            Ty::Bool => E::atom(format!("py::sum_int({items}.map(|x| x as i64))"), Ty::Int),
            Ty::Float => E::atom(format!("py::sum_float({items})"), Ty::Float),
            Ty::Any => {
                let start = self.coerce(start.unwrap_or(E::atom("0", Ty::Int)), &Ty::Any)?;
                return Ok(E::atom(self.up(&format!("py::sum_value({items}, {})", start.own())), Ty::Any));
            }
            other => {
                let Some(start) = start else { return self.no(g.offset, format!("sum of {}", self.show(&other))) };
                // the full type does not tell a Counter from other dicts
                let (other, start) = match self.t.may_count(&ty) {
                    true => (self.t.see(&ty), self.coerce(start, &ty)?),
                    false => (other, start),
                };
                let (all, x) = (self.temp("all"), self.temp("x"));
                let step = self.binop("+", E::place(all.clone(), other.clone()), E::place(x.clone(), other), g.offset)?;
                return Ok(E::atom(format!("{{ let mut {all} = {}; for {x} in {items} {{ {all} = {}; }} {all} }}", start.own(), step.own()), step.ty));
            }
        };
        match start {
            Some(s) => self.binop("+", s, made, g.offset),
            None => Ok(made),
        }
    }

    pub fn reverse_flag(&mut self, g: &Given) -> R<String> {
        match g.named("reverse") {
            Some(a) => {
                let made = self.arg(a, &Ty::Bool)?;
                Ok(self.truth(&made))
            }
            None => Ok("false".to_string()),
        }
    }

    fn to_int(&mut self, g: Given) -> R<E> {
        let Some(a) = g.at.first() else { return Ok(E::atom("0", Ty::Int)) };
        let e = self.arg(a, &Ty::Unknown)?;
        let e = self.unopt(e);
        let e = self.as_plain(e);
        if g.get(1, "base").is_some() {
            let kind = self.full(&e.ty);
            if kind == Ty::Any {
                let base = self.arg_as(g.get(1, "base").map_or_else(|| g.need(1), Ok)?, &Ty::Int)?.own();
                return Ok(E::atom(self.up(&format!("py::int_with_base({}, {base})", e.by_ref())), Ty::Int));
            }
            if !matches!(kind, Ty::Unknown | Ty::Str | Ty::Bytes) {
                return self.no(g.offset, format!("int() of {} with a base", self.show(&kind)));
            }
        }
        Ok(match self.full(&e.ty) {
            Ty::Unknown => E::unknown(),
            Ty::Int => e,
            Ty::Bool => self.coerce(e, &Ty::Int)?,
            Ty::Float => E::atom(self.up(&format!("py::int_from_float({})", e.code)), Ty::Int),
            ty @ (Ty::Str | Ty::Bytes) => {
                let base = g.get(1, "base").map_or(Ok("10".to_string()), |b| Ok(self.arg_as(b, &Ty::Int)?.own()))?;
                let name = if ty == Ty::Str { "int_from_str" } else { "int_from_bytes" };
                E::atom(self.up(&format!("py::{name}({}, {base})", e.by_ref())), Ty::Int)
            }
            Ty::Any => E::atom(self.up(&format!("py::int_of({})", e.by_ref())), Ty::Int),
            Ty::Ext(_) => self.layer_number(e, "i64", Ty::Int, g.offset)?,
            other => return self.no(g.offset, format!("int() of {}", self.show(&other))),
        })
    }
    fn to_float(&mut self, g: Given) -> R<E> {
        let Some(a) = g.at.first() else { return Ok(E::atom("0.0", Ty::Float)) };
        let e = self.arg(a, &Ty::Unknown)?;
        let e = self.unopt(e);
        let e = self.as_plain(e);
        Ok(match self.full(&e.ty) {
            Ty::Unknown => E::unknown(),
            Ty::Int | Ty::Bool | Ty::Float => self.coerce(e, &Ty::Float)?,
            Ty::Str => E::atom(self.up(&format!("py::float_from_str({})", e.by_ref())), Ty::Float),
            Ty::Bytes => E::atom(self.up(&format!("py::float_from_bytes({})", e.by_ref())), Ty::Float),
            Ty::Any => E::atom(self.up(&format!("py::float_of({})", e.by_ref())), Ty::Float),
            Ty::Ext(_) => self.layer_number(e, "f64", Ty::Float, g.offset)?,
            other => return self.no(g.offset, format!("float() of {}", self.show(&other))),
        })
    }

    /// `list(x)`, `set(x)`, `tuple(x)`
    fn collect(&mut self, name: &str, g: Given, whole: X, want: &Ty) -> R<E> {
        let part = match (self.t.see(want), name) {
            (Ty::List(t), "list") | (Ty::Set(t), "set" | "frozenset") => *t,
            _ => self.t.site(whole as *const Expr as usize, 0),
        };
        let items = match g.at.first() {
            Some(a) => {
                if name == "tuple" {
                    let direct = a.written().is_some_and(|e| matches!(e, Expr::Name(_) | Expr::Attribute(_) | Expr::Tuple(_)));
                    if direct {
                        let made = self.arg(a, &Ty::Unknown)?;
                        if matches!(self.t.see(&made.ty), Ty::Tuple(_) | Ty::VTuple(_)) {
                            return Ok(made);
                        }
                    }
                }
                self.iter_arg_as(a, &part)?
            }
            None => format!("std::iter::empty::<{}>()", self.rust(&part)),
        };
        let part = Box::new(part);
        Ok(match name {
            "list" => E::atom(format!("py::List::collect({items})"), Ty::List(part)),
            "tuple" => E::atom(format!("py::Tup::new({items}.collect())"), Ty::VTuple(part)),
            _ => E::atom(self.gathered("Set", &items, &part), Ty::Set(part)),
        })
    }

    pub fn dict_of(&mut self, g: Given, whole: X, want: &Ty) -> R<E> {
        let site = whole as *const Expr as usize;
        let (k, v) = match self.t.see(want) {
            Ty::Dict(k, v) => (*k, *v),
            _ => (self.t.site(site, 0), self.t.site(site, 1)),
        };
        let ty = dict(k.clone(), v.clone());
        let mut code = match g.at.first() {
            None => format!("py::Dict::<{}, {}>::new(vec![])", self.rust(&k), self.rust(&v)),
            Some(a) => {
                let hint = match a.written() {
                    Some(Expr::Dict(_)) => ty.clone(),
                    _ => Ty::Unknown,
                };
                let made = match a.written().and_then(|e| self.environ_read(e)) {
                    Some(all) => all,
                    None => self.arg(a, &hint)?,
                };
                match self.t.see(&made.ty) {
                    Ty::Any => {
                        let read = self.up(&format!("py::dict_from(&{})", made.own()));
                        self.coerce(E::atom(read, dict(Ty::Any, Ty::Any)), &ty)?.code
                    }
                    Ty::Dict(..) => {
                        let from = made;
                        // a plain dict, also from a defaultdict
                        let copy = E::atom(format!("py::Dict::collect({}.items())", from.head()), self.t.plain(&from.ty));
                        self.coerce(copy, &ty)?.code
                    }
                    Ty::Native("web headers") => {
                        self.coerce(E::atom(format!("{}.as_dict()", made.head()), dict(Ty::Str, Ty::Str)), &ty)?.code
                    }
                    Ty::Unknown => return Ok(E::unknown()),
                    _ => {
                        let pairs = self.entries(a, &k, &v, g.offset)?;
                        self.gathered("Dict", &pairs, &k)
                    }
                }
            }
        };
        if !g.named.is_empty() {
            // a name of its own: the values may use any name the program has
            let built = self.temp("d");
            let mut puts = String::new();
            for a in &g.named {
                let Some(name) = &a.name else { return self.no(g.offset, "** in dict()") };
                self.t.flow(&Ty::Str, &k);
                let made = self.arg(a, &self.t.see(&v))?;
                let key = self.coerce(E::text(name), &k)?;
                puts.push_str(&format!("{built}.put({}, {}); ", key.own(), typed(&self.put_made(made, &v)?)));
            }
            code = format!("{{ let {built} = {code}; {puts}{built} }}");
        }
        Ok(E::atom(code, ty))
    }

    /// What `dict()` is built from: pairs, or lists that must hold two each
    fn entries(&mut self, a: &Arg, k: &Ty, v: &Ty, offset: u32) -> R<String> {
        let slot = Ty::Tuple(vec![k.clone(), v.clone()]);
        // pairs written out as tuples take their types from the dictionary
        let tuples = match a.written() {
            Some(Expr::List(l)) => l.elts.iter().all(|e| matches!(e, Expr::Tuple(_))),
            Some(Expr::ListComp(c)) => matches!(*c.elt, Expr::Tuple(_)),
            _ => false,
        };
        if tuples {
            return self.iter_arg_as(a, &slot);
        }
        let (code, item) = self.iter_arg(a)?;
        let part = match self.t.see(&item) {
            Ty::List(part) | Ty::VTuple(part) => *part,
            Ty::Any => Ty::Any,
            _ => return self.convert_items(code, &item, &slot),
        };
        let (row, at, out) = (self.temp("v"), self.temp("i"), self.temp("out"));
        let (parts, _) = self.iter_of(E::atom(row.clone(), item.clone()), offset)?;
        let (one, two) = (self.temp("k"), self.temp("v"));
        let pair = self.up(&format!("py::pair({parts}, {at})"));
        let key = self.coerce(E::atom(one.clone(), part.clone()), k)?;
        let value = self.coerce(E::atom(two.clone(), part), v)?;
        let types = format!("({}, {})", self.rust(k), self.rust(v));
        Ok(format!(
            "{{ let mut {out} = Vec::<{types}>::new(); for ({at}, {row}) in {code}.enumerate() {{ let ({one}, {two}) = {pair}; {out}.push(({}, {})); }} {out}.into_iter() }}",
            key.own(),
            value.own()
        ))
    }

    /// The field a `getattr`-style call names
    /// The library's module and the name `getattr(os, "name")` asks it for
    fn module_attribute(&self, g: &Given) -> Option<(String, String)> {
        let module = self.path(g.at.first()?.written()?).filter(|p| matches!(p.as_str(), "sys" | "os" | "time" | "string" | "datetime"))?;
        Some((module, g.at.get(1)?.written().and_then(text)?.to_string()))
    }

    fn named_field(&mut self, g: &Given) -> R<(E, usize, String)> {
        let obj = self.arg(g.need(0)?, &Ty::Unknown)?;
        let name = g.need(1)?.written().and_then(text).unwrap_or("").to_string();
        match self.t.see(&obj.ty) {
            Ty::Class(c) if !name.is_empty() => match self.field(c, &name) {
                Some(owner) => {
                    if self.late.insert((owner, name.clone())) {
                        self.t.changed = true;
                    }
                    Ok((obj, owner, name))
                }
                None => Ok((obj, usize::MAX, name)),
            },
            Ty::Unknown => Ok((obj, usize::MAX, name)),
            _ => self.no(g.offset, "looking up an attribute by name on this value"),
        }
    }

    fn has_class_value(&self, obj: &E, name: &str) -> bool {
        matches!(self.t.see(&obj.ty), Ty::Class(c) if self.attr_owner(c, name).is_some())
    }

    pub fn builtin(&mut self, name: &str, args: Vec<Arg>, whole: X, want: &Ty) -> R<Option<E>> {
        let g = Given::new(args, at(whole));
        // these take each argument as written, so a list given with `*` would
        // be taken for one value
        let plain = ["len", "str", "repr", "abs", "round", "hash", "sorted", "bool", "float", "int", "type", "id", "chr", "ord", "ascii", "divmod", "pow", "format", "bin", "oct", "hex", "reversed", "callable", "sum", "any", "all", "list", "set", "frozenset", "tuple", "dict", "range", "enumerate", "zip", "map", "filter", "next", "iter"];
        if plain.contains(&name) && g.at.iter().any(|a| a.star) {
            return self.no(g.offset, format!("* in {name}()"));
        }
        let first = |gen: &mut Gen| -> R<E> { gen.arg(g.need(0)?, &Ty::Unknown) };
        Ok(Some(match name {
            "print" => self.print(g)?,
            "len" => {
                let e = first(self)?;
                let e = self.unopt(e);
                let e = self.as_sequence(e);
                match self.t.see(&e.ty) {
                    Ty::Unknown => E::atom("0", Ty::Int),
                    Ty::Tuple(items) => E::atom(items.len().to_string(), Ty::Int),
                    Ty::Any => E::atom(self.up(&format!("{}.length()", e.head())), Ty::Int),
                    Ty::Class(c) => match self.method(c, "__len__") {
                        Some(id) => self.call_method(e, c, "__len__", id, Vec::new(), g.offset)?,
                        None => match self.class(c).builtin_base.as_deref() {
                            Some("str") => E::atom(format!("{}.__inner().get().length()", e.head()), Ty::Int),
                            Some("dict" | "list") => E::atom(format!("{}.__inner().length()", e.head()), Ty::Int),
                            _ => return self.no(g.offset, "len() of this object"),
                        },
                    },
                    Ty::Type(c) => E::atom(format!("({}::all().len() as i64)", self.rust(&Ty::Class(c))), Ty::Int),
                    Ty::Native(kind) if kind.starts_with("sqlite") || matches!(kind, "web request" | "web response" | "web opener") => return self.no(g.offset, format!("len() of {kind}")),
                    _ => E::atom(format!("{}.length()", e.head()), Ty::Int),
                }
            }
            // `str(data, encoding)` decodes
            "str" if g.at.len() > 1 || g.named("encoding").or(g.named("errors")).is_some() => self.str_decoding(&g)?,
            "bytes" => self.bytes_new(&g)?,
            "bytearray" => {
                let made = self.bytes_new(&g)?;
                E::atom(format!("py::ByteArray::new(&{})", made.own()), Ty::Native("bytearray"))
            }
            "str" => match g.at.first() {
                None => E::text(""),
                Some(a) => {
                    let e = self.arg(a, &Ty::Unknown)?;
                    self.to_text(e)?
                }
            },
            "repr" => {
                let e = first(self)?;
                match self.t.see(&e.ty) {
                    Ty::Type(_) => self.class_text(e),
                    _ => E::atom(format!("py::repr({})", typed_ref(&e)), Ty::Str),
                }
            }
            "int" => self.to_int(g)?,
            "float" => self.to_float(g)?,
            "bool" => match g.at.first().and_then(Arg::written) {
                Some(e) => E::low(self.cond(e)?, Ty::Bool),
                None if g.at.is_empty() => E::atom("false", Ty::Bool),
                None => {
                    let e = first(self)?;
                    E::low(self.truth(&e), Ty::Bool)
                }
            },
            "abs" => {
                let e = first(self)?;
                let e = self.as_plain(e);
                match self.full(&e.ty) {
                    Ty::Any => E::atom(self.up(&format!("({}).abs()", typed(&e))), Ty::Any),
                    Ty::Bool => E::atom(format!("({} as i64)", typed(&e)), Ty::Int),
                    Ty::Native("timedelta") => E::atom(self.up(&format!("({}).size()", typed(&e))), e.ty),
                    _ => E::atom(format!("({}).abs()", typed(&e)), e.ty),
                }
            }
            "round" => {
                let e = first(self)?;
                let e = self.as_plain(e);
                match (self.full(&e.ty), g.get(1, "ndigits")) {
                    (Ty::Unknown, _) => e,
                    // an int stays one, which only the running program can tell
                    (Ty::Any, digits) => {
                        let e = self.coerce(e, &Ty::Any)?;
                        match digits {
                            Some(n) => {
                                let n = self.arg_as(n, &Ty::Int)?.own();
                                E::atom(self.up(&format!("py::round_value({}, {n})", e.by_ref())), Ty::Any)
                            }
                            None => E::atom(self.up(&format!("py::round_whole({})", e.by_ref())), Ty::Int),
                        }
                    }
                    (Ty::Float, Some(n)) => E::atom(format!("py::round_to({}, {})", e.code, self.arg_as(n, &Ty::Int)?.own()), Ty::Float),
                    (Ty::Float, None) => E::atom(self.up(&format!("py::round({})", e.code)), Ty::Int),
                    _ => e,
                }
            }
            "min" | "max" => self.extreme(name, g, want)?,
            "sum" => self.sum(g)?,
            "any" | "all" => match self.first_hit(g.need(0)?, name == "any")? {
                Some(code) => E::atom(code, Ty::Bool),
                None => {
                    let (items, ty) = self.iter_arg(g.need(0)?)?;
                    let test = self.truth(&E::place("x", ty));
                    E::atom(format!("{items}.{name}(|x| {test})"), Ty::Bool)
                }
            },
            "sorted" => {
                let (items, ty) = self.iter_arg(g.need(0)?)?;
                let reverse = self.reverse_flag(&g)?;
                let code = match g.named("key").filter(|k| !k.written().is_some_and(is_none)) {
                    Some(k) => {
                        let (f, _) = self.inline(k, &[ty.clone()], &Ty::Unknown)?;
                        self.up(&format!("py::sorted_by({items}, {f}, {reverse})"))
                    }
                    None => self.up(&format!("py::sorted({items}, {reverse})")),
                };
                let part = self.t.site(whole as *const Expr as usize, 0);
                let part = self.t.merge(&part, &ty);
                self.coerce(E::atom(code, list(ty)), &list(part))?
            }
            "list" | "set" | "frozenset" | "tuple" => self.collect(name, g, whole, want)?,
            "dict" => self.dict_of(g, whole, want)?,
            "next" => self.next(g)?,
            "iter" if g.at.len() == 2 => self.iter_until(g, whole)?,
            "iter" => self.iter_made(g)?,
            "isinstance" => {
                let Expr::Call(c) = whole else { return self.no(g.offset, "isinstance here") };
                E::low(self.instance_test(c)?, Ty::Bool)
            }
            "issubclass" => {
                let Expr::Call(c) = whole else { return self.no(g.offset, "issubclass here") };
                E::low(self.subclass_test(c)?, Ty::Bool)
            }
            "hasattr" => {
                let (obj, owner, name) = self.named_field(&g)?;
                if owner == usize::MAX {
                    let known = matches!(self.t.see(&obj.ty), Ty::Class(c) if self.method(c, &name).is_some() || self.attr_owner(c, &name).is_some());
                    return Ok(Some(E::atom(known.to_string(), Ty::Bool)));
                }
                if self.has_class_value(&obj, &name) {
                    E::atom("true", Ty::Bool)
                } else {
                    E::atom(format!("{}.is_set()", self.field_cell(&obj, owner, &name)), Ty::Bool)
                }
            }
            "getattr" if self.module_attribute(&g).is_some() => {
                let (module, name) = self.module_attribute(&g).unwrap_or_default();
                // only a program packed into one file by a tool has these two
                let absent = matches!((module.as_str(), name.as_str()), ("sys", "frozen" | "_MEIPASS"));
                match (self.library_value(&format!("{module}.{name}")).filter(|_| !absent), g.at.get(2)) {
                    (Some(made), _) => made?,
                    (None, Some(d)) if absent => self.arg(d, want)?,
                    _ => return self.no(g.offset, format!("getattr() for {module}.{name}")),
                }
            }
            "getattr" => {
                let (obj, owner, name) = self.named_field(&g)?;
                if owner == usize::MAX {
                    return match g.at.get(2) {
                        Some(d) => Ok(Some(self.arg(d, want)?)),
                        None => self.no(g.offset, format!("the attribute {name}")),
                    };
                }
                let have = self.read_field(&obj, owner, &name)?;
                match g.at.get(2).filter(|_| !self.has_class_value(&obj, &name)) {
                    None => have,
                    Some(d) => {
                        let other = self.arg(d, &have.ty.clone())?;
                        let ty = self.t.join(&have.ty, &other.ty);
                        let (have, other) = (self.coerce(have, &ty)?, self.coerce(other, &ty)?);
                        let set = format!("{}.is_set()", self.field_cell(&obj, owner, &name));
                        E::low(format!("if {set} {{ {} }} else {{ {} }}", have.own(), typed(&other)), ty)
                    }
                }
            }
            "setattr" => {
                let (obj, owner, name) = self.named_field(&g)?;
                if owner == usize::MAX {
                    return self.no(g.offset, format!("setting the attribute {name}"));
                }
                let key = (Slot::Field, owner, name.clone());
                let made = self.arg(g.need(2)?, &self.fact(&key))?;
                let made = self.store(&key, made)?;
                E::atom(format!("{}.set({})", self.field_cell(&obj, owner, &name), typed(&made)), Ty::None)
            }
            "divmod" => {
                let (a, b) = (first(self)?, self.arg(g.need(1)?, &Ty::Unknown)?);
                let (x, y) = (self.temp("v"), self.temp("v"));
                let (l, r) = (E::place(x.clone(), a.ty.clone()), E::place(y.clone(), b.ty.clone()));
                let (q, m) = (self.binop("//", l.clone(), r.clone(), g.offset)?, self.binop("%", l, r, g.offset)?);
                let pair = self.make_tuple(&[q, m]);
                E::atom(format!("{{ let ({x}, {y}) = ({}, {}); {} }}", typed(&a), typed(&b), pair.code), pair.ty)
            }
            "pow" if g.at.len() == 2 => {
                let (a, b) = (first(self)?, self.arg(g.need(1)?, &Ty::Unknown)?);
                self.binop("**", a, b, g.offset)?
            }
            "exit" | "quit" | "sys.exit" => {
                let args = g.at.iter().map(|a| Ok(self.arg_as(a, &Ty::Any)?.own())).collect::<R<Vec<String>>>()?;
                E::atom(self.throw(&format!("py::Exc::with_args(\"SystemExit\", vec![{}])", args.join(", "))), Ty::Never)
            }
            // only the built-in stand-ins call this
            "__depyler_stop__" => {
                let what = self.arg_as(g.need(0)?, &Ty::Str)?;
                E::atom(format!("py::unsupported(&{}.to_string())", what.head()), Ty::Never)
            }
            // nor is this for a program: the stand-ins for other web libraries send with it
            "__depyler_ask__" => {
                let asked = self.arg(g.need(0)?, &super::web::REQUEST)?;
                let limit = self.seconds(g.at.get(1))?;
                E::atom(self.up(&format!("py::web::ask_plainly({}, {limit})", asked.by_ref())), super::web::RESPONSE)
            }
            "open" => self.open(g)?,
            "id" => {
                let e = first(self)?;
                match self.t.see(&e.ty) {
                    Ty::Class(_) => E::atom(format!("(py::Object::address({}) as i64)", e.by_ref()), Ty::Int),
                    _ => return self.no(g.offset, "id() of this value"),
                }
            }
            "callable" => {
                let e = first(self)?;
                let instance = matches!(self.t.see(&e.ty), Ty::Class(c) if self.method(c, "__call__").is_some());
                E::atom((instance || matches!(self.t.see(&e.ty), Ty::Func(..) | Ty::Type(_))).to_string(), Ty::Bool)
            }
            "type" => {
                let e = first(self)?;
                E::atom(format!("py::Str::from(format!(\"<class '{{}}'>\", py::type_repr({})))", typed_ref(&e)), Ty::Str)
            }
            // only of parsed arguments, whose names and values are a dict already
            "vars" => {
                let e = first(self)?;
                if !matches!(self.t.see(&e.ty), Ty::Native("namespace") | Ty::Unknown) {
                    return self.no(g.offset, "vars of anything but parsed arguments");
                }
                let e = self.coerce(e, &Ty::Any)?;
                E::atom(self.up(&format!("py::attr({}, \"__dict__\")", e.by_ref())), Ty::Any)
            }
            "format" => {
                let e = first(self)?;
                let spec = g.at.get(1).map(|a| self.arg_as(a, &Ty::Str)).transpose()?.unwrap_or(E::text(""));
                E::atom(self.up(&format!("py::format({}, {})", typed_ref(&e), spec.by_ref())), Ty::Str)
            }
            _ if crate::runtime::is_exception(super::net::exception_name(name).unwrap_or(name.rsplit('.').next().unwrap_or(""))) => {
                let class = super::net::exception_name(name).unwrap_or(name.rsplit('.').next().unwrap_or(""));
                if crate::runtime::exception_is(class, "OSError") {
                    // a fourth argument changes the number and the class on Windows
                    if g.at.len() > 3 {
                        return self.no(g.offset, "OSError with a winerror argument");
                    }
                    if g.at.iter().any(|a| a.star) {
                        return self.no(g.offset, "OSError made from *arguments");
                    }
                }
                let words: &[&str] = match class {
                    "urllib.error.URLError" => &["reason", "filename"],
                    "http.client.IncompleteRead" => &["partial", "expected"],
                    "http.client.BadStatusLine" => &["line"],
                    "http.client.LineTooLong" => &["line_type"],
                    _ => &[],
                };
                let at: Vec<&Arg> = match words {
                    [] => g.at.iter().collect(),
                    words => {
                        let slots = self.slots(&g, class, words, words.len())?;
                        self.required(slots[0], g.offset)?;
                        slots.into_iter().flatten().collect()
                    }
                };
                let made = at.into_iter().map(|a| self.arg_as(a, &Ty::Any)).collect::<R<Vec<E>>>()?;
                let mut values: Vec<String> = made.iter().map(E::own).collect();
                if let ("http.client.LineTooLong", [what]) = (class, values.as_slice()) {
                    values = vec![format!("py::Value::Str(py::Str::from(format!(\"got more than 65536 bytes when reading {{}}\", py::Py::py_str(&{what}))))")];
                }
                let mut code = format!("py::Exc::with_args({class:?}, vec![{}])", values.join(", "));
                if crate::runtime::exception_is(class, "ImportError") && !g.named.is_empty() {
                    let mut about = Vec::new();
                    for word in ["name", "path"] {
                        let given = g.named(word).map(|a| self.arg_as(a, &Ty::Any)).transpose()?;
                        about.push(given.map_or("py::Value::None".to_string(), |e| e.own()));
                    }
                    code = format!("{code}.about_module({})", about.join(", "));
                }
                E::atom(code, Ty::Exc)
            }
            _ => return Ok(None),
        }))
    }

    fn open(&mut self, g: Given) -> R<E> {
        let name = self.arg(g.need(0)?, &Ty::Unknown)?;
        let name = self.unopt(name);
        if self.full(&name.ty) == Ty::Bytes {
            return self.no(g.offset, "a file name made of bytes");
        }
        if self.full(&name.ty) == Ty::None {
            return self.no(g.offset, "open() of None");
        }
        let name = if self.full(&name.ty) == Ty::Any {
            E::atom(self.up(&format!("py::files::fs_name({})", name.by_ref())), Ty::Str)
        } else {
            name
        };
        self.check_taken(&g, "open", 2, 1, &["mode", "newline", "encoding", "errors"])?;
        self.open_file(&name.by_ref(), &g, 1)
    }

    /// The rest of `open(name, ...)` and `path.open(...)`: the mode is argument
    /// `at`, and a mode written out says whether the file holds bytes
    pub(super) fn open_file(&mut self, name: &str, g: &Given, at_mode: usize) -> R<E> {
        let mode = g.get(at_mode, "mode").map(|a| self.arg_as(a, &Ty::Str)).transpose()?.unwrap_or(E::text("r"));
        if mode.lit.as_ref().is_some_and(|m| m.contains('+') && !m.contains('b')) {
            let mode = mode.lit.unwrap_or_default();
            return self.no(g.offset, format!("the open() mode \"{mode}\""));
        }
        let binary = mode.lit.as_ref().is_some_and(|m| m.contains('b'));
        let given = |name: &str| g.named(name).and_then(Arg::written).filter(|e| !is_none(e));
        if let Some(e) = given("encoding") {
            let plain = text(e).map(|t| t.to_ascii_lowercase().replace(['-', '_'], ""));
            if binary || plain.as_deref() != Some("utf8") {
                return self.no(g.offset, "this encoding for open(); only utf-8 text is supported");
            }
        }
        let newline = match given("newline") {
            Some(_) if binary => return self.no(g.offset, "newline for a binary file"),
            Some(e) => format!("Some({:?})", text(e).unwrap_or("")),
            None => "None".to_string(),
        };
        // what to do about bytes that are not utf-8; nothing written can have any
        let errors = match given("errors") {
            Some(e) => match text(e) {
                Some("strict") => None,
                Some(known @ ("replace" | "ignore")) if !binary && mode.lit.is_some() => Some(known),
                _ => return self.no(g.offset, "this errors argument for open()"),
            },
            None => None,
        };
        let open = if mode.lit.is_some() { "open" } else { "open_text" };
        let mode = mode.lit.as_ref().map_or(mode.by_ref(), |m| format!("{m:?}"));
        let ty = Ty::Native(if binary { "binary file" } else { "file" });
        let call = match errors {
            Some(errors) => format!("py::files::open_decoding({name}, {mode}, {newline}, {errors:?})"),
            None => format!("py::files::{open}({name}, {mode}, {newline})"),
        };
        Ok(E::atom(self.up(&call), ty))
    }
}


/// Whether working this out may change something that already exists
fn may_change(e: &Expr) -> bool {
    match e {
        Expr::Constant(_) | Expr::Name(_) => false,
        Expr::Attribute(a) => may_change(&a.value),
        _ => true,
    }
}
