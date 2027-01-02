//! Calls: functions, methods, constructors, and functions used as values
use crate::model::SUPER_COPY;
use crate::mro::Entry;
use super::expr::{typed, typed_ref};
use super::names::ident;
use super::*;
use rustpython_parser::ast;

#[derive(Clone)]
pub enum ArgValue {
    Written(X),
    Done(E),
}
/// What `super()` finds next
#[derive(Clone, Copy, PartialEq)]
enum Above {
    Method(usize),
    /// The `__init__` a dataclass was given
    Data(usize),
    Library,
    Exception,
    /// The `str` of an exception
    Text,
    /// The `__init__` of `object` or of a built-in type
    Plain,
    /// No class has it
    Missing,
    /// A built-in type's own, which is not offered
    Refused,
}

#[derive(Clone)]
pub struct Arg {
    pub value: ArgValue,
    pub star: bool,
    pub name: Option<String>,
    /// `**mapping`
    pub spread: bool,
}

impl Arg {
    pub fn done(e: E) -> Arg {
        Arg { value: ArgValue::Done(e), star: false, name: None, spread: false }
    }
    pub fn written(&self) -> Option<X> {
        if let ArgValue::Written(e) = self.value { Some(e) } else { None }
    }
}

pub fn args_of(c: &'static ast::ExprCall) -> Vec<Arg> {
    let one = |e: X, name, spread| Arg { value: ArgValue::Written(e), star: false, name, spread };
    let mut out = Vec::new();
    for a in &c.args {
        match a {
            Expr::Starred(s) => out.push(Arg { star: true, ..one(&s.value, None, false) }),
            _ => out.push(one(a, None, false)),
        }
    }
    out.extend(c.keywords.iter().map(|k| one(&k.value, k.arg.as_ref().map(|a| a.to_string()), k.arg.is_none())));
    out
}

/// One thing a call can fill in
#[derive(Clone)]
struct Wanted {
    name: String,
    key: Key,
    default: Option<X>,
    kind: ParamKind,
    /// The default is a dataclass `field(...)`
    data: bool,
}

impl Gen {
    pub fn arg(&mut self, a: &Arg, want: &Ty) -> R<E> {
        match &a.value {
            ArgValue::Written(e) if *want == Ty::Unknown => self.value(e),
            ArgValue::Written(e) => self.expr(e, want),
            ArgValue::Done(e) => Ok(e.clone()),
        }
    }
    pub fn arg_as(&mut self, a: &Arg, to: &Ty) -> R<E> {
        let made = self.arg(a, to)?;
        self.coerce(made, to)
    }

    pub fn call(&mut self, c: &'static ast::ExprCall, whole: X, want: &Ty) -> R<E> {
        self.call_with(&c.func, whole, args_of(c), want)
    }

    pub fn call_with(&mut self, func: X, whole: X, args: Vec<Arg>, want: &Ty) -> R<E> {
        let offset = at(whole);
        if let Some(class) = self.written_class(func).filter(|_| matches!(func, Expr::Attribute(_))) {
            return self.construct(class, args, offset);
        }
        if let Expr::Name(n) = func {
            let name = n.id.as_str();
            if self.is_variable(name) {
                if let Some(id) = self.owner(name).and_then(|f| self.m.funcs[f].nested.get(name).copied()) {
                    let f = self.read(name, offset)?;
                    return self.call_user(id, &f.head(), args, offset);
                }
                let f = self.read(name, offset)?;
                self.widen_parameters(name, &f, &args)?;
                // only an import that failed would have made it a function
                if self.m.absent.contains(name) && matches!(self.t.see(&f.ty), Ty::Any | Ty::None) {
                    let mut made = vec![format!("let called = {};\n", f.own())];
                    for a in &args {
                        let value = self.arg(a, &Ty::Unknown)?;
                        made.push(format!("let _ = {};\n", value.own()));
                    }
                    let failed = self.not_callable(E::place("called".to_string(), f.ty.clone()));
                    return Ok(E::atom(format!("{{ {}{} }}", made.concat(), failed.code), Ty::Never));
                }
                return self.call_value(f, args, offset);
            }
            if let Some(settings) = self.m.server_classes.get(name).copied() {
                let g = super::builtins::Given::new(args, offset);
                return self.new_server(&settings, name, &g);
            }
            if let Some(class) = self.m.class_ids.get(name).copied() {
                if matches!(self.class(class).library, Some("handler" | "stream")) {
                    return self.no(offset, "making a request handler other than through a server");
                }
                if self.class(class).library.is_some() && self.method(class, "__init__").is_none() && !args.is_empty() {
                    return self.no(offset, "arguments for a Thread subclass that has no __init__");
                }
                return self.construct(class, args, offset);
            }
            if let Some(id) = self.m.top_funcs.get(name).copied() {
                return self.call_user(id, &ident(name), args, offset);
            }
        }
        if let Some(path) = self.path(func) {
            // `sys.platform.startswith(...)`: a method of a value in a module
            if let Some(Ok(held)) = path.rsplit_once('.').and_then(|(owner, _)| self.library_value(owner)) {
                if held.ty == Ty::Str || path.starts_with("sys.stdin.") {
                    return self.call_attribute(held, path.rsplit('.').next().unwrap_or(""), args, whole, want);
                }
            }
            return self.library(&path, args, whole, want);
        }
        if let Expr::Attribute(a) = func {
            let name = a.attr.as_str();
            if let Expr::Call(c) = &*a.value {
                if name_of(&c.func) == Some("super") {
                    return self.call_super(c, name, args, offset);
                }
            }
            let obj = self.value(&a.value)?;
            return self.call_attribute(obj, name, args, whole, want);
        }
        let f = self.value(func)?;
        self.call_value(f, args, offset)
    }

    /// Call something held in a variable
    /// Functions that expect different things can share one name. A value of
    /// unknown type passed through it means each has to take any value
    fn widen_parameters(&mut self, name: &str, f: &E, args: &[Arg]) -> R<()> {
        let Ty::Func(params, ret) = self.t.see(&f.ty) else { return Ok(()) };
        let Some(func) = self.owner(name) else { return Ok(()) };
        if params.len() != args.len() || args.iter().any(|a| a.star || a.spread || a.name.is_some()) {
            return Ok(());
        }
        let mut wider = params.clone();
        for (a, p) in args.iter().zip(wider.iter_mut()) {
            let holds = matches!(self.t.see(p), Ty::List(_) | Ty::Dict(..) | Ty::Set(_) | Ty::Deque(_));
            if !holds {
                continue;
            }
            let given = self.arg(a, &Ty::Unknown)?.ty;
            if self.t.see(&given) == Ty::Any {
                *p = Ty::Any;
            }
        }
        if wider != params {
            let key = if func == 0 { Self::global_key(name) } else { local(func, name) };
            self.feed(&key, &Ty::Func(wider, ret));
        }
        Ok(())
    }

    pub fn call_value(&mut self, f: E, args: Vec<Arg>, offset: u32) -> R<E> {
        match self.t.see(&f.ty) {
            Ty::Unknown => Ok(E::unknown()),
            Ty::Type(c) => self.construct(c, args, offset),
            Ty::Opt(inner) => {
                let some = self.up(&format!("py::some({})", f.own()));
                self.call_value(E::atom(some, *inner), args, offset)
            }
            Ty::Func(params, ret) => {
                if params.len() != args.len() || args.iter().any(|a| a.star || a.spread || a.name.is_some()) {
                    return self.no(offset, "calling a function value with these arguments");
                }
                let mut codes = Vec::new();
                for (a, p) in args.iter().zip(&params) {
                    let hint = self.t.see(p);
                    let made = self.arg(a, &hint)?;
                    codes.push(typed(&self.put_made(made, p)?));
                }
                Ok(E::atom(self.up(&format!("({})({})", f.head(), codes.join(", "))), self.t.see(&ret)))
            }
            Ty::Class(c) if self.method(c, "__call__").is_some() => {
                let id = self.method(c, "__call__").unwrap_or(0);
                self.call_method(f, c, "__call__", id, args, offset)
            }
            other => self.no(offset, format!("calling a value of type {}", self.show(&other))),
        }
    }

    // ------------------------------------------------- user functions ----

    fn wanted(&self, id: usize) -> Vec<Wanted> {
        let f = &self.m.funcs[id];
        let one = |p: &Param| Wanted { name: p.name.clone(), key: local(id, &p.name), default: p.default, kind: p.kind, data: false };
        f.params.iter().map(one).collect()
    }

    pub fn call_user(&mut self, id: usize, name: &str, args: Vec<Arg>, offset: u32) -> R<E> {
        self.calls.insert((self.cx.func, id));
        let wanted = self.wanted(id);
        let (lets, codes) = self.fill(id, &wanted, args, offset)?;
        let ret = self.fact(&(Slot::Return, id, String::new()));
        let call = self.up(&format!("{name}({})", codes.join(", ")));
        Ok(E::atom(if lets.is_empty() { call } else { format!("{{ {lets}{call} }}") }, ret))
    }

    /// Match arguments to parameters, keeping Python's order of evaluation
    fn fill(&mut self, id: usize, wanted: &[Wanted], args: Vec<Arg>, offset: u32) -> R<(String, Vec<String>)> {
        let mut found: Vec<Option<String>> = vec![None; wanted.len()];
        let mut rest: Vec<(bool, E)> = Vec::new();
        let mut extra: Vec<String> = Vec::new();
        let mut order = Vec::new();
        let rest_at = wanted.iter().position(|w| w.kind == ParamKind::Rest);
        let keywords_at = wanted.iter().position(|w| w.kind == ParamKind::Keywords);
        let mut next = 0;
        for a in self.open_stars(args)? {
            if let Some(name) = &a.name {
                let hit = wanted.iter().position(|w| w.name == *name && matches!(w.kind, ParamKind::Normal | ParamKind::KeywordOnly));
                match (hit, keywords_at) {
                    (Some(i), _) => {
                        found[i] = Some(self.give(&a, &wanted[i].key)?);
                        order.push(i);
                    }
                    (None, Some(k)) => {
                        let Ty::Dict(key, item) = self.fact(&wanted[k].key) else { continue };
                        let made = self.arg(&a, &item)?;
                        let key = self.coerce(E::text(name), &key)?;
                        extra.push(format!("({}, {})", typed(&key), typed(&self.put_made(made, &item)?)));
                    }
                    _ => return self.no(offset, format!("the keyword argument {name}")),
                }
                continue;
            }
            if a.spread {
                return self.no(offset, "** in a call");
            }
            let open = wanted.get(next).is_some_and(|w| w.kind == ParamKind::Normal);
            if open && !a.star {
                found[next] = Some(self.give(&a, &wanted[next].key)?);
                order.push(next);
                next += 1;
            } else if let Some(r) = rest_at {
                let Ty::VTuple(item) = self.fact(&wanted[r].key) else { continue };
                rest.push(self.rest_item(&a, &item)?);
            } else {
                return self.no(offset, if a.star { "* with this function" } else { "more arguments than the function takes" });
            }
        }
        if let Some(r) = rest_at {
            found[r] = Some(self.pack_rest(&rest, &wanted[r].key));
        }
        if let Some(k) = keywords_at {
            found[k] = Some(format!("py::Dict::new(vec![{}])", extra.join(", ")));
        }
        let mut lets = String::new();
        if order.windows(2).any(|w| w[0] > w[1]) {
            for i in order {
                let v = self.temp("a");
                lets.push_str(&format!("let {v} = {}; ", found[i].take().unwrap_or_default()));
                found[i] = Some(v);
            }
        }
        let mut codes = Vec::new();
        for (i, (code, w)) in found.into_iter().zip(wanted).enumerate() {
            codes.push(match code {
                Some(code) => code,
                None => self.default(id, i, w, offset)?,
            });
        }
        Ok((lets, codes))
    }

    /// `f(*pair)` where the parts of `pair` are known one by one
    pub(super) fn open_stars(&mut self, args: Vec<Arg>) -> R<Vec<Arg>> {
        let mut out = Vec::new();
        for a in args {
            if a.star {
                let made = self.arg(&a, &Ty::Unknown)?;
                if let Ty::Tuple(items) = self.t.see(&made.ty) {
                    out.extend(items.iter().enumerate().map(|(i, t)| Arg::done(E::place(format!("{}.{i}", made.head()), t.clone()))));
                    continue;
                }
                out.push(Arg { value: ArgValue::Done(made), ..a });
                continue;
            }
            out.push(a);
        }
        Ok(out)
    }

    pub(super) fn give(&mut self, a: &Arg, key: &Key) -> R<String> {
        let hint = self.fact(key);
        let made = self.arg(a, &hint)?;
        Ok(typed(&self.store(key, made)?))
    }

    fn rest_item(&mut self, a: &Arg, item: &Ty) -> R<(bool, E)> {
        if a.star {
            let made = self.arg(a, &Ty::Unknown)?;
            let (code, ty) = self.iter_of(made, 0)?;
            return Ok((true, E::atom(self.convert_items(code, &ty, item)?, Ty::Unknown)));
        }
        let made = self.arg(a, &self.t.see(item))?;
        Ok((false, self.put_made(made, item)?))
    }

    fn pack_rest(&mut self, rest: &[(bool, E)], key: &Key) -> String {
        if rest.iter().all(|(star, _)| !star) {
            let items: Vec<String> = rest.iter().map(|(_, e)| typed(e)).collect();
            return format!("py::Tup::new(vec![{}])", items.join(", "));
        }
        let Ty::VTuple(item) = self.fact(key) else { return "()".to_string() };
        let out = self.temp("out");
        let steps: Vec<String> = rest
            .iter()
            .map(|(star, e)| if *star { format!("{out}.extend({});", e.code) } else { format!("{out}.push({});", e.own()) })
            .collect();
        format!("{{ let mut {out} = Vec::<{}>::new(); {} py::Tup::new({out}) }}", self.rust(&item), steps.join(" "))
    }

    /// Whether a default can simply be written again at each call
    /// Whether function `id` can write this default out again at each call
    pub fn plain_default(&self, id: usize, e: X) -> bool {
        match e {
            Expr::Constant(_) | Expr::Lambda(_) => true,
            Expr::Name(n) if self.m.funcs[id].class.is_some_and(|c| self.class(c).attrs.iter().any(|(name, _, _)| name == n.id.as_str())) => false,
            // Python reads a module's variable once, where the function is
            // defined, so it is kept from there like any computed default
            Expr::Name(n) => !(self.keeps_defaults(id) && self.module_variable(&n.id)),
            Expr::Attribute(a) => self.plain_default(id, &a.value),
            Expr::UnaryOp(u) => self.plain_default(id, &u.operand),
            Expr::Tuple(t) => t.elts.iter().all(|e| self.plain_default(id, e)),
            _ => false,
        }
    }
    /// A function inside a function has nowhere to keep a default of its own
    fn keeps_defaults(&self, id: usize) -> bool {
        self.m.funcs[id].class.is_some() || self.m.top_funcs.values().any(|top| *top == id)
    }
    fn module_variable(&self, name: &str) -> bool {
        self.m.funcs[0].names.contains_key(name)
            && !self.m.top_funcs.contains_key(name)
            && !self.m.class_ids.contains_key(name)
            && !self.m.aliases.contains_key(name)
    }
    pub fn default_static(id: usize, param: &str) -> String {
        format!("G_default_{id}_{param}")
    }

    /// Run in the module's own scope, where defaults are written
    pub fn at_module<T>(&mut self, f: impl FnOnce(&mut Gen) -> R<T>) -> R<T> {
        let (func, layers) = (std::mem::take(&mut self.cx.func), std::mem::take(&mut self.cx.layers));
        let out = f(self);
        (self.cx.func, self.cx.layers) = (func, layers);
        out
    }

    fn default(&mut self, id: usize, i: usize, w: &Wanted, offset: u32) -> R<String> {
        let Some(d) = w.default else {
            return self.no(offset, format!("a call without the argument {}", w.name));
        };
        if w.data {
            return self.data_default(d, &w.key);
        }
        if !self.plain_default(id, d) {
            let name = self.m.funcs[id].params[i].name.clone();
            return Ok(self.up(&format!("py::global(&{}, {name:?})", Self::default_static(id, &name))));
        }
        let hint = self.fact(&w.key);
        let made = self.at_module(|g| g.expr(d, &hint))?;
        Ok(typed(&self.store(&w.key, made)?))
    }

    /// A dataclass default, which may be `field(default_factory=...)`
    fn data_default(&mut self, d: X, key: &Key) -> R<String> {
        let hint = self.fact(key);
        let made = self.at_module(|g| {
            let names = g.class_names(key.1, d)?;
            g.cx.layers.push(names);
            if let Expr::Call(c) = d {
                if g.path(&c.func).is_some_and(|p| p.ends_with("dataclasses.field")) {
                    let part = |n: &str| c.keywords.iter().find(|k| k.arg.as_ref().is_some_and(|a| a.as_str() == n)).map(|k| &k.value);
                    return match (part("default_factory"), part("default")) {
                        (Some(f), _) => g.call_with(f, f, Vec::new(), &hint),
                        (_, Some(v)) => g.expr(v, &hint),
                        _ => g.no(at(d), "a call without this field"),
                    };
                }
            }
            g.expr(d, &hint)
        })?;
        Ok(typed(&self.store(key, made)?))
    }

    // -------------------------------------------------------- methods ----

    /// The definition whose parameters and result every override shares
    pub fn canon(&self, id: usize) -> usize {
        let f = &self.m.funcs[id];
        let Some(class) = f.class.filter(|_| f.name != "__init__" && f.kind != FnKind::Setter) else { return id };
        if self.tangled(class) {
            return self.joined_canon(class, id);
        }
        let defs = self.lineage(class).into_iter().filter_map(|c| {
            self.class(c).methods.iter().rev().find(|(n, i)| *n == f.name && self.m.funcs[*i].kind == f.kind).map(|(_, i)| *i)
        });
        defs.last().unwrap_or(id)
    }
    /// With several parents, the definitions that one object can reach by the
    /// name, through whichever parent, share a signature
    fn joined_canon(&self, class: usize, id: usize) -> usize {
        let (name, kind) = (&self.m.funcs[id].name, self.m.funcs[id].kind);
        let own = |c: usize| self.own_method(c, name).filter(|f| self.m.funcs[*f].kind == kind);
        let mut set = std::collections::BTreeSet::from([class]);
        let mut grew = true;
        while grew {
            grew = false;
            for c in self.component(class) {
                let mro = &self.class(c).mro;
                if mro.iter().any(|d| set.contains(d)) {
                    for d in mro.iter().filter(|d| own(**d).is_some()) {
                        grew |= set.insert(*d);
                    }
                }
            }
        }
        set.into_iter().find_map(own).unwrap_or(id)
    }
    /// Every definition of the method, the shared one included
    pub fn overrides(&self, id: usize) -> Vec<usize> {
        let canon = self.canon(id);
        let ids = self.m.classes.iter().flat_map(|c| c.methods.iter().map(|(_, i)| *i));
        ids.filter(|i| self.m.funcs[*i].name == self.m.funcs[id].name && self.canon(*i) == canon).collect()
    }
    pub fn method_fn(&self, id: usize) -> String {
        let canon = self.canon(id);
        let f = &self.m.funcs[canon];
        let class = f.class.unwrap_or(0);
        let suffix = if f.kind == FnKind::Setter { "set_" } else { "" };
        let clash = self.component(class).iter().any(|c| {
            let other = |(n, i): &(String, usize)| *n == f.name && self.canon(*i) != canon && self.m.funcs[*i].kind != FnKind::Setter;
            self.class(*c).methods.iter().any(other) || self.fields.contains_key(&(*c, f.name.clone()))
        });
        let clash = clash && f.kind != FnKind::Setter || f.name == "__init__" && self.component(class).len() > 1;
        if clash { format!("{}_{}", self.class(class).name, f.name) } else { ident(&format!("{suffix}{}", f.name)) }
    }
    /// The Rust function holding this one definition
    pub fn impl_fn(&self, id: usize) -> String {
        let f = &self.m.funcs[id];
        if self.m.copies.contains_key(&id) {
            self.used_copies.borrow_mut().insert(id);
        }
        if self.overrides(id).len() > 1 && f.name != "__init__" && f.kind != FnKind::Setter {
            return format!("{}__{}", self.class(f.class.unwrap_or(0)).name, f.name);
        }
        self.method_fn(id)
    }

    pub fn call_method(&mut self, obj: E, class: usize, name: &str, id: usize, mut args: Vec<Arg>, offset: u32) -> R<E> {
        for other in self.overrides(id) {
            self.calls.insert((self.cx.func, other));
        }
        let kind = self.m.funcs[id].kind;
        // on an object, which static or class method runs goes by the
        // object's class
        let unbound = matches!(kind, FnKind::Static | FnKind::ClassMethod);
        let on_object = matches!(self.t.see(&obj.ty), Ty::Class(_));
        if unbound {
            let code = format!("{}::{}", self.rust(&Ty::Class(class)), self.impl_fn(id));
            let made = self.call_user(id, &code, args, offset)?;
            // the object is still worked out, for what that does
            if on_object && !(obj.kind == Kind::Ref || (obj.kind == Kind::Place && !obj.code.contains('('))) {
                return Ok(E::atom(format!("{{ let _ = {}; {} }}", obj.own(), made.code), made.ty));
            }
            return Ok(made);
        }
        let (mut hold, mut obj) = (String::new(), obj);
        let own = self.own_defaults(class, name, id, &args);
        if !own.is_empty() {
            if !(obj.kind == Kind::Ref || (obj.kind == Kind::Place && !obj.code.contains('('))) {
                let o = self.temp("o");
                hold = format!("let {o} = {}; ", obj.own());
                obj = E::place(o, obj.ty);
            }
            for (i, arms) in own {
                args.push(self.default_by_class(&obj, id, i, arms, offset)?);
            }
        }
        let code = format!("{}.{}", obj.head(), self.method_fn(id));
        let made = self.call_user(id, &code, args, offset)?;
        if hold.is_empty() {
            return Ok(made);
        }
        Ok(E::atom(format!("{{ {hold}{} }}", made.code), made.ty))
    }

    /// The parameters left out of a call whose default depends on the object's
    /// class, each with the classes that have their own
    fn own_defaults(&self, class: usize, name: &str, id: usize, args: &[Arg]) -> Vec<(usize, Vec<(usize, usize)>)> {
        if self.overrides(id).len() < 2 || args.iter().any(|a| a.star || a.spread) {
            return Vec::new();
        }
        let given = args.iter().filter(|a| a.name.is_none()).count();
        let mut out = Vec::new();
        for (i, p) in self.m.funcs[id].params.iter().enumerate().skip(given) {
            let Some(base) = p.default.filter(|_| !args.iter().any(|a| a.name.as_deref() == Some(p.name.as_str()))) else { continue };
            let arms: Vec<(usize, usize)> = self
                .family(class)
                .into_iter()
                .filter_map(|c| {
                    let other = self.method(c, name)?;
                    let own = self.m.funcs[other].params.get(i)?.default?;
                    (!std::ptr::eq(own, base)).then_some((c, other))
                })
                .collect();
            if !arms.is_empty() {
                out.push((i, arms));
            }
        }
        out
    }

    fn default_by_class(&mut self, obj: &E, id: usize, i: usize, arms: Vec<(usize, usize)>, offset: u32) -> R<Arg> {
        let key = local(id, &self.m.funcs[id].params[i].name);
        let mut parts: Vec<(usize, String)> = Vec::new();
        for (class, other) in arms {
            let wanted = self.wanted(other);
            parts.push((class, self.default(other, i, &wanted[i], offset)?));
        }
        let wanted = self.wanted(id);
        let base = self.default(id, i, &wanted[i], offset)?;
        let mut code = format!("match {}.class_id() {{ ", obj.head());
        for (class, value) in parts {
            code.push_str(&format!("{class} => {value}, "));
        }
        code.push_str(&format!("_ => {base} }}"));
        let name = self.m.funcs[id].params[i].name.clone();
        Ok(Arg { name: Some(name), ..Arg::done(E::atom(code, self.fact(&key))) })
    }

    /// `access` once for each group of classes, chosen by the object's own
    pub fn by_class_of(&mut self, obj: E, groups: Vec<Vec<usize>>, mut access: impl FnMut(&mut Gen, E, usize) -> R<E>) -> R<E> {
        let simple = obj.kind == Kind::Ref || (obj.kind == Kind::Place && !obj.code.contains('('));
        let (hold, held) = if simple {
            (String::new(), obj)
        } else {
            let o = self.temp("o");
            (format!("let {o} = {};\n", obj.own()), E::place(o, obj.ty))
        };
        let mut made = Vec::new();
        for classes in groups {
            let one = E { ty: Ty::Class(classes[0]), ..held.clone() };
            made.push((access(self, one, classes[0])?, classes));
        }
        let ty = made.iter().fold(Ty::Never, |ty, (e, _)| self.t.join(&ty, &e.ty));
        let last = made.len() - 1;
        let mut arms = String::new();
        for (i, (e, classes)) in made.into_iter().enumerate() {
            let e = if e.ty == Ty::Never || ty == Ty::Never { e } else { self.coerce(e, &ty)? };
            let ids = classes.iter().map(usize::to_string).collect::<Vec<_>>().join(" | ");
            arms.push_str(&format!("{} => {},\n", if i == last { "_" } else { &ids }, e.own()));
        }
        Ok(E::atom(format!("{{ {hold}match {}.class_id() {{\n{arms}}} }}", held.head()), ty))
    }

    /// `obj.name(...)` on objects of one class
    fn call_on_object(&mut self, obj: E, c: usize, name: &str, args: Vec<Arg>, whole: X, want: &Ty) -> R<E> {
        let offset = at(whole);
        match self.member_shape(c, name) {
            Shape::Value => {
                let f = self.member_of(obj, c, name, whole, &Ty::Unknown)?;
                return match self.t.see(&f.ty) {
                    Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::None | Ty::List(_) | Ty::Dict(..) | Ty::Set(_) | Ty::Tuple(_) => Ok(self.not_callable(f)),
                    _ => self.call_value(f, args, offset),
                };
            }
            Shape::Hidden(_) => return self.call_hidden(obj, c, name, args, offset),
            _ => {}
        }
        if self.class(c).is_testcase && self.method(c, name).is_none() {
            if let Some(made) = self.testcase_method(name, &args, offset)? {
                return Ok(made);
            }
        }
        if self.method(c, name).is_none() && self.class(c).library == Some("thread") {
            if name == "start" && args.is_empty() {
                return self.start_subclass(&obj, c, offset);
            }
            if matches!(name, "join" | "is_alive") {
                let g = super::builtins::Given::new(args, offset);
                let base = E::atom(format!("{}.__library()", obj.head()), Ty::Native("thread"));
                return match self.threading_method(&base, "thread", name, &g)? {
                    Some(made) => Ok(made),
                    None => self.no(offset, format!("the method {name} of a thread")),
                };
            }
        }
        if self.method(c, name).is_none() && self.field(c, name).is_none() && self.attr_owner(c, name).is_none() {
            if let Some(base) = self.class(c).builtin_base.clone() {
                let inner = format!("{}.{}()", obj.head(), self.inner_fn(c, &base));
                let (inner_code, inner_ty) = match base.as_str() {
                    "str" => (format!("{inner}.get()"), Ty::Str),
                    "int" => (format!("{inner}.get()"), Ty::Int),
                    "dict" => (format!("{inner}.clone()"), dict(Ty::Any, Ty::Any)),
                    _ => (format!("{inner}.clone()"), list(Ty::Any)),
                };
                return self.library_method(E::atom(inner_code, inner_ty.clone()), inner_ty, name, args, whole, want);
            }
            self.stub_method(c, name);
        }
        if let Some(id) = self.method(c, name).filter(|i| self.m.funcs[*i].kind != FnKind::Property) {
            return self.call_method(obj, c, name, id, args, offset);
        }
        let f = self.member_of(obj, c, name, whole, &Ty::Unknown)?;
        self.call_value(f, args, offset)
    }

    /// Calling a value that cannot be called raises
    fn not_callable(&mut self, value: E) -> E {
        let message = format!("&format!(\"'{{}}' object is not callable\", py::type_name({}))", typed_ref(&value));
        let throw = self.throw(&format!("py::Exc::new(\"TypeError\", {message})"));
        E::atom(format!("{{ {throw} }}"), Ty::Never)
    }

    /// A method the object may have hidden with an attribute of its own
    fn call_hidden(&mut self, obj: E, c: usize, name: &str, args: Vec<Arg>, offset: u32) -> R<E> {
        let (Some(owner), Some(id)) = (self.field(c, name), self.method(c, name)) else {
            return self.no(offset, format!("the method {name} of {}", self.class(c).name));
        };
        let simple = obj.kind == Kind::Ref || (obj.kind == Kind::Place && !obj.code.contains('('));
        let (hold, obj) = if simple {
            (String::new(), obj)
        } else {
            let o = self.temp("o");
            (format!("let {o} = {};\n", obj.own()), E::place(o, obj.ty))
        };
        let cell = self.field_cell(&obj, owner, name);
        let held = self.fact(&(Slot::Field, owner, name.to_string()));
        let value = E::atom(format!("{cell}.get()"), held.clone());
        let mine = match self.t.see(&held) {
            Ty::Func(..) | Ty::Any | Ty::Unknown => self.call_value(value, args.clone(), offset)?,
            _ => self.not_callable(value),
        };
        let method = self.call_method(obj, c, name, id, args, offset)?;
        let ty = self.t.join(&method.ty, &mine.ty);
        let method = self.coerce(method, &ty)?;
        let mine = if mine.ty == Ty::Never { mine } else { self.coerce(mine, &ty)? };
        Ok(E::atom(format!("{{ {hold}if {cell}.is_set() {{ {} }} else {{ {} }} }}", mine.own(), method.own()), ty))
    }

    /// The copy of a class method for `cls` being `class`
    fn class_method_for(&self, class: usize, id: usize) -> usize {
        let f = &self.m.funcs[id];
        let written = self.m.copies.get(&id).copied().or(f.class);
        let base = |n: &str| n.split(SUPER_COPY).next().unwrap_or("").to_string();
        let found = self.class(class).methods.iter().find(|(n, i)| self.m.copies.get(i).copied() == written && base(n) == base(&f.name));
        found.map_or(id, |(_, i)| *i)
    }

    pub fn call_attribute(&mut self, obj: E, name: &str, args: Vec<Arg>, whole: X, want: &Ty) -> R<E> {
        let offset = at(whole);
        match self.t.see(&obj.ty) {
            Ty::Unknown => {
                for a in &args {
                    self.arg(a, &Ty::Unknown)?;
                }
                Ok(E::unknown())
            }
            Ty::Opt(inner) => {
                let some = self.up(&format!("py::of_none({}, {name:?})", obj.own()));
                self.call_attribute(E::atom(some, *inner), name, args, whole, want)
            }
            Ty::Class(c) if self.behind_data_type(c, name).is_some() => {
                let kind = self.behind_data_type(c, name).unwrap_or_default();
                self.no(offset, format!("{name} through {}, where {kind} has its own", self.class(c).name))
            }
            Ty::Class(c) => match self.shapes(c, name) {
                Some(groups) => {
                    let groups = groups.into_iter().map(|(_, classes)| classes).collect();
                    let want = want.clone();
                    self.by_class_of(obj, groups, |gen, one, c| gen.call_on_object(one, c, name, args.clone(), whole, &want))
                }
                None => self.call_on_object(obj, c, name, args, whole, want),
            },
            Ty::Type(c) => self.call_on_class(c, name, args, offset),
            Ty::Any | Ty::Exc => {
                self.dyn_calls.insert(name.to_string());
                let obj = self.coerce(obj, &Ty::Any)?;
                let has_star_or_kw = args.iter().any(|a| a.star || a.spread || a.name.is_some());
                if !has_star_or_kw {
                    let mut codes = Vec::new();
                    for a in &args {
                        codes.push(self.arg_as(a, &Ty::Any)?.own());
                    }
                    return Ok(E::atom(self.up(&format!("py::call({}, {name:?}, vec![{}])", obj.by_ref(), codes.join(", "))), Ty::Any));
                }
                let pos_var = self.temp("args");
                let mut steps = vec![format!("let mut {pos_var}: Vec<py::Value> = Vec::new();")];
                let mut kw_codes = Vec::new();
                for a in &args {
                    if a.spread {
                        return self.no(offset, "**kwargs on a value of unknown type");
                    } else if a.star {
                        let it = self.arg_as(a, &Ty::Any)?.own();
                        let ex = self.up(&format!("{it}.iter()"));
                        steps.push(format!("{pos_var}.extend({ex});"));
                    } else if let Some(k) = &a.name {
                        let v = self.arg_as(a, &Ty::Any)?.own();
                        kw_codes.push(format!("({k:?}, {v})"));
                    } else {
                        let v = self.arg_as(a, &Ty::Any)?.own();
                        steps.push(format!("{pos_var}.push({v});"));
                    }
                }
                let call = self.up(&format!("py::call_kw({}, {name:?}, {pos_var}, vec![{}])", obj.by_ref(), kw_codes.join(", ")));
                Ok(E::atom(format!("{{ {} {call} }}", steps.join(" ")), Ty::Any))
            }
            Ty::Ext(path) => self.layer_method(obj, &path, name, args, offset),
            ty => self.library_method(obj, ty, name, args, whole, want),
        }
    }

    fn testcase_method(&mut self, name: &str, args: &[Arg], offset: u32) -> R<Option<E>> {
        let g = builtins::Given::new(
            args.iter()
                .map(|a| Arg {
                    value: match &a.value {
                        ArgValue::Written(e) => ArgValue::Written(e),
                        ArgValue::Done(e) => ArgValue::Done(e.clone()),
                    },
                    star: a.star,
                    name: a.name.clone(),
                    spread: a.spread,
                })
                .collect(),
            offset,
        );
        let fail = |gen: &mut Gen, msg: &str| gen.throw(&format!("py::Exc::new(\"AssertionError\", &{msg})"));
        let code = match name {
            "assertEqual" | "assertNotEqual" => {
                let a = self.arg_as(g.need(0)?, &Ty::Any)?.own();
                let b = self.arg_as(g.need(1)?, &Ty::Any)?.own();
                let cond = if name == "assertEqual" { format!("!py::eq(&__a, &__b)") } else { format!("py::eq(&__a, &__b)") };
                let op = if name == "assertEqual" { "!=" } else { "==" };
                let err = fail(self, &format!("format!(\"{{}} {op} {{}}\", py::repr(&__a), py::repr(&__b))"));
                format!("{{ let (__a, __b) = ({a}, {b}); if {cond} {{ {err}; }} }}")
            }
            "assertTrue" | "assertFalse" => {
                let a = self.arg_as(g.need(0)?, &Ty::Any)?.own();
                let cond = if name == "assertTrue" { "!py::truthy(&__a)" } else { "py::truthy(&__a)" };
                let err = fail(self, &format!("format!(\"{name} failed: {{}}\", py::repr(&__a))"));
                format!("{{ let __a = {a}; if {cond} {{ {err}; }} }}")
            }
            "assertIsNone" | "assertIsNotNone" => {
                let a = self.arg_as(g.need(0)?, &Ty::Any)?.own();
                let cond = if name == "assertIsNone" { "!matches!(__a, py::Value::None)" } else { "matches!(__a, py::Value::None)" };
                let err = fail(self, &format!("format!(\"{name} failed: {{}}\", py::repr(&__a))"));
                format!("{{ let __a = {a}; if {cond} {{ {err}; }} }}")
            }
            "assertIn" | "assertNotIn" => {
                let a = self.arg_as(g.need(0)?, &Ty::Any)?.own();
                let b = self.arg_as(g.need(1)?, &Ty::Any)?.own();
                let has = self.up("py::contains(&__b, &__a)");
                let cond = if name == "assertIn" { format!("!({has})") } else { has };
                let err = fail(self, &format!("format!(\"{name} failed\")"));
                format!("{{ let (__a, __b) = ({a}, {b}); if {cond} {{ {err}; }} }}")
            }
            _ => return Ok(None),
        };
        Ok(Some(E::atom(code, Ty::None)))
    }

    fn call_on_class(&mut self, c: usize, name: &str, mut args: Vec<Arg>, offset: u32) -> R<E> {
        let Some(id) = self.method(c, name) else {
            return self.no(offset, format!("{} has no {name}", self.class(c).name));
        };
        if matches!(self.m.funcs[id].kind, FnKind::Static | FnKind::ClassMethod) {
            return self.call_method(E::unknown(), c, name, id, args, offset);
        }
        if args.is_empty() {
            return self.no(offset, "a method called without an object");
        }
        let first = args.remove(0);
        let me = self.arg_as(&first, &Ty::Class(c))?;
        self.calls.insert((self.cx.func, id));
        let code = format!("{}.{}", me.head(), self.impl_fn(id));
        self.call_user(id, &code, args, offset)
    }

    /// `super().name` without a call: a property of a base class
    pub fn super_attribute(&mut self, written: &'static ast::ExprCall, name: &str, offset: u32) -> R<E> {
        let from = self.super_from(written, offset)?;
        let property = |c: usize| match self.super_target(c, from, name) {
            Above::Method(id) => self.m.funcs[id].kind == FnKind::Property,
            Above::Missing => true,
            _ => false,
        };
        let objects = self.super_objects(from);
        if objects.iter().all(|c| property(*c)) {
            return self.call_super(written, name, Vec::new(), offset);
        }
        self.no(offset, format!("super().{name} without a call"))
    }

    /// The class `super` starts after: the one writing it, or the one it names
    fn super_from(&mut self, written: &'static ast::ExprCall, offset: u32) -> R<usize> {
        let func = &self.m.funcs[self.cx.func];
        let written_in = self.m.copies.get(&self.cx.func).copied().or(func.class);
        let (Some(own), me) = (written_in, func.self_name.clone()) else { return self.no(offset, "super() here") };
        let kind = func.kind;
        let is_me = |e: &Expr| me.is_some() && name_of(e) == me.as_deref();
        match written.args.as_slice() {
            [] => Ok(own),
            // `super(B, B)` in a static method of `B`
            [class, object] if is_me(object) || kind == FnKind::Static && name_of(object) == Some(self.class(own).name.as_str()) => {
                let named = match class {
                    Expr::Name(n) if n.id.as_str() == "__class__" => Some(own),
                    // the class of `self`, which is this one when nothing is based on it
                    Expr::Call(c) if name_of(&c.func) == Some("type") && c.args.len() == 1 && is_me(&c.args[0]) => {
                        Some(own).filter(|c| self.family(*c).len() == 1)
                    }
                    Expr::Attribute(a) if a.attr.as_str() == "__class__" && is_me(&a.value) => Some(own).filter(|c| self.family(*c).len() == 1),
                    _ => name_of(class).and_then(|n| self.m.class_ids.get(n).copied()).or_else(|| self.written_class(class)),
                };
                match named.filter(|c| self.class(own).mro.contains(c)) {
                    Some(c) => Ok(c),
                    None => self.no(offset, "super() with a class that is not a parent"),
                }
            }
            _ => self.no(offset, "super() with these arguments"),
        }
    }

    /// The classes whose objects can run the method being written
    fn super_objects(&self, from: usize) -> Vec<usize> {
        let func = &self.m.funcs[self.cx.func];
        let own = func.class.unwrap_or(from);
        // `cls` in a class method is one class: each that inherits the method
        // has its own copy
        if matches!(func.kind, FnKind::ClassMethod | FnKind::Static) {
            return vec![own];
        }
        self.family(own)
    }

    /// The next definition after `from` in the order of an object of `class`
    pub fn super_method(&self, class: usize, from: usize, name: &str) -> Option<usize> {
        match self.super_target(class, from, name) {
            Above::Method(id) => Some(id),
            _ => None,
        }
    }

    /// What `super()` in a method of `from` finds on an object of `class`
    fn super_target(&self, class: usize, from: usize, name: &str) -> Above {
        let start = self.class(class).order.iter().position(|e| *e == Entry::User(from)).map_or(0, |i| i + 1);
        let init = name == "__init__";
        for entry in &self.class(class).order[start..] {
            match entry {
                Entry::User(c) => {
                    if let Some(id) = self.own_method(*c, name).filter(|f| !self.m.funcs[*f].stub) {
                        return Above::Method(id);
                    }
                    if init && self.class(*c).data.is_some() {
                        return Above::Data(*c);
                    }
                    if self.supplies(entry, name) {
                        return Above::Refused;
                    }
                }
                Entry::Builtin(b) => match b.as_str() {
                    "str" | "int" | "dict" | "list" | "tuple" => return if init { Above::Plain } else { Above::Refused },
                    "Thread" | "BaseRequestHandler" | "StreamRequestHandler" if crate::mro::defines(b, name) => return Above::Library,
                    _ if crate::runtime::is_exception(b) => match name {
                        "__init__" => return Above::Exception,
                        "__str__" => return Above::Text,
                        _ if name.starts_with("__") => return Above::Refused,
                        _ => {}
                    },
                    _ => {}
                },
            }
        }
        if init {
            Above::Plain
        } else if name.starts_with("__") {
            Above::Refused
        } else {
            Above::Missing
        }
    }

    /// `super().name(...)`. Which definition is next depends on the class of
    /// the object, so there may be one call for each
    fn call_super(&mut self, written: &'static ast::ExprCall, name: &str, args: Vec<Arg>, offset: u32) -> R<E> {
        let from = self.super_from(written, offset)?;
        let mut arms: Vec<(Above, Vec<usize>)> = Vec::new();
        for c in self.super_objects(from) {
            let found = match self.super_target(c, from, name) {
                // the next class method is to see the same `cls`
                Above::Method(id) if self.m.uses_cls(id) => Above::Method(self.class_method_for(c, id)),
                found => found,
            };
            match arms.iter_mut().find(|(t, _)| *t == found) {
                Some((_, classes)) => classes.push(c),
                None => arms.push((found, vec![c])),
            }
        }
        if arms.len() == 1 {
            return self.one_super(arms[0].0, arms[0].1[0], name, args, offset);
        }
        let kind = self.m.funcs[self.cx.func].kind;
        if matches!(kind, FnKind::Static | FnKind::ClassMethod) {
            return self.no(offset, format!("super().{name} in a class method, where the next one depends on the class"));
        }
        let plain = args.iter().all(|a| a.written().is_some_and(|e| matches!(e, Expr::Name(_) | Expr::Constant(_))));
        let real = |t: &Above| !matches!(t, Above::Missing | Above::Refused) && (*t != Above::Plain || args.is_empty());
        if !arms.iter().any(|(t, _)| real(t)) {
            return self.no(offset, format!("super().{name}"));
        }
        let mut made = Vec::new();
        for (target, classes) in &arms {
            // where Python would raise, so does the program
            let error = match target {
                Above::Missing => Some(("AttributeError", format!("'super' object has no attribute '{name}'"))),
                Above::Plain if !args.is_empty() && self.class(classes[0]).builtin_base.is_none() => {
                    Some(("TypeError", "object.__init__() takes exactly one argument (the instance to initialize)".to_string()))
                }
                _ => None,
            };
            let e = match error {
                Some((exc, message)) if plain => {
                    let throw = self.throw(&format!("py::Exc::new({exc:?}, {message:?})"));
                    E::atom(format!("{{ {throw} }}"), Ty::Never)
                }
                Some(_) => return self.no(offset, format!("super().{name} with arguments that some classes would not take")),
                None => self.one_super(*target, classes[0], name, args.clone(), offset)?,
            };
            made.push((e, classes.clone()));
        }
        let ty = made.iter().fold(Ty::Never, |ty, (e, _)| self.t.join(&ty, &e.ty));
        let last = made.len() - 1;
        let mut code = String::new();
        for (i, (e, classes)) in made.into_iter().enumerate() {
            let e = if e.ty == Ty::Never { e } else { self.coerce(e, &ty)? };
            let ids = classes.iter().map(usize::to_string).collect::<Vec<_>>().join(" | ");
            code.push_str(&format!("{} => {},\n", if i == last { "_" } else { &ids }, e.own()));
        }
        let me = self.read_self()?;
        Ok(E::atom(format!("match {}.class_id() {{\n{code}}}", me.head()), ty))
    }

    /// The one call `super()` stands for on objects of `class`
    fn one_super(&mut self, target: Above, class: usize, name: &str, args: Vec<Arg>, offset: u32) -> R<E> {
        if let Above::Method(id) = target {
            if matches!(self.m.funcs[id].kind, FnKind::Static | FnKind::ClassMethod) {
                let own = self.m.funcs[self.cx.func].class.unwrap_or(class);
                let code = format!("{}::{}", self.rust(&Ty::Class(own)), self.impl_fn(id));
                return self.call_user(id, &code, args, offset);
            }
        }
        let me = self.read_self()?;
        match target {
            Above::Method(id) => {
                let own = self.m.funcs[self.cx.func].class.unwrap_or(class);
                let assoc = matches!(self.m.funcs[id].kind, FnKind::Static | FnKind::ClassMethod);
                let head = if assoc { format!("{}::", self.rust(&Ty::Class(own))) } else { format!("{}.", me.head()) };
                let code = format!("{head}{}", self.impl_fn(id));
                self.call_user(id, &code, args, offset)
            }
            Above::Data(b) => {
                let wanted = self.data_wanted(b);
                let (lets, codes) = self.fill(0, &wanted, args, offset)?;
                Ok(E::atom(format!("{{ {lets}{}.{}_data({}) }}", me.head(), self.class(b).name, codes.join(", ")), Ty::None))
            }
            Above::Library => {
                let library = self.class(class).library.unwrap_or_default();
                let g = super::builtins::Given::new(args, offset);
                match (library, name) {
                    ("thread", "__init__") => self.thread_set_up(&me, &g),
                    ("thread", "start") => self.start_subclass(&me, class, offset),
                    ("thread", "join" | "is_alive") => {
                        let base = E::atom(format!("{}.__library()", me.head()), Ty::Native("thread"));
                        match self.threading_method(&base, "thread", name, &g)? {
                            Some(made) => Ok(made),
                            None => self.no(offset, format!("super().{name}")),
                        }
                    }
                    // what the library's own versions do is nothing
                    ("thread", "run") | ("handler" | "stream", "setup" | "handle" | "finish") => Ok(E::atom("()", Ty::None)),
                    _ => self.no(offset, format!("super().{name}")),
                }
            }
            Above::Exception => {
                let values = args.iter().map(|a| Ok(self.arg_as(a, &Ty::Any)?.own())).collect::<R<Vec<String>>>()?;
                let code = format!("{}.exc_args().set(py::Tup::new(vec![{}]))", me.head(), values.join(", "));
                Ok(E::atom(code, Ty::None))
            }
            Above::Text => {
                let kind = self.class(class).exc_base.clone().unwrap_or_default();
                Ok(E::atom(format!("py::Str::from(py::exc_text({kind:?}, &{}.exc_args().get().0))", me.head()), Ty::Str))
            }
            Above::Plain if args.is_empty() => Ok(E::atom("()", Ty::None)),
            Above::Plain => self.no(offset, "super().__init__ with arguments that no parent takes"),
            Above::Missing | Above::Refused => self.no(offset, format!("super().{name}")),
        }
    }

    // --------------------------------------------------- constructors ----

    /// The methods `class` still has only as abstract ones
    fn abstract_left(&self, class: usize) -> Vec<String> {
        if !self.class(class).abc {
            return Vec::new();
        }
        let names = self.class(class).mro.iter().flat_map(|c| self.class(*c).methods.iter().map(|(n, _)| n.clone()));
        let names: std::collections::BTreeSet<String> = names.collect();
        let abstract_one = |name: &String| {
            for entry in &self.class(class).order {
                let Entry::User(c) = entry else {
                    if self.supplies(entry, name) {
                        return false;
                    }
                    continue;
                };
                let found = self.class(*c);
                if found.attrs.iter().any(|(n, _, _)| n == name) || found.fields.iter().any(|f| &f.name == name) {
                    return false;
                }
                if let Some(f) = self.own_method(*c, name) {
                    return self.m.abstract_methods.contains(&f);
                }
                if self.supplies(entry, name) {
                    return false;
                }
            }
            false
        };
        names.into_iter().filter(|n| abstract_one(n)).collect()
    }

    /// The fields a dataclass constructor takes, base class first
    pub fn data_fields(&self, class: usize) -> Option<Vec<(usize, usize)>> {
        if !self.lineage(class).into_iter().any(|c| self.class(c).data.is_some()) {
            return None;
        }
        let mut out: Vec<(usize, usize)> = Vec::new();
        for c in self.lineage(class).into_iter().rev().filter(|c| self.class(*c).data.is_some()) {
            for (i, f) in self.class(c).fields.iter().enumerate() {
                match out.iter().position(|(a, b)| self.class(*a).fields[*b].name == f.name) {
                    Some(at) => out[at] = (c, i),
                    None => out.push((c, i)),
                }
            }
        }
        Some(out)
    }
    fn data_wanted(&self, class: usize) -> Vec<Wanted> {
        let fields = self.data_fields(class).unwrap_or_default();
        let one = |(c, i): (usize, usize)| {
            let f = &self.class(c).fields[i];
            let owner = self.field(c, &f.name).unwrap_or(c);
            let key = (Slot::Field, owner, f.name.clone());
            Wanted { name: f.name.clone(), key, default: f.default, kind: ParamKind::Normal, data: true }
        };
        fields.into_iter().map(one).collect()
    }
    pub fn new_fn(&self, class: usize) -> String {
        let family = self.component(class);
        let taken = family.iter().any(|c| self.method(*c, "new").is_some() || self.field(*c, "new").is_some());
        if family.len() == 1 && !taken { "new".to_string() } else { format!("new_{}", self.class(class).name) }
    }

    pub fn construct(&mut self, class: usize, args: Vec<Arg>, offset: u32) -> R<E> {
        let ty = Ty::Class(class);
        if self.class(class).is_enum {
            let value = self.fact(&(Slot::Attr, class, "value".to_string()));
            let Some(a) = args.first() else { return self.no(offset, "an enum without a value") };
            let made = self.arg_as(a, &value)?;
            return Ok(E::atom(self.up(&format!("{}::by_value({})", self.rust(&ty), made.by_ref())), ty));
        }
        let left = self.abstract_left(class);
        if !left.is_empty() {
            // the arguments are still worked out, and then Python raises
            let mut lets = String::new();
            for a in &args {
                lets.push_str(&format!("let _ = {}; ", self.arg_as(a, &Ty::Any)?.own()));
            }
            let methods = left.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", ");
            let plural = if left.len() > 1 { "s" } else { "" };
            let message = format!("Can't instantiate abstract class {} without an implementation for abstract method{plural} {methods}", self.class(class).name);
            let throw = self.throw(&format!("py::Exc::new(\"TypeError\", {message:?})"));
            let made = self.rust(&ty);
            return Ok(E::atom(format!("{{ {lets}if true {{ {throw}; }} let never: {made} = unreachable!(); never }}"), ty));
        }
        self.constructed.insert(class);
        let name = format!("{}::{}", self.rust(&ty), self.new_fn(class));
        if let Some(id) = self.method(class, "__init__") {
            let made = self.call_user(id, &name, args, offset)?;
            return Ok(E { ty, ..made });
        }
        if self.data_fields(class).is_some() {
            if let Some(id) = self.method(class, "__post_init__") {
                self.calls.insert((self.cx.func, id));
            }
            let wanted = self.data_wanted(class);
            let (lets, codes) = self.fill(0, &wanted, args, offset)?;
            let call = self.up(&format!("{name}({})", codes.join(", ")));
            return Ok(E::atom(if lets.is_empty() { call } else { format!("{{ {lets}{call} }}") }, ty));
        }
        if self.class(class).exc_base.is_some() {
            let values = args.iter().map(|a| Ok(self.arg_as(a, &Ty::Any)?.own())).collect::<R<Vec<String>>>()?;
            return Ok(E::atom(self.up(&format!("{name}(vec![{}])", values.join(", "))), ty));
        }
        if let Some(base) = self.class(class).builtin_base.clone() {
            return match base.as_str() {
                "str" => {
                    let v = match args.first() {
                        Some(a) => self.arg_as(a, &Ty::Str)?.own(),
                        None => "py::s(\"\")".to_string(),
                    };
                    Ok(E::atom(self.up(&format!("{name}({v})")), ty))
                }
                "int" => {
                    let v = match args.first() {
                        Some(a) => self.arg_as(a, &Ty::Int)?.own(),
                        None => "0i64".to_string(),
                    };
                    Ok(E::atom(self.up(&format!("{name}({v})")), ty))
                }
                _ => Ok(E::atom(self.up(&format!("{name}()")), ty)),
            };
        }
        if !args.is_empty() {
            return self.no(offset, "arguments for a class without __init__");
        }
        Ok(E::atom(self.up(&format!("{name}()")), ty))
    }

    // ------------------------------------------- functions as values ----

    /// A function that is called at once and may borrow what it uses
    pub fn inline(&mut self, a: &Arg, params: &[Ty], ret: &Ty) -> R<(String, Ty)> {
        let kept = self.default_lets(a, params.len())?;
        self.inline_keeping(a, params, ret, &kept)
    }

    /// `lambda v, f=factor:` has names that are not filled by the caller
    pub fn default_lets(&mut self, a: &Arg, given: usize) -> R<String> {
        let mut lets = String::new();
        if let Some(Expr::Lambda(l)) = a.written() {
            for p in crate::model::params(&l.args).iter().skip(given) {
                if let Some(d) = p.default {
                    let made = self.value(d)?;
                    lets.push_str(&format!("let {} = {}; ", self.local_name(&p.name), made.own()));
                }
            }
        }
        Ok(lets)
    }

    /// `inline`, with the code that sets those names at the start of each call
    pub fn inline_keeping(&mut self, a: &Arg, params: &[Ty], ret: &Ty, kept: &str) -> R<(String, Ty)> {
        if let ArgValue::Done(f) = &a.value {
            return self.calling(f.clone(), params);
        }
        if let Some((first, f)) = self.made_function(a, params)? {
            let (code, ty) = self.calling(f, params)?;
            return Ok((format!("{{ {first}move {code} }}"), ty));
        }
        let Some(e) = a.written() else { return self.no(0, "this function argument") };
        let ready = self.cx.assigned.clone();
        let made = self.in_closure(|g| g.closure_body(e, params, ret));
        self.cx.assigned = ready;
        let (head, body) = made?;
        let ty = self.rust(&body.ty);
        Ok((format!("|{head}| -> py::Res<{ty}> {{ {kept}Ok({}) }}", typed(&body)), body.ty))
    }

    /// A function made by a call, as `partial(...)` is: the code that makes it
    /// once, and the value to call. `params` are what it will be called with
    pub fn made_function(&mut self, a: &Arg, params: &[Ty]) -> R<Option<(String, E)>> {
        let Some(e @ Expr::Call(_)) = a.written() else { return Ok(None) };
        let made = self.expr(e, &Ty::Func(params.to_vec(), Box::new(Ty::Unknown)))?;
        if !matches!(self.t.see(&made.ty), Ty::Func(..)) {
            return Ok(None);
        }
        let f = self.temp("made");
        Ok(Some((format!("let {f} = {}; ", made.own()), E::place(f, made.ty))))
    }

    /// A closure that calls the function held in `f`
    fn calling(&mut self, f: E, params: &[Ty]) -> R<(String, Ty)> {
        let names: Vec<String> = params.iter().map(|_| self.temp("p")).collect();
        let head: Vec<String> = names.iter().zip(params).map(|(n, t)| format!("{n}: {}", self.rust(t))).collect();
        let args = names.iter().zip(params).map(|(n, t)| Arg::done(E::place(n.clone(), self.t.see(t)))).collect();
        let body = self.in_closure(|g| g.call_value(f, args, 0))?;
        let ty = self.rust(&body.ty);
        Ok((format!("|{}| -> py::Res<{ty}> {{ Ok({}) }}", head.join(", "), typed(&body)), body.ty))
    }

    /// The parameters and result of a lambda or of a named function
    fn closure_body(&mut self, e: X, params: &[Ty], ret: &Ty) -> R<(String, E)> {
        if let Expr::Lambda(l) = e {
            let named = crate::model::params(&l.args);
            if named.len() < params.len() {
                return self.no(at(e), "a lambda with this many parameters");
            }
            let mut layer = HashMap::new();
            let mut head = Vec::new();
            for (p, ty) in named.iter().zip(params) {
                let code = self.local_name(&p.name);
                head.push(format!("{code}: {}", self.rust(ty)));
                layer.insert(p.name.clone(), (code, self.t.see(ty)));
            }
            // Extra parameters with defaults keep the value they have now
            for p in &named[params.len()..] {
                let Some(d) = p.default else { return self.no(at(e), "a lambda with this many parameters") };
                let made = self.value(d)?;
                layer.insert(p.name.clone(), (self.local_name(&p.name), made.ty));
            }
            let names: Vec<String> = layer.keys().cloned().collect();
            let mark = self.cx.narrow.clone();
            self.forget(&names);
            self.cx.layers.push(layer);
            let body = self.expr(&l.body, ret);
            self.cx.layers.pop();
            self.cx.narrow = mark;
            return Ok((head.join(", "), body?));
        }
        let names: Vec<String> = params.iter().map(|_| self.temp("p")).collect();
        let args = names.iter().zip(params).map(|(n, t)| Arg::done(E::place(n.clone(), self.t.see(t)))).collect();
        let head: Vec<String> = names.iter().zip(params).map(|(n, t)| format!("{n}: {}", self.rust(t))).collect();
        let body = self.call_with(e, e, args, ret)?;
        Ok((head.join(", "), body))
    }

    /// What kind of function an expression names, when nothing says what is wanted
    fn signature(&mut self, e: X) -> R<(Vec<Ty>, Ty)> {
        let site = e as *const Expr as usize;
        if let Expr::Lambda(l) = e {
            let count = crate::model::params(&l.args).iter().filter(|p| p.default.is_none()).count();
            return Ok(((0..count).map(|i| self.t.site(site, i)).collect(), self.t.site(site, 100)));
        }
        let mut id = name_of(e).and_then(|n| self.m.top_funcs.get(n).copied());
        if let Expr::Attribute(a) = e {
            let obj = self.value(&a.value)?;
            match self.t.see(&obj.ty) {
                Ty::Class(c) | Ty::Type(c) => id = self.method(c, a.attr.as_str()),
                Ty::Unknown => return Ok((Vec::new(), Ty::Unknown)),
                _ => {}
            }
        }
        let class = name_of(e).and_then(|n| self.m.class_ids.get(n).copied());
        let init = class.and_then(|c| self.method(c, "__init__"));
        let Some(f) = id.or(init) else {
            return self.no(at(e), format!("using {} as a value", dotted(e).unwrap_or("this function".into())));
        };
        let params: Vec<Ty> = self.m.funcs[f].params.iter().map(|p| self.fact(&local(f, &p.name))).collect();
        let ret = class.map_or_else(|| self.fact(&(Slot::Return, f, String::new())), Ty::Class);
        Ok((params, ret))
    }

    /// A function stored in a variable, field or container
    pub fn func_value(&mut self, e: X, want: &Ty) -> R<E> {
        let wanted = match self.t.see(want) {
            Ty::Opt(inner) => self.t.see(&inner),
            other => other,
        };
        let (mut params, ret) = match wanted {
            Ty::Func(p, r) => (p, *r),
            _ => self.signature(e)?,
        };
        // a function whose annotations say something else than the others that
        // share the place: what is passed there can then be anything
        let named = name_of(e).filter(|n| !self.is_variable(n)).and_then(|n| self.m.top_funcs.get(n).copied());
        if let Some(id) = named {
            let own: Vec<(String, bool)> = self.m.funcs[id].params.iter().map(|p| (p.name.clone(), p.ann.is_some())).collect();
            for ((name, annotated), wanted) in own.iter().zip(params.iter_mut()) {
                let has = self.fact(&local(id, name));
                if *annotated && !matches!(self.t.see(wanted), Ty::Unknown | Ty::Any) && !self.fits(&has, wanted) {
                    *wanted = Ty::Any;
                }
            }
        }
        let ty = Ty::Func(params.clone(), Box::new(ret.clone()));
        let names = names_in(e);
        let written = self.capture(&names, |g| {
            let (head, body) = g.in_closure(|g| g.closure_body(e, &params, &g.t.see(&ret)))?;
            let body = g.in_closure(|g| g.put_made(body, &ret))?;
            Ok((head, typed(&body)))
        });
        let (made, clones) = match written {
            Ok(written) => written,
            // while types are still being learned this must not stop what
            // comes after it, which may be what shows its type
            Err(_) if !self.strict => return Ok(E::atom("()", ty)),
            Err(e) => return Err(e),
        };
        let mut first = clones;
        if let Expr::Lambda(l) = e {
            for p in crate::model::params(&l.args).iter().skip(params.len()) {
                if let Some(d) = p.default {
                    let made = self.value(d)?;
                    first.push_str(&format!("let {} = {}; ", self.local_name(&p.name), typed(&made)));
                }
            }
            for p in crate::model::params(&l.args).iter().skip(params.len()) {
                // Each call needs its own copy of a kept value
                first.push_str(&format!("let {0} = {0}.clone(); ", self.local_name(&p.name)));
            }
        }
        let (head, body) = made;
        let (shape, gives) = (self.rust(&ty), self.rust(&ret));
        Ok(E::atom(format!("{{ {first}std::rc::Rc::new(move |{head}| -> py::Res<{gives}> {{ Ok({body}) }}) as {shape} }}"), ty))
    }

    /// Write a function that outlives this moment: gives copies of what it uses
    pub fn capture<T>(&mut self, names: &[String], f: impl FnOnce(&mut Gen) -> R<T>) -> R<(T, String)> {
        let mut clones = String::new();
        let mut uses_self = false;
        let own_self = self.m.funcs[self.cx.func].self_name.clone().unwrap_or("self".to_string());
        for name in names {
            if *name == own_self && !self.cx.me.is_empty() {
                uses_self = true;
                continue;
            }
            if let Some((code, _)) = self.cx.layers.iter().rev().find_map(|l| l.get(name)) {
                clones.push_str(&format!("let {code} = {code}.clone(); "));
                continue;
            }
            let Some(func) = self.owner(name) else { continue };
            if func == 0 && (self.cx.func != 0 || self.m.shared_globals.contains(name)) {
                continue;
            }
            let ready = func != self.cx.func || self.cx.assigned.as_ref().is_none_or(|a| a.contains(name));
            let changes = self.m.funcs[func].names.get(name).is_some_and(|l| l.sets > 1);
            if !ready || changes || self.maybe.contains(&(func, name.clone())) {
                self.note_shared(func, name);
            }
            let code = self.local_name(name);
            clones.push_str(&format!("let {code} = {code}.clone(); "));
        }
        let me = self.cx.me.clone();
        if uses_self {
            clones.push_str(&format!("let this = {me}.clone(); "));
            self.cx.me = "this".to_string();
        }
        let out = f(self);
        self.cx.me = me;
        Ok((out?, clones))
    }
}
