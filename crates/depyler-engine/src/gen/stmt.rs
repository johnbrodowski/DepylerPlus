//! Statements and function bodies
use super::call::Arg;
use crate::model::never_true;
use super::expr::{op_text, too_big, typed};
use super::names::ident;
use super::*;
use rustpython_parser::ast::{self, Ranged};

pub type State = Option<HashSet<String>>;

pub fn join_states(a: State, b: State) -> State {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(a), Some(b)) => Some(a.intersection(&b).cloned().collect()),
    }
}

fn start(s: &Stmt) -> u32 {
    s.range().start().into()
}

fn target_paths(e: &Expr, out: &mut Vec<String>) {
    match e {
        Expr::Name(_) | Expr::Attribute(_) => out.extend(dotted(e)),
        Expr::Subscript(s) => out.extend(dotted(&s.value)),
        Expr::Tuple(t) => t.elts.iter().for_each(|x| target_paths(x, out)),
        Expr::List(t) => t.elts.iter().for_each(|x| target_paths(x, out)),
        Expr::Starred(s) => target_paths(&s.value, out),
        _ => {}
    }
}

/// Everything given a new value somewhere in these statements
pub fn changed_names(body: &[Stmt], out: &mut Vec<String>) {
    for s in body {
        match s {
            Stmt::Assign(x) => x.targets.iter().for_each(|t| target_paths(t, out)),
            Stmt::AugAssign(x) => target_paths(&x.target, out),
            Stmt::AnnAssign(x) => target_paths(&x.target, out),
            Stmt::For(x) => {
                target_paths(&x.target, out);
                changed_names(&x.body, out);
                changed_names(&x.orelse, out);
            }
            Stmt::While(x) => {
                changed_names(&x.body, out);
                changed_names(&x.orelse, out);
            }
            Stmt::If(x) => {
                changed_names(&x.body, out);
                changed_names(&x.orelse, out);
            }
            Stmt::With(x) => changed_names(&x.body, out),
            Stmt::Try(x) => {
                changed_names(&x.body, out);
                for ast::ExceptHandler::ExceptHandler(h) in &x.handlers {
                    changed_names(&h.body, out);
                }
                changed_names(&x.orelse, out);
                changed_names(&x.finalbody, out);
            }
            _ => {}
        }
    }
}

/// The expressions a simple statement evaluates
fn simple_parts(s: &'static Stmt) -> Vec<X> {
    match s {
        Stmt::Expr(x) => vec![&x.value],
        Stmt::Assign(x) => std::iter::once(&*x.value).chain(&x.targets).collect(),
        Stmt::AugAssign(x) => vec![&x.value, &x.target],
        Stmt::AnnAssign(x) => x.value.as_deref().into_iter().collect(),
        _ => Vec::new(),
    }
}

impl Gen {
    // ---------------------------------------------------------- blocks ----

    pub fn block(&mut self, body: Body) -> R<String> {
        let (Some(first), Some(last)) = (body.first(), body.last()) else { return Ok(String::new()) };
        self.cx.blocks.push((start(first), end(last)));
        let saved = self.cx.narrow.clone();
        let out = self.statements(body);
        self.cx.blocks.pop();
        self.cx.narrow = saved;
        let mut names = Vec::new();
        changed_names(body, &mut names);
        self.forget(&names);
        out
    }

    fn statements(&mut self, body: Body) -> R<String> {
        let mut out = String::new();
        for s in body {
            let depth = (self.cx.frames.len(), self.cx.layers.len(), self.cx.blocks.len(), self.cx.exc.len(), self.breaks.len());
            match self.stmt(s) {
                Ok(code) if code.is_empty() => {}
                Ok(code) => {
                    out.push_str(&code);
                    out.push('\n');
                }
                Err(mut err) => {
                    if err.offset == 0 {
                        err.offset = start(s);
                    }
                    if self.strict {
                        return Err(err);
                    }
                    // Still learning types: leave this statement for a later pass
                    self.cx.frames.truncate(depth.0);
                    self.cx.layers.truncate(depth.1);
                    self.cx.blocks.truncate(depth.2);
                    self.cx.exc.truncate(depth.3);
                    self.breaks.truncate(depth.4);
                }
            }
            if simple_parts(s).into_iter().any(has_call) {
                self.after_call();
            }
        }
        Ok(out)
    }

    /// A call may have changed anything another name can reach
    fn after_call(&mut self) {
        let facts = std::mem::take(&mut self.cx.narrow);
        self.cx.narrow = facts
            .into_iter()
            .filter(|(path, ty)| {
                let local = !path.contains(['.', '[']) && self.owner(path).is_some_and(|f| f != 0 && !self.shared.contains(&(f, path.clone())));
                local || matches!(ty, Ty::Class(_))
            })
            .collect();
    }

    fn stmt(&mut self, s: &'static Stmt) -> R<String> {
        match s {
            Stmt::Expr(x) => self.expr_stmt(&x.value),
            Stmt::Assign(x) => self.assign_stmt(&x.targets, &x.value),
            Stmt::AnnAssign(x) => self.ann_assign(x),
            Stmt::AugAssign(x) => self.aug_assign(x),
            Stmt::Return(x) => self.return_stmt(x.value.as_deref()),
            Stmt::If(x) => self.if_stmt(x),
            Stmt::While(x) => self.while_stmt(x),
            Stmt::For(x) => self.for_stmt(x, end(s)),
            Stmt::Break(_) => self.jump(true, start(s)),
            Stmt::Continue(_) => self.jump(false, start(s)),
            Stmt::Raise(x) => self.raise(x),
            Stmt::Try(x) => self.try_stmt(x, s),
            Stmt::With(x) => self.with_stmt(x, end(s)),
            Stmt::Assert(x) => self.assert_stmt(x),
            Stmt::Delete(x) => self.delete(x),
            Stmt::FunctionDef(_) => self.def_stmt(s),
            Stmt::ClassDef(_) => self.class_stmt(s),
            Stmt::Pass(_) | Stmt::Global(_) | Stmt::Nonlocal(_) | Stmt::Import(_) | Stmt::ImportFrom(_) => Ok(String::new()),
            _ => self.no(start(s), "this kind of statement"),
        }
    }

    fn expr_stmt(&mut self, e: X) -> R<String> {
        match e {
            Expr::Constant(_) => Ok(String::new()),
            Expr::YieldFrom(y) => self.yield_from(&y.value, at(e)),
            Expr::IfExp(i) => {
                let test = self.cond(&i.test)?;
                let (yes, no) = self.learn(&i.test)?;
                let a = self.with_facts(yes, |g| g.expr_stmt(&i.body))?;
                let b = self.with_facts(no, |g| g.expr_stmt(&i.orelse))?;
                Ok(format!("if {test} {{ {a} }} else {{ {b} }}"))
            }
            _ => {
                let made = self.value(e)?;
                Ok(match made.kind {
                    Kind::Place | Kind::Ref => format!("let _ = &{};", made.code),
                    _ => format!("{};", made.code),
                })
            }
        }
    }

    fn yield_from(&mut self, source: X, offset: u32) -> R<String> {
        let Some(out) = self.cx.yields.clone() else { return self.no(offset, "yield here") };
        self.header = true;
        let (items, ty) = self.iter(source)?;
        let Ty::Iter(item) = self.fact(&(Slot::Return, self.cx.func, String::new())) else { return Ok(String::new()) };
        let v = self.temp("item");
        let made = self.put_made(E::place(v.clone(), ty), &item)?;
        let check = self.check_generator();
        let give = self.up(&format!("{out}.give({}).await", made.own()));
        Ok(format!("for {v} in {items} {{ {give}; }}{check}"))
    }

    // ----------------------------------------------------- assignments ----

    fn is_global(&self, name: &str) -> bool {
        self.m.shared_globals.contains(name) || self.m.written_globals.contains(name)
    }

    /// The function that owns the variable an assignment changes; 0 is the module
    fn target_owner(&self, name: &str) -> usize {
        let f = &self.m.funcs[self.cx.func];
        if f.names.contains_key(name) {
            return self.cx.func;
        }
        if f.globals.contains(name) {
            return 0;
        }
        self.owner(name).unwrap_or(0)
    }

    /// Whether the variable can be declared right where it first gets a value
    fn can_inline(&self, name: &str, offset: u32) -> bool {
        let f = &self.m.funcs[self.cx.func];
        let Some(l) = f.names.get(name) else { return false };
        let id = (self.cx.func, name.to_string());
        !self.cx.inline.contains(name)
            && !self.shared.contains(&id)
            && !self.maybe.contains(&id)
            && !f.params.iter().any(|p| p.name == name)
            && !(self.cx.func == 0 && self.is_global(name))
            && l.first == offset
            && self.cx.blocks.last().is_some_and(|(_, end)| l.last < *end)
            && !self.keeps_open(name)
    }

    /// In a program with sockets or databases a variable may hold one, directly or inside
    /// something, and Python keeps that open until the function ends, not just
    /// to the end of the block that last used it
    fn keeps_open(&self, name: &str) -> bool {
        let sockets = self.threaded() || self.m.imports.values().any(|p| p == "socket" || p.starts_with("socket.") || p == "sqlite3" || p.starts_with("sqlite3.") || p.starts_with("urllib"));
        sockets && !self.fact(&local(self.cx.func, name)).is_copy()
    }

    pub fn assign_name(&mut self, name: &str, value: E, offset: u32, walrus: bool) -> R<String> {
        self.forget(&[name.to_string()]);
        let owner = self.target_owner(name);
        if owner == 0 && self.is_global(name) {
            let key = Self::global_key(name);
            let made = self.store(&key, value)?;
            if self.consts.contains(name) {
                return Ok(String::new());
            }
            return Ok(format!("py::set_global(&G_{name}, {});", typed(&made)));
        }
        let key = local(owner, name);
        let made = self.store(&key, value)?;
        let code = self.local_name(name);
        let id = (owner, name.to_string());
        let inline = !walrus && owner == self.cx.func && self.can_inline(name, offset);
        if owner == self.cx.func {
            if let Some(ready) = &mut self.cx.assigned {
                ready.insert(name.to_string());
            }
        }
        if self.shared.contains(&id) {
            return Ok(format!("{code}.set({});", made.own()));
        }
        if self.maybe.contains(&id) {
            return Ok(format!("{code} = Some({});", typed(&made)));
        }
        if inline {
            self.cx.inline.insert(name.to_string());
            let ty = self.rust(&self.fact(&key));
            return Ok(format!("let mut {code}: {ty} = {};", made.own()));
        }
        Ok(format!("{code} = {};", made.own()))
    }

    /// What type the target already is, to shape the value built for it
    fn hint_for(&mut self, target: X) -> Ty {
        let known = |g: &Gen, key: Key| g.facts.get(&key).cloned().unwrap_or(Ty::Unknown);
        match target {
            Expr::Name(n) => {
                let name = n.id.as_str();
                let owner = self.target_owner(name);
                if owner == 0 && self.is_global(name) { known(self, Self::global_key(name)) } else { known(self, local(owner, name)) }
            }
            Expr::Attribute(a) => {
                let Ok(obj) = self.value(&a.value) else { return Ty::Unknown };
                match self.t.see(&obj.ty) {
                    Ty::Class(c) => match self.field(c, a.attr.as_str()) {
                        Some(owner) => known(self, (Slot::Field, owner, a.attr.to_string())),
                        None => Ty::Unknown,
                    },
                    _ => Ty::Unknown,
                }
            }
            Expr::Subscript(s) => {
                if matches!(&*s.slice, Expr::Slice(_)) {
                    return Ty::Unknown;
                }
                let Ok(obj) = self.value(&s.value) else { return Ty::Unknown };
                match self.t.see(&obj.ty) {
                    Ty::List(t) | Ty::Deque(t) | Ty::Dict(_, t) => self.t.see(&t),
                    _ => Ty::Unknown,
                }
            }
            _ => Ty::Unknown,
        }
    }

    fn assign_stmt(&mut self, targets: &'static [Expr], value: X) -> R<String> {
        if self.cx.func == 0
            && targets.iter().any(|t| name_of(t).is_some_and(|n| self.m.aliases.contains_key(n) || self.m.class_ids.contains_key(n)))
        {
            return Ok(String::new());
        }
        if let [target] = targets {
            if let Some(done) = self.set_row_factory(target, value)? {
                return Ok(done);
            }
        }
        let made = match (&targets[0], value) {
            // `a, b = 0, 1 << 63`: each item has to see the slot it is headed for
            (Expr::Tuple(to), Expr::Tuple(from)) if targets.len() == 1 && to.elts.len() == from.elts.len() && from.elts.iter().any(too_big) => {
                let mut items = Vec::new();
                for (slot, item) in to.elts.iter().zip(&from.elts) {
                    let hint = self.hint_for(slot);
                    items.push(self.stored(item, &hint)?);
                }
                self.make_tuple(&items)
            }
            _ => {
                let hint = self.hint_for(&targets[0]);
                // `x = y = ...` has more than one slot, so no one of them decides
                if targets.len() == 1 { self.stored(value, &hint)? } else { self.expr(value, &hint)? }
            }
        };
        if let [target] = targets {
            return self.assign_to(target, made);
        }
        let v = self.temp("v");
        let mut out = format!("let {v} = {};\n", typed(&made));
        for target in targets {
            out.push_str(&self.assign_to(target, E::place(v.clone(), made.ty.clone()))?);
            out.push('\n');
        }
        out.push_str(&self.let_go(&v, &made.ty));
        Ok(out)
    }

    pub fn assign_to(&mut self, target: X, value: E) -> R<String> {
        match target {
            Expr::Name(n) => self.assign_name(n.id.as_str(), value, at(target), false),
            // the default for servers made from now on
            Expr::Attribute(_) if self.server_default(target) => {
                let value = self.coerce(value, &Ty::Bool)?;
                Ok(format!("py::server::set_reuse_default({});", value.own()))
            }
            Expr::Attribute(a) => {
                let obj = self.value(&a.value)?;
                if let Some(path) = dotted(target) {
                    self.forget(&[path]);
                }
                self.assign_attr(obj, a.attr.as_str(), value, at(target))
            }
            Expr::Subscript(s) if self.environ_read(&s.value).is_some() => {
                let key = self.as_type(&s.slice, &Ty::Str)?;
                let value = self.coerce(value, &Ty::Str)?;
                let (key, value) = (typed(&key), typed(&value));
                let v = self.temp("v");
                Ok(self.up(&format!("{{ let {v} = {value}; py::files::environ_set(&{key}, &{v}) }}")) + ";\n")
            }
            Expr::Subscript(s) => {
                let obj = self.value(&s.value)?;
                let obj = self.unopt(obj);
                if let Some(path) = dotted(&s.value) {
                    self.forget_parts(&path);
                }
                self.assign_item(obj, &s.slice, value)
            }
            Expr::Tuple(t) => self.unpack(&t.elts, value, at(target)),
            Expr::List(t) => self.unpack(&t.elts, value, at(target)),
            _ => self.no(at(target), "assigning to this"),
        }
    }

    fn forget_parts(&mut self, path: &str) {
        self.cx.narrow.retain(|(p, _)| !p.strip_prefix(path).is_some_and(|rest| rest.starts_with('[')));
    }

    pub fn assign_attr(&mut self, obj: E, name: &str, value: E, offset: u32) -> R<String> {
        match self.t.see(&obj.ty) {
            Ty::Unknown => Ok(format!("let _ = {};", value.own())),
            Ty::Opt(inner) => {
                let some = self.up(&format!("py::of_none({}, {name:?})", obj.own()));
                self.assign_attr(E::atom(some, *inner), name, value, offset)
            }
            Ty::Class(c) => {
                if let Some(code) = self.assign_by_class(&obj, c, name, &value, offset)? {
                    return Ok(code);
                }
                if let Some(id) = self.method(c, &format!("{name}=")) {
                    let made = self.call_method(obj, c, name, id, vec![Arg::done(value)], offset)?;
                    return Ok(format!("{};", made.code));
                }
                if self.class(c).is_enum {
                    return self.no(offset, "changing an enum member");
                }
                match (self.class(c).library, name) {
                    (Some("thread"), "name" | "daemon") => {
                        let me = format!("{}.__library()", obj.head());
                        return self.set_threading(&me, "thread", name, value, offset);
                    }
                    (Some("handler" | "stream"), "request" | "client_address" | "server" | "rfile" | "wfile") => {
                        return self.no(offset, format!("changing a request handler's {name}"));
                    }
                    _ => {}
                }
                let owner = self.declare_field(c, name);
                let key = (Slot::Field, owner, name.to_string());
                let made = self.store(&key, value)?;
                Ok(format!("{}.set({});", self.field_cell(&obj, owner, name), made.own()))
            }
            Ty::Type(c) => {
                let Some(owner) = self.attr_owner(c, name) else { return self.no(offset, format!("a new class attribute {name}")) };
                // Python gives the subclass an attribute of its own, and the
                // other class keeps its value
                if owner != c && self.shadows.insert((c, name.to_string())) {
                    self.t.changed = true;
                }
                let key = (Slot::Attr, owner, name.to_string());
                let made = self.store(&key, value)?;
                Ok(format!("py::set_global(&{}, {});", self.attr_static(c, name), made.own()))
            }
            Ty::Ext(path) => self.layer_set(obj, &path, name, value, offset),
            Ty::Native(kind @ ("thread" | "server")) => self.set_threading(&obj.head(), kind, name, value, offset),
            Ty::Native(kind @ ("web request" | "web opener")) => self.set_web(&obj, kind, name, value, offset),
            Ty::Native("sqlite connection" | "sqlite cursor") => self.set_sqlite(&obj, name, value, offset),
            other => self.no(offset, format!("setting an attribute on {}", self.show(&other))),
        }
    }

    /// Setting a name that is a property on some of the classes the object
    /// may be of and a plain attribute on others
    fn assign_by_class(&mut self, obj: &E, c: usize, name: &str, value: &E, offset: u32) -> R<Option<String>> {
        let setter = format!("{name}=");
        let how = |g: &Gen, d: usize| match g.method(d, &setter) {
            Some(id) => (Some(g.canon(id)), false),
            None => (None, matches!(g.member_shape(d, name), Shape::Property(_))),
        };
        let mut groups: Vec<((Option<usize>, bool), Vec<usize>)> = Vec::new();
        for d in self.family(c) {
            let way = how(self, d);
            match groups.iter_mut().find(|(w, _)| *w == way) {
                Some((_, classes)) => classes.push(d),
                None => groups.push((way, vec![d])),
            }
        }
        if groups.len() < 2 || groups.iter().all(|((s, _), _)| s.is_some()) {
            return Ok(None);
        }
        let held = self.temp("v");
        let first = format!("let {held} = {};\n", value.own());
        let value = E::place(held, value.ty.clone());
        let groups = groups.into_iter().map(|(_, classes)| classes).collect();
        let made = self.by_class_of(obj.clone(), groups, |gen, one, d| {
            let code = if let Some(id) = gen.method(d, &setter) {
                format!("{{ {}; }}", gen.call_method(one, d, name, id, vec![Arg::done(value.clone())], offset)?.code)
            } else if matches!(gen.member_shape(d, name), Shape::Property(_)) {
                let message = format!("property '{name}' of '{}' object has no setter", gen.class(d).name);
                let throw = gen.throw(&format!("py::Exc::new(\"AttributeError\", {message:?})"));
                format!("{{ {throw}; }}")
            } else {
                let owner = gen.declare_field(d, name);
                let made = gen.store(&(Slot::Field, owner, name.to_string()), value.clone())?;
                format!("{{ {}.set({}); }}", gen.field_cell(&one, owner, name), made.own())
            };
            Ok(E::atom(code, Ty::None))
        })?;
        Ok(Some(format!("{first}{}", made.code)))
    }

    pub fn assign_item(&mut self, obj: E, slice: X, value: E) -> R<String> {
        let offset = at(slice);
        match self.t.see(&obj.ty) {
            Ty::Unknown => Ok(format!("let _ = {};", value.own())),
            Ty::List(t) | Ty::Deque(t) => {
                if let Expr::Slice(s) = slice {
                    if s.step.is_some() {
                        return self.no(offset, "assigning to a stepped slice");
                    }
                    let (a, b) = (self.bound(s.lower.as_deref())?, self.bound(s.upper.as_deref())?);
                    let (code, ty) = self.iter_of(value, offset)?;
                    let items = self.convert_items(code, &ty, &t)?;
                    return Ok(format!("{{ let v: Vec<_> = {items}.collect(); {}.put_slice({a}, {b}, v); }}", obj.head()));
                }
                let made = self.put_made(value, &t)?;
                let v = self.temp("v");
                let i = self.as_type(slice, &Ty::Int)?;
                let put = self.up(&format!("{}.put({}, {v})", obj.head(), i.own()));
                Ok(format!("{{ let {v} = {}; {put}; }}", typed(&made)))
            }
            Ty::Native("bytearray") => {
                if let Expr::Slice(s) = slice {
                    if s.step.is_some() {
                        return self.no(offset, "assigning to a stepped slice");
                    }
                    let (a, b) = (self.bound(s.lower.as_deref())?, self.bound(s.upper.as_deref())?);
                    let data = self.held_bytes(value)?;
                    let v = self.temp("v");
                    return Ok(format!("{{ let {v} = {}; {}.put_slice({a}, {b}, &{v}); }}", data.own(), obj.head()));
                }
                let made = self.coerce(value, &Ty::Int)?;
                let v = self.temp("v");
                let i = self.as_type(slice, &Ty::Int)?;
                let put = self.up(&format!("{}.put({}, {v})", obj.head(), i.own()));
                Ok(format!("{{ let {v} = {}; {put}; }}", made.own()))
            }
            Ty::Dict(k, val) => {
                let made = self.put_made(value, &val)?;
                let v = self.temp("v");
                let key = self.put(slice, &k)?;
                let key = self.as_key(key, &k);
                Ok(format!("{{ let {v} = {}; {}.put({}, {v}); }}", typed(&made), obj.head(), typed(&key)))
            }
            Ty::Any => {
                let made = self.coerce(value, &Ty::Any)?;
                let v = self.temp("v");
                let key = self.as_type(slice, &Ty::Any)?;
                let put = self.up(&format!("{}.put({}, {v})", obj.head(), key.by_ref()));
                Ok(format!("{{ let {v} = {}; {put}; }}", made.own()))
            }
            Ty::Class(c) if self.method(c, "__setitem__").is_some() => {
                let id = self.method(c, "__setitem__").unwrap_or(0);
                let key = self.value(slice)?;
                let made = self.call_method(obj, c, "__setitem__", id, vec![Arg::done(key), Arg::done(value)], offset)?;
                Ok(format!("{};", made.code))
            }
            Ty::Class(c) if self.class(c).builtin_base.is_some() => {
                let base = self.class(c).builtin_base.clone().unwrap_or_default();
                match base.as_str() {
                    "dict" => {
                        let k = self.as_type(slice, &Ty::Any)?;
                        let v = self.coerce(value, &Ty::Any)?;
                        Ok(format!("{}.__inner().put({}, {});", obj.head(), k.own(), v.own()))
                    }
                    "list" => {
                        let i = self.as_type(slice, &Ty::Int)?;
                        let v = self.coerce(value, &Ty::Any)?;
                        Ok(format!("{};", self.up(&format!("{}.__inner().set({}, {})", obj.head(), i.own(), v.own()))))
                    }
                    _ => self.no(offset, format!("assigning into {}", self.class(c).name)),
                }
            }
            other => self.no(offset, format!("assigning into {}", self.show(&other))),
        }
    }

    /// Release a temporary once it has been assigned from: Python closes a
    /// socket or file when its last variable lets go of it
    fn let_go(&self, temp: &str, ty: &Ty) -> String {
        if self.full(ty).is_copy() {
            String::new()
        } else {
            format!("drop({temp});\n")
        }
    }

    /// A temporary that is assigned from once and then let go of. A container
    /// is moved out of it, so that it arrives with nothing else holding it
    fn spent(&self, temp: String, ty: &Ty) -> E {
        if super::convert::holds_mutable(&self.full(ty)) {
            E::atom(temp, ty.clone())
        } else {
            E::place(temp, ty.clone())
        }
    }

    fn unpack(&mut self, elts: &'static [Expr], value: E, offset: u32) -> R<String> {
        let star = elts.iter().position(|e| matches!(e, Expr::Starred(_)));
        let ty = self.t.see(&value.ty);
        let mut out = String::new();
        if let (None, Ty::Tuple(items)) = (star, &ty) {
            if items.len() == elts.len() {
                let names: Vec<String> = elts.iter().map(|_| self.temp("v")).collect();
                let comma = if names.len() == 1 { "," } else { "" };
                out = format!("let ({}{comma}) = {};\n", names.join(", "), value.own());
                for ((e, name), t) in elts.iter().zip(names).zip(items) {
                    let from = self.spent(name.clone(), t);
                    let moved = from.kind == Kind::Atom;
                    out.push_str(&self.assign_to(e, from)?);
                    out.push('\n');
                    if !moved {
                        out.push_str(&self.let_go(&name, t));
                    }
                }
                return Ok(out);
            }
            return self.no(offset, "unpacking a tuple of another size");
        }
        if let (None, Ty::Class(c)) = (star, &ty) {
            if self.class(*c).is_namedtuple {
                let field_names: Vec<String> = self.class(*c).fields.iter().map(|f| f.name.clone()).collect();
                if field_names.len() == elts.len() {
                    let v = self.temp("nt");
                    out = format!("let {v} = {};\n", value.own());
                    for (e, fname) in elts.iter().zip(&field_names) {
                        let fval = self.read_field(&E::place(v.clone(), ty.clone()), *c, fname)?;
                        out.push_str(&self.assign_to(e, fval)?);
                        out.push('\n');
                    }
                    out.push_str(&self.let_go(&v, &ty));
                    return Ok(out);
                }
                return self.no(offset, "unpacking a namedtuple of another size");
            }
        }
        if ty == Ty::Unknown {
            for e in elts {
                let e = if let Expr::Starred(s) = e { &*s.value } else { e };
                out.push_str(&self.assign_to(e, E::unknown())?);
            }
            return Ok(out);
        }
        let (items, one) = match star {
            Some(_) if ty != Ty::Any => self.iter_of(value, offset)?,
            _ => self.unpack_from(value, offset)?,
        };
        if let Some(star) = star {
            let all = self.temp("all");
            let after = elts.len() - star - 1;
            let text = format!("format!(\"not enough values to unpack (expected at least {}, got {{}})\", {all}.length())", elts.len() - 1);
            let short = self.throw(&format!("py::Exc::new(\"ValueError\", &{text})"));
            let raise = self.up("py::pending()");
            out = format!("let {all} = py::List::collect({items});\n{raise};\nif {all}.length() < {} {{ {short}; }}\n", elts.len() - 1);
            for (i, e) in elts.iter().enumerate() {
                let (target, made) = match e {
                    Expr::Starred(s) => {
                        let code = self.up(&format!("{all}.slice(Some({star}), Some({all}.length() - {after}), None)"));
                        (&*s.value, E::atom(code, list(one.clone())))
                    }
                    _ => {
                        let at = if i < star { i as i64 } else { i as i64 - elts.len() as i64 };
                        (e, E::atom(self.up(&format!("{all}.at({at})")), one.clone()))
                    }
                };
                out.push_str(&self.assign_to(target, made)?);
                out.push('\n');
            }
            out.push_str(&format!("drop({all});\n"));
            return Ok(out);
        }
        let it = self.temp("it");
        let unpack = self.up(&format!("py::unpack({items}, {})", elts.len()));
        out = format!("let mut {it} = {unpack};\n");
        for e in elts {
            let v = self.temp("v");
            out.push_str(&format!("let {v} = {it}.next().unwrap();\n"));
            let from = self.spent(v.clone(), &one);
            let moved = from.kind == Kind::Atom;
            out.push_str(&self.assign_to(e, from)?);
            out.push('\n');
            if !moved {
                out.push_str(&self.let_go(&v, &one));
            }
        }
        out.push_str(&format!("drop({it});\n"));
        Ok(out)
    }

    fn ann_assign(&mut self, x: &'static ast::StmtAnnAssign) -> R<String> {
        if self.cx.func == 0 && name_of(&x.target).is_some_and(|n| self.m.aliases.contains_key(n)) {
            return Ok(String::new());
        }
        let ty = self.annotation(&x.annotation)?;
        match &*x.target {
            Expr::Name(n) => {
                let name = n.id.as_str();
                let owner = self.target_owner(name);
                let key = if owner == 0 && self.is_global(name) { Self::global_key(name) } else { local(owner, name) };
                self.fix(key, ty.clone());
            }
            Expr::Attribute(a) => {
                let obj = self.value(&a.value)?;
                if let Ty::Class(c) = self.t.see(&obj.ty) {
                    let owner = self.declare_field(c, a.attr.as_str());
                    self.fix((Slot::Field, owner, a.attr.to_string()), ty.clone());
                }
            }
            _ => {}
        }
        let Some(value) = &x.value else { return Ok(String::new()) };
        let made = self.stored(value, &ty)?;
        let made = self.coerce(made, &ty)?;
        self.assign_to(&x.target, made)
    }

    /// Changes that happen to the object itself, so other names see them
    fn in_place(&mut self, cur: &E, op: &str, value: X) -> R<Option<String>> {
        Ok(Some(match (self.t.see(&cur.ty), op) {
            (Ty::List(t) | Ty::Deque(t), "+") => {
                let items = self.iter_as(value, &t)?;
                format!("{}.extend({items});", cur.head())
            }
            (Ty::Native("bytearray"), "+") => {
                let made = self.expr(value, &Ty::Bytes)?;
                let data = self.held_bytes(made)?;
                let (a, v) = (self.temp("a"), self.temp("v"));
                format!("{{ let ({a}, {v}) = ({}.clone(), {}); {a}.extend(&{v}); }}", cur.head(), data.own())
            }
            (Ty::Set(t), "|") => {
                let items = self.iter_as(value, &t)?;
                format!("{}.update({items});", cur.head())
            }
            (Ty::List(_), "*") => {
                let times = self.as_type(value, &Ty::Int)?;
                format!("{}.repeat({});", cur.head(), typed(&times))
            }
            (Ty::Set(_), "&" | "-" | "^") => {
                let other = self.as_type(value, &cur.ty.clone())?;
                let method = match op {
                    "&" => "intersection_update",
                    "-" => "difference_update",
                    _ => "symmetric_difference_update",
                };
                let v = self.temp("v");
                format!("{{ let {v} = {}; {}.{method}(&{v}); }}", other.own(), cur.head())
            }
            (Ty::Opt(inner), _) if matches!(self.t.see(&inner), Ty::List(_) | Ty::Set(_) | Ty::Dict(..) | Ty::Deque(_) | Ty::Native("bytearray")) => {
                let some = self.up(&format!("py::some({})", cur.own()));
                return self.in_place(&E::atom(some, *inner), op, value);
            }
            (Ty::Dict(..), "|" | "+" | "-" | "&") if op == "|" || self.t.may_count(&cur.ty) => {
                let other = self.as_type(value, &cur.ty.clone())?;
                format!("{};", self.up(&format!("{}.combine({op:?}, &{})", cur.head(), other.head())))
            }
            (ty @ (Ty::Str | Ty::Bytes), "+") if cur.kind == Kind::Place => {
                let other = self.as_type(value, &ty)?;
                if other.lit.is_some() {
                    format!("{}.push(&{});", cur.code, other.code)
                } else {
                    let v = self.temp("v");
                    format!("{{ let {v} = {}; {}.push(&{v}); }}", other.own(), cur.code)
                }
            }
            _ => return Ok(None),
        }))
    }

    /// The new value of `x <op>= y` when it is not simply changed above. A
    /// value of unknown type may turn out to be a list or a set, which Python
    /// changes where it is rather than making another
    fn augmented(&mut self, op: &str, cur: E, other: E, offset: u32) -> R<E> {
        let target = match self.t.see(&cur.ty) {
            Ty::Opt(inner) => self.t.see(&inner),
            ty => ty,
        };
        if let (Ty::Class(c), Some(own)) = (target, super::class::in_place_name(op)) {
            if self.method(c, own).is_some() {
                let cur = self.unopt(cur);
                let whole = vec![Arg::done(other)];
                return match self.method(c, own) {
                    Some(id) => self.call_method(cur, c, own, id, whole, offset),
                    None => self.no(offset, format!("`{op}=` on {}", self.class(c).name)),
                };
            }
        }
        if self.t.see(&cur.ty) == Ty::Any {
            self.dynamic_in_place.insert(op.to_string());
        }
        if self.t.see(&cur.ty) != Ty::Any {
            return self.binop(op, cur, other, offset);
        }
        let other = self.coerce(other, &Ty::Any)?;
        self.ask_operator(op);
        Ok(E::atom(self.up(&format!("py::augmented({op:?}, {}, {})", cur.by_ref(), other.by_ref())), Ty::Any))
    }

    /// Give an object a name so that it is only worked out once
    fn hold(&mut self, obj: E) -> (String, E) {
        if obj.kind == Kind::Ref || (obj.kind == Kind::Place && !obj.code.contains('(')) {
            return (String::new(), obj);
        }
        let name = self.temp("o");
        (format!("let {name} = {};\n", obj.own()), E::place(name, obj.ty))
    }

    fn aug_assign(&mut self, x: &'static ast::StmtAugAssign) -> R<String> {
        let op = op_text(x.op);
        let offset = at(&x.target);
        match &*x.target {
            Expr::Name(n) => {
                let name = n.id.as_str();
                let cur = self.read(name, offset)?;
                if let Some(code) = self.in_place(&cur, op, &x.value)? {
                    return Ok(code);
                }
                let other = self.value(&x.value)?;
                let made = self.augmented(op, cur, other, offset)?;
                self.assign_name(name, made, offset, false)
            }
            Expr::Attribute(a) => {
                let obj = self.value(&a.value)?;
                let (first, obj) = self.hold(obj);
                let cur = self.attribute_of(obj.clone(), a.attr.as_str(), &x.target, &Ty::Unknown)?;
                if let Some(code) = self.in_place(&cur, op, &x.value)? {
                    return Ok(first + &code);
                }
                let other = self.value(&x.value)?;
                let made = self.augmented(op, cur, other, offset)?;
                let v = self.temp("v");
                let set = self.assign_attr(obj, a.attr.as_str(), E::place(v.clone(), made.ty.clone()), offset)?;
                Ok(format!("{first}let {v} = {};\n{set}", typed(&made)))
            }
            Expr::Subscript(s) => {
                let obj = self.value(&s.value)?;
                let obj = self.unopt(obj);
                let (first, obj) = self.hold(obj);
                let k = self.temp("k");
                let (key, cur) = match self.t.see(&obj.ty) {
                    Ty::Unknown => return Ok(String::new()),
                    Ty::Dict(kt, vt) => {
                        let key = self.put(&s.slice, &kt)?;
                        let cur = E::atom(self.up(&format!("{}.at(&{k})", obj.head())), self.t.see(&vt));
                        (key, cur)
                    }
                    Ty::List(t) | Ty::Deque(t) => {
                        let key = self.as_type(&s.slice, &Ty::Int)?;
                        (key, E::atom(self.up(&format!("{}.at({k})", obj.head())), self.t.see(&t)))
                    }
                    Ty::Any => {
                        let key = self.as_type(&s.slice, &Ty::Any)?;
                        (key, E::atom(self.up(&format!("{}.at(&{k})", obj.head())), Ty::Any))
                    }
                    other => return self.no(offset, format!("changing an item of {}", self.show(&other))),
                };
                let first = format!("{first}let {k} = {};\n", typed(&key));
                if let Some(code) = self.in_place(&cur, op, &x.value)? {
                    return Ok(first + &code);
                }
                let other = self.value(&x.value)?;
                let made = self.augmented(op, cur, other, offset)?;
                let v = self.temp("v");
                let value = E::place(v.clone(), made.ty.clone());
                let put = match self.t.see(&obj.ty) {
                    Ty::Dict(_, vt) => {
                        let value = self.put_made(value, &vt)?;
                        format!("{}.put({k}.clone(), {});", obj.head(), value.own())
                    }
                    Ty::List(t) | Ty::Deque(t) => {
                        let value = self.put_made(value, &t)?;
                        format!("{};", self.up(&format!("{}.put({k}, {})", obj.head(), value.own())))
                    }
                    _ => {
                        let value = self.coerce(value, &Ty::Any)?;
                        format!("{};", self.up(&format!("{}.put(&{k}, {})", obj.head(), value.own())))
                    }
                };
                Ok(format!("{first}let {v} = {};\n{put}", typed(&made)))
            }
            _ => self.no(offset, "changing this"),
        }
    }

    // ------------------------------------------------- leaving places ----

    fn return_key(&self) -> Key {
        (Slot::Return, self.cx.func, String::new())
    }

    /// Return a value that is already Rust code, through any `finally`
    fn leave_return(&mut self, code: &str) -> String {
        for i in (0..self.cx.frames.len()).rev() {
            match self.cx.frames[i].kind {
                FrameKind::Finally => {
                    self.cx.frames[i].used[0] = true;
                    return format!("break '{} Ok(py::Flow::Return({code}));", self.cx.frames[i].label);
                }
                FrameKind::Func => break,
                _ => {}
            }
        }
        format!("return Ok({code});")
    }

    fn return_stmt(&mut self, value: Option<X>) -> R<String> {
        if self.cx.yields.is_some() {
            // the generator just stops; what it "returns" is only seen by `yield from`
            let first = match value.filter(|v| has_call(v)) {
                Some(v) => format!("let _ = {};\n", typed(&self.value(v)?)),
                None => String::new(),
            };
            let code = self.leave_return("()");
            self.cx.assigned = None;
            return Ok(format!("{first}{code}"));
        }
        let key = self.return_key();
        let made = match value {
            Some(v) => {
                let hint = self.facts.get(&key).cloned().unwrap_or(Ty::Unknown);
                self.expr(v, &hint)?
            }
            None => E::atom("()", Ty::None),
        };
        let made = self.store(&key, made)?;
        let code = self.leave_return(&typed(&made));
        self.cx.assigned = None;
        Ok(code)
    }

    fn jump(&mut self, leave: bool, offset: u32) -> R<String> {
        for i in (0..self.cx.frames.len()).rev() {
            let frame = self.cx.frames[i].clone();
            match frame.kind {
                FrameKind::Finally => {
                    self.cx.frames[i].used[if leave { 1 } else { 2 }] = true;
                    let how = if leave { "Break" } else { "Continue" };
                    self.note_break(leave);
                    return Ok(format!("break '{} Ok(py::Flow::{how});", frame.label));
                }
                FrameKind::Loop => {
                    self.note_break(leave);
                    return Ok(match (leave, &frame.flag) {
                        (true, Some(flag)) => format!("{flag} = false;\nbreak '{};", frame.label),
                        (true, None) => format!("break '{};", frame.label),
                        (false, _) => format!("continue '{};", frame.label),
                    });
                }
                FrameKind::Func => break,
                FrameKind::Try => {}
            }
        }
        self.no(offset, "leaving a loop here")
    }
    fn note_break(&mut self, leave: bool) {
        if leave {
            let ready = self.cx.assigned.clone();
            if let Some(list) = self.breaks.last_mut() {
                list.push(ready);
            }
        }
        self.cx.assigned = None;
    }

    // ------------------------------------------------- choices, loops ----

    fn if_stmt(&mut self, x: &'static ast::StmtIf) -> R<String> {
        let test = self.cond(&x.test)?;
        let (yes, no) = self.learn(&x.test)?;
        let saved = self.cx.narrow.clone();
        if test == "true" || test == "false" {
            let (facts, body) = if test == "true" { (yes, &x.body) } else { (no, &x.orelse) };
            self.cx.narrow.extend(facts.clone());
            let code = self.block(body);
            self.cx.narrow = saved;
            let mut names = Vec::new();
            changed_names(body, &mut names);
            self.forget(&names);
            return code;
        }
        let before = self.cx.assigned.clone();
        self.cx.narrow.extend(yes.clone());
        let then = self.block(&x.body)?;
        let then_state = std::mem::replace(&mut self.cx.assigned, before);
        self.cx.narrow = saved.clone();
        self.cx.narrow.extend(no.clone());
        let otherwise = self.block(&x.orelse)?;
        self.cx.narrow = saved;
        self.cx.assigned = join_states(then_state, self.cx.assigned.take());
        let mut names = Vec::new();
        changed_names(&x.body, &mut names);
        changed_names(&x.orelse, &mut names);
        self.forget(&names);
        match (diverges(&x.body), diverges(&x.orelse)) {
            (true, false) => self.cx.narrow.extend(no),
            (false, true) => self.cx.narrow.extend(yes),
            _ => {}
        }
        Ok(if otherwise.is_empty() {
            format!("if {test} {{\n{then}}}")
        } else {
            format!("if {test} {{\n{then}}} else {{\n{otherwise}}}")
        })
    }

    fn while_stmt(&mut self, x: &'static ast::StmtWhile) -> R<String> {
        let mut names = Vec::new();
        changed_names(&x.body, &mut names);
        self.forget(&names);
        let label = self.push(FrameKind::Loop, "cycle");
        let test = self.cond(&x.test)?;
        let (yes, no) = self.learn(&x.test)?;
        let flag = (!x.orelse.is_empty()).then(|| self.temp("finished"));
        if let Some(frame) = self.cx.frames.last_mut() {
            frame.flag = flag.clone();
        }
        self.breaks.push(Vec::new());
        let before = self.cx.assigned.clone();
        let saved = self.cx.narrow.clone();
        self.cx.narrow.extend(yes);
        let body = self.block(&x.body);
        self.cx.narrow = saved;
        self.cx.frames.pop();
        let breaks = self.breaks.pop().unwrap_or_default();
        let mut body = body?;
        if self.threaded() {
            body.insert_str(0, "py::thread::tick();\n");
        }
        let forever = test == "true";
        self.cx.assigned = if forever { breaks.into_iter().fold(None, join_states) } else { before };
        let mut code = if forever {
            format!("'{label}: loop {{\n{body}}}")
        } else if test.contains('{') {
            format!("'{label}: while ({test}) {{\n{body}}}")
        } else {
            format!("'{label}: while {test} {{\n{body}}}")
        };
        if let Some(flag) = flag {
            let rest = self.block(&x.orelse)?;
            code = format!("let mut {flag} = true;\n{code}\nif {flag} {{\n{rest}}}");
        } else if !forever && !has_break(&x.body) {
            self.cx.narrow.extend(no);
        }
        Ok(code)
    }

    /// A loop pattern that declares the variables directly
    fn direct_pattern(&mut self, target: X, ty: &Ty) -> Option<String> {
        match (target, self.t.see(ty)) {
            (Expr::Name(n), seen) => {
                let name = n.id.as_str();
                if seen == Ty::Unknown || !self.can_inline(name, at(target)) {
                    return None;
                }
                let key = local(self.cx.func, name);
                self.feed(&key, &seen);
                let fact = self.fact(&key);
                if self.rust(&fact) != self.rust(&seen) {
                    return None;
                }
                self.cx.inline.insert(name.to_string());
                if let Some(ready) = &mut self.cx.assigned {
                    ready.insert(name.to_string());
                }
                Some(format!("mut {}", self.local_name(name)))
            }
            (Expr::Tuple(t), Ty::Tuple(items)) if t.elts.len() == items.len() => {
                let all = t.elts.iter().all(|e| name_of(e).is_some_and(|n| self.can_inline(n, at(e))));
                if !all {
                    return None;
                }
                let parts: Vec<Option<String>> = t.elts.iter().zip(&items).map(|(e, t)| self.direct_pattern(e, t)).collect();
                let comma = if parts.len() == 1 { "," } else { "" };
                Some(format!("({}{comma})", parts.into_iter().collect::<Option<Vec<_>>>()?.join(", ")))
            }
            _ => None,
        }
    }

    fn for_stmt(&mut self, x: &'static ast::StmtFor, stop: u32) -> R<String> {
        self.header = true;
        let (items, item) = self.iter(&x.iter)?;
        let mut names = Vec::new();
        changed_names(&x.body, &mut names);
        target_paths(&x.target, &mut names);
        self.forget(&names);
        let label = self.push(FrameKind::Loop, "each");
        let flag = (!x.orelse.is_empty()).then(|| self.temp("finished"));
        if let Some(frame) = self.cx.frames.last_mut() {
            frame.flag = flag.clone();
        }
        self.breaks.push(Vec::new());
        let before = self.cx.assigned.clone();
        self.cx.blocks.push((at(&x.target), stop));
        let made = self.loop_parts(&x.target, &item).and_then(|(pattern, first)| Ok((pattern, first, self.block(&x.body)?)));
        self.cx.blocks.pop();
        self.cx.frames.pop();
        self.breaks.pop();
        self.cx.assigned = before;
        let (pattern, first, mut body) = made?;
        if self.threaded() {
            body.insert_str(0, "py::thread::tick();\n");
        }
        let mut code = format!("'{label}: for {pattern} in {items} {{\n{first}{body}}}");
        code.push_str(&self.check_generator());
        if let Some(flag) = flag {
            let rest = self.block(&x.orelse)?;
            code = format!("let mut {flag} = true;\n{code}\nif {flag} {{\n{rest}}}");
        }
        Ok(code)
    }
    fn loop_parts(&mut self, target: X, item: &Ty) -> R<(String, String)> {
        if let Some(pattern) = self.direct_pattern(target, item) {
            return Ok((pattern, String::new()));
        }
        let v = self.temp("item");
        let item = self.t.see(item);
        let from = self.spent(v.clone(), &item);
        let first = self.assign_to(target, from)?;
        Ok((v, first + "\n"))
    }

    // ------------------------------------------------------ exceptions ----

    fn exception_value(&mut self, e: X) -> R<String> {
        if let Some(name) = name_of(e) {
            if !self.is_variable(name) {
                if let Some(class) = self.m.class_ids.get(name).copied() {
                    let made = self.construct(class, Vec::new(), at(e))?;
                    return Ok(format!("py::Exc::user({})", made.by_ref()));
                }
            }
        }
        if let Some(path) = self.path(e) {
            let short = super::net::exception_name(&path).unwrap_or_else(|| path.rsplit('.').next().unwrap_or(""));
            if crate::runtime::is_exception(short) {
                return Ok(format!("py::Exc::with_args({short:?}, vec![])"));
            }
        }
        let made = self.value(e)?;
        Ok(match self.t.see(&made.ty) {
            Ty::Exc | Ty::Unknown => made.own(),
            Ty::Class(c) if self.class(c).exc_base.is_some() => format!("py::Exc::user({})", made.by_ref()),
            Ty::Type(c) => {
                let made = self.construct(c, Vec::new(), at(e))?;
                format!("py::Exc::user({})", made.by_ref())
            }
            Ty::Any => self.up(&format!("py::cast::<py::Exc>({})", made.by_ref())),
            other => return self.no(at(e), format!("raising {}", self.show(&other))),
        })
    }

    fn raise(&mut self, x: &'static ast::StmtRaise) -> R<String> {
        let code = match &x.exc {
            Some(e) => self.exception_value(e)?,
            None => match self.cx.exc.last() {
                Some(current) => format!("{current}.clone()"),
                // which exception that is, only the running program knows
                None if self.cx.cleanups == 0 => "py::reraised()".to_string(),
                None => return self.no(x.range.start().into(), "a bare raise here"),
            },
        };
        let code = match x.cause.as_deref().filter(|c| !is_none(c)) {
            Some(cause) => {
                let cause = self.exception_value(cause)?;
                format!("{code}.caused_by({cause})")
            }
            None => code,
        };
        let out = format!("{};", self.throw(&code));
        self.cx.assigned = None;
        Ok(out)
    }

    fn assert_stmt(&mut self, x: &'static ast::StmtAssert) -> R<String> {
        let test = self.cond(&x.test)?;
        let message = match &x.msg {
            Some(m) => self.as_type(m, &Ty::Any)?.own(),
            None => String::new(),
        };
        let throw = self.throw(&format!("py::Exc::with_args(\"AssertionError\", vec![{message}])"));
        let (yes, _) = self.learn(&x.test)?;
        self.cx.narrow.extend(yes);
        Ok(format!("if {} {{ {throw}; }}", expr::negate(&test)))
    }

    /// The test and the variable's type for one `except` clause
    pub fn handler_test(&mut self, kind: Option<X>, exc: &str, offset: u32) -> R<(String, Ty)> {
        let Some(kind) = kind else { return Ok(("true".to_string(), Ty::Exc)) };
        let list: Vec<X> = match kind {
            Expr::Tuple(t) => t.elts.iter().collect(),
            one => vec![one],
        };
        let mut tests = Vec::new();
        let mut class = None;
        for e in &list {
            let name = dotted(e).unwrap_or_default();
            if let Some(id) = self.m.class_ids.get(&name).copied() {
                if self.class(id).local {
                    return self.no(offset, format!("catching {name}, a class that each call of its function makes anew"));
                }
                if self.class(id).exc_base.is_none() {
                    let message = "catching classes that do not inherit from BaseException is not allowed";
                    let throw = self.throw(&format!("py::Exc::new(\"TypeError\", {message:?})"));
                    tests.push(format!("{{ if true {{ {throw}; }} false }}"));
                    continue;
                }
                class = Some(id);
                tests.push(format!("{exc}.is({:?})", crate::link::identity(&self.class(id).name)));
                continue;
            }
            let full = self.path(e).unwrap_or_default();
            if matches!(full.as_str(), "struct.error" | "binascii.Error" | "re.error") {
                tests.push(format!("{exc}.is({full:?})"));
                continue;
            }
            let mut short = super::net::exception_name(&full).unwrap_or_else(|| name.rsplit('.').next().unwrap_or(""));
            if short == "IOError" || short == "EnvironmentError" {
                short = "OSError";
            }
            if !crate::runtime::is_exception(short) {
                return self.no(offset, format!("catching {name}"));
            }
            tests.push(if short == "BaseException" { "true".to_string() } else { format!("{exc}.is({short:?})") });
        }
        let ty = match class {
            Some(c) if list.len() == 1 => Ty::Class(c),
            _ => Ty::Exc,
        };
        Ok((tests.join(" || "), ty))
    }

    fn try_stmt(&mut self, x: &'static ast::StmtTry, whole: &'static Stmt) -> R<String> {
        if x.finalbody.is_empty() {
            return self.try_except(x);
        }
        let label = self.push(FrameKind::Finally, "cleanup");
        let before = self.cx.assigned.clone();
        let inner = if x.handlers.is_empty() {
            self.block(&x.body).and_then(|body| Ok(body + &self.block(&x.orelse)?))
        } else {
            self.try_except(x)
        };
        let frame = self.cx.frames.pop();
        let inner = inner?;
        let used = frame.map_or([false; 3], |f| f.used);
        self.cx.assigned = before;
        self.cx.cleanups += 1;
        let cleanup = self.block(&x.finalbody);
        self.cx.cleanups -= 1;
        let cleanup = cleanup?;
        let after = self.cx.assigned.clone();
        let (flow, exc) = (self.temp("flow"), self.temp("exc"));
        let (held, raised) = (self.temp("handling"), self.temp("raised"));
        // the exception on its way out is the current one while `finally` runs
        let cleanup = format!("let {held} = match &{flow} {{ Err({raised}) => Some(py::Handling::new({raised})), Ok(_) => None }};\n{cleanup}drop({held});\n");
        let mut arms = String::new();
        if used[0] {
            let v = self.temp("v");
            arms.push_str(&format!("Ok(py::Flow::Return({v})) => {{ {} }}\n", self.leave_return(&v)));
        }
        for (i, leave) in [(1, true), (2, false)] {
            if used[i] {
                let how = if leave { "Break" } else { "Continue" };
                let code = self.jump(leave, start(whole))?;
                arms.push_str(&format!("Ok(py::Flow::{how}) => {{ {code} }}\n"));
            }
        }
        self.cx.assigned = after;
        let throw = self.throw(&exc);
        let ret = self.fact(&self.return_key());
        let ret = if self.cx.yields.is_some() { self.rust(&ret) } else if self.cx.func == 0 { "()".to_string() } else { self.rust(&ret) };
        let mut code = format!(
            "let {flow}: py::Res<py::Flow<{ret}>> = '{label}: {{\n{inner}Ok(py::Flow::Next)\n}};\n{cleanup}match {flow} {{\n{arms}Ok(_) => {{}}\nErr({exc}) => {{ {throw}; }}\n}}"
        );
        if diverges(std::slice::from_ref(whole)) {
            code.push_str("\nunreachable!();");
            self.cx.assigned = None;
        }
        Ok(code)
    }

    fn try_except(&mut self, x: &'static ast::StmtTry) -> R<String> {
        let mut names = Vec::new();
        changed_names(&x.body, &mut names);
        let before = self.cx.assigned.clone();
        let saved = self.cx.narrow.clone();
        let label = self.push(FrameKind::Try, "attempt");
        let body = self.block(&x.body);
        self.cx.frames.pop();
        let body = body?;
        let exc = self.temp("exc");
        let mut arms: Vec<(String, String)> = Vec::new();
        let mut after: State = None;
        for ast::ExceptHandler::ExceptHandler(h) in &x.handlers {
            self.cx.assigned = before.clone();
            self.cx.narrow = saved.clone();
            self.forget(&names);
            let (test, ty) = self.handler_test(h.type_.as_deref(), &exc, h.range.start().into())?;
            let mut layer = HashMap::new();
            let mut first = String::new();
            if let Some(name) = &h.name {
                let code = self.local_name(name.as_str());
                first = match &ty {
                    Ty::Class(_) => {
                        let class = self.rust(&ty);
                        format!("let {code} = {};\n", self.up(&format!("{exc}.object::<{class}>()")))
                    }
                    _ => format!("let {code} = {exc}.clone();\n"),
                };
                layer.insert(name.to_string(), (code, ty.clone()));
            }
            self.cx.layers.push(layer);
            self.cx.exc.push(exc.clone());
            let code = self.block(&h.body);
            self.cx.exc.pop();
            self.cx.layers.pop();
            after = join_states(after, self.cx.assigned.take());
            let all = test == "true";
            let held = self.temp("handling");
            arms.push((test, format!("let {held} = py::Handling::new(&{exc});\n") + &first + &code?));
            if all {
                break;
            }
        }
        self.cx.narrow = saved;
        self.forget(&names);
        self.cx.assigned = before;
        let done = if x.orelse.is_empty() {
            if diverges(&x.body) {
                self.cx.assigned = None;
                "unreachable!()".to_string()
            } else {
                String::new()
            }
        } else {
            self.block(&x.orelse)?
        };
        self.cx.assigned = join_states(after, self.cx.assigned.take());
        let mut handlers = String::new();
        let mut all = false;
        for (i, (test, code)) in arms.iter().enumerate() {
            let join = if i == 0 { "" } else { " else " };
            if test == "true" {
                all = true;
                handlers.push_str(&if i == 0 { code.clone() } else { format!(" else {{\n{code}}}") });
            } else {
                handlers.push_str(&format!("{join}if {test} {{\n{code}}}"));
            }
        }
        if !all {
            let throw = self.throw(&exc);
            handlers.push_str(&if arms.is_empty() { format!("{throw};") } else { format!(" else {{ {throw}; }}") });
        }
        Ok(format!("match '{label}: {{\n{body}Ok::<(), py::Exc>(())\n}} {{\nOk(()) => {{\n{done}}}\nErr({exc}) => {{\n{handlers}\n}}\n}}"))
    }

    fn with_stmt(&mut self, x: &'static ast::StmtWith, stop: u32) -> R<String> {
        let Some(first) = x.items.first() else { return self.block(&x.body) };
        self.cx.blocks.push((at(&first.context_expr), stop));
        let made = self.with_parts(x);
        self.cx.blocks.pop();
        Ok(format!("{{\n{}}}", made?))
    }
    fn with_parts(&mut self, x: &'static ast::StmtWith) -> R<String> {
        if x.items.len() == 1 {
            if let Expr::Call(call) = &x.items[0].context_expr {
                if let Expr::Attribute(attr) = &*call.func {
                    if attr.attr.as_str() == "assertRaises" {
                        let exc_name = call.args.first().and_then(name_of).unwrap_or("Exception").to_string();
                        let label = self.temp("try");
                        let exc = self.temp("exc");
                        self.cx.frames.push(Frame { kind: FrameKind::Try, label: label.clone(), used: [false; 3], flag: None });
                        let body = self.block(&x.body)?;
                        self.cx.frames.pop();
                        let miss = self.throw(&format!("py::Exc::new(\"AssertionError\", \"{exc_name} not raised\")"));
                        let rethrow = self.throw(&exc);
                        return Ok(format!(
                            "match '{label}: {{\n{body}Ok::<(), py::Exc>(())\n}} {{\nOk(()) => {{ {miss}; }}\nErr({exc}) if {exc}.is({exc_name:?}) => {{}}\nErr({exc}) => {{ {rethrow}; }}\n}}"
                        ));
                    }
                }
            }
        }
        if let Some(made) = self.suppress(x)? {
            return Ok(made);
        }
        let mut out = String::new();
        let mut first = None;
        if let ([item], None) = (x.items.as_slice(), self.closing(&x.items[0].context_expr)) {
            let made = self.value(&item.context_expr)?;
            let made = self.not_none(made);
            if self.t.see(&made.ty) == super::sqlite::CONNECTION {
                return self.with_database(x, made);
            }
            if let Ty::Class(c) = self.t.see(&made.ty) {
                // a class meant to be mixed in may leave both to its subclasses
                let enter = self.method(c, "__enter__").or_else(|| self.stub_method(c, "__enter__"));
                let exit = self.method(c, "__exit__").or_else(|| self.stub_method(c, "__exit__"));
                if let (Some(enter), Some(exit)) = (enter, exit) {
                    return self.with_object(x, made, c, enter, exit);
                }
            }
            first = Some(made);
        }
        for item in &x.items {
            let closing = self.closing(&item.context_expr);
            let made = match (first.take(), closing) {
                (Some(made), _) => made,
                (None, Some(held)) => self.value(held)?,
                (None, None) => self.value(&item.context_expr)?,
            };
            if let (Some(_), Ty::Native("sqlite connection")) = (closing, self.t.see(&made.ty)) {
                let (held, closer) = (self.temp("database"), self.temp("_closer"));
                out.push_str(&format!("let {held} = {};\nlet {closer} = py::sqlite::Closer({held}.clone());\n", made.own()));
                if let Some(var) = &item.optional_vars {
                    out.push_str(&self.assign_to(var, E::place(held, made.ty))?);
                    out.push('\n');
                }
                continue;
            }
            if let (Some(_), Ty::Native("sqlite cursor")) = (closing, self.t.see(&made.ty)) {
                let (held, closer) = (self.temp("cursor"), self.temp("_closer"));
                out.push_str(&format!("let {held} = {};\nlet {closer} = py::sqlite::CursorCloser({held}.clone());\n", made.own()));
                if let Some(var) = &item.optional_vars {
                    out.push_str(&self.assign_to(var, E::place(held, made.ty))?);
                    out.push('\n');
                }
                continue;
            }
            if closing.is_some() && !matches!(self.t.see(&made.ty), Ty::Unknown | Ty::Native("web response")) {
                return self.no(at(&item.context_expr), "contextlib.closing() on anything but a database connection or cursor or a web answer");
            }
            // `with path.open() as f` where the path's type is not followed
            let made = match (self.t.see(&made.ty), opened_binary(&item.context_expr)) {
                (Ty::Any, Some(binary)) => {
                    self.coerce(made, &Ty::Native(if binary { "binary file" } else { "file" }))?
                }
                _ => made,
            };
            match self.t.see(&made.ty) {
                Ty::Native(kind @ ("file" | "binary file")) => {
                    let (file, closer) = (self.temp("file"), self.temp("_closer"));
                    // one that was opened earlier may be closed by now
                    let made = match &item.context_expr {
                        Expr::Call(_) => made.own(),
                        _ => format!("{}.clone()", self.up(&format!("{}.entered()", made.head()))),
                    };
                    out.push_str(&format!("let {file} = {made};\nlet {closer} = py::files::Closer({file}.clone());\n"));
                    if let Some(var) = &item.optional_vars {
                        out.push_str(&self.assign_to(var, E::place(file, Ty::Native(kind)))?);
                        out.push('\n');
                    }
                }
                Ty::Native("temporary folder") => {
                    let (folder, cleaner) = (self.temp("folder"), self.temp("_cleaner"));
                    out.push_str(&format!("let {folder} = {};\nlet {cleaner} = py::folders::Cleaner({folder}.clone());\n", made.own()));
                    if let Some(var) = &item.optional_vars {
                        out.push_str(&self.assign_to(var, E::place(format!("{folder}.name()"), Ty::Str))?);
                        out.push('\n');
                    }
                }
                Ty::Native("socket") => {
                    let (socket, closer) = (self.temp("socket"), self.temp("_closer"));
                    out.push_str(&format!("let {socket} = {};\nlet {closer} = py::net::Closer({socket}.clone());\n", made.own()));
                    if let Some(var) = &item.optional_vars {
                        out.push_str(&self.assign_to(var, E::place(socket, Ty::Native("socket")))?);
                        out.push('\n');
                    }
                }
                Ty::Native("web response") => {
                    let (answer, closer) = (self.temp("answer"), self.temp("_closer"));
                    let entered = if closing.is_none() { self.up(&format!("{answer}.entered()")) + ";\n" } else { String::new() };
                    out.push_str(&format!("let {answer} = {};\n{entered}let {closer} = py::web::Closer({answer}.clone());\n", made.own()));
                    if let Some(var) = &item.optional_vars {
                        out.push_str(&self.assign_to(var, E::place(answer, Ty::Native("web response")))?);
                        out.push('\n');
                    }
                }
                Ty::Native("lock") => {
                    let lock = self.temp("lock");
                    let taken = self.up(&format!("{lock}.acquire(true, -1.0)"));
                    let guard = self.temp("_releaser");
                    out.push_str(&format!("let {lock} = {};\n{taken};\nlet {guard} = py::thread::Releaser({lock}.clone());\n", made.own()));
                    if item.optional_vars.is_some() {
                        return self.no(at(&item.context_expr), "`with lock as name`");
                    }
                }
                Ty::Native("server") => {
                    let (server, closer) = (self.temp("server"), self.temp("_closer"));
                    out.push_str(&format!("let {server} = {};\nlet {closer} = py::server::Closer({server}.clone());\n", made.own()));
                    if let Some(var) = &item.optional_vars {
                        out.push_str(&self.assign_to(var, E::place(server, Ty::Native("server")))?);
                        out.push('\n');
                    }
                }
                Ty::Unknown => {
                    if let Some(var) = &item.optional_vars {
                        out.push_str(&self.assign_to(var, E::unknown())?);
                    }
                }
                _ => return self.no(at(&item.context_expr), "`with` on anything but a file, socket, lock or server"),
            }
        }
        Ok(out + &self.block(&x.body)?)
    }

    /// `with` on an object with `__enter__` and `__exit__`: the second runs
    /// however the block is left, and may stop an exception
    fn with_object(&mut self, x: &'static ast::StmtWith, made: E, class: usize, enter: usize, exit: usize) -> R<String> {
        let item = &x.items[0];
        let offset = at(&item.context_expr);
        for f in self.overrides(exit) {
            if self.managed.insert(f) {
                self.t.changed = true;
            }
        }
        let swallows = self.overrides(exit).into_iter().any(|f| !never_true(self.m.funcs[f].body));
        if swallows && diverges(&x.body) {
            return self.no(offset, "a block that always leaves, under an __exit__ that may stop its exception");
        }
        let params = &self.m.funcs[exit].params;
        let takes = params.iter().filter(|p| p.kind == ParamKind::Normal).count();
        let rest = params.iter().any(|p| p.kind == ParamKind::Rest);
        if takes < 3 && !rest {
            return self.no(offset, "an __exit__ that does not take three arguments");
        }
        let (held, exc, flow, handling) = (self.temp("manager"), self.temp("exc"), self.temp("flow"), self.temp("handling"));
        let manager = E::place(held.clone(), made.ty.clone());
        let mut out = format!("let {held} = {};\n", made.own());
        let entered = self.call_method(manager.clone(), class, "__enter__", enter, Vec::new(), offset)?;
        match &item.optional_vars {
            Some(var) => out.push_str(&self.assign_to(var, entered)?),
            None => out.push_str(&format!("let _ = {};", entered.code)),
        }
        out.push('\n');
        self.left_by(x, out, swallows, [exc, flow, handling], &mut |me, exc| {
            let given = |code: String| Arg::done(E::atom(code, Ty::Opt(Box::new(Ty::Exc))));
            let with = |args: Vec<Arg>| args.into_iter().take(takes.min(3)).collect::<Vec<_>>();
            let failed = with((0..3).map(|_| given(format!("Some({exc}.clone())"))).collect());
            let passed = with((0..3).map(|_| Arg::done(E::atom("()", Ty::None))).collect());
            let failed = me.call_method(manager.clone(), class, "__exit__", exit, failed, offset)?;
            let passed = me.call_method(manager.clone(), class, "__exit__", exit, passed, offset)?;
            let stops = match me.full(&failed.ty) {
                Ty::None => format!("{{ {}; false }}", failed.code),
                _ => me.truth(&failed),
            };
            Ok((stops, passed.code))
        })
    }

    /// What `with` is given, where it may be `None`
    fn not_none(&mut self, made: E) -> E {
        match self.t.see(&made.ty) {
            Ty::Opt(inner) => E::atom(self.up(&format!("py::managed({})", made.own())), *inner),
            _ => made,
        }
    }

    /// What `contextlib.closing(...)` is given
    fn closing(&self, e: X) -> Option<X> {
        match e {
            Expr::Call(c) if c.args.len() == 1 && c.keywords.is_empty() && self.path(&c.func).as_deref() == Some("contextlib.closing") => Some(&c.args[0]),
            _ => None,
        }
    }

    /// `with db:` on a database connection: what the block changed is kept if
    /// it ends well and undone if not. The connection stays open
    fn with_database(&mut self, x: &'static ast::StmtWith, made: E) -> R<String> {
        let held = self.temp("database");
        let temps = [self.temp("exc"), self.temp("flow"), self.temp("handling")];
        let mut out = format!("let {held} = {};\n{};\n", made.own(), self.up(&format!("{held}.enter()")));
        if let Some(var) = &x.items[0].optional_vars {
            out.push_str(&self.assign_to(var, E::place(held.clone(), made.ty))?);
            out.push('\n');
        }
        self.left_by(x, out, false, temps, &mut |me, _| {
            let undone = me.up(&format!("{held}.rollback()"));
            Ok((format!("{{ {undone}; false }}"), me.up(&format!("{held}.leave()"))))
        })
    }

    /// The block of a `with` after what comes before it. `exits` gives what
    /// runs after an exception, which says whether to stop it, and what runs
    /// otherwise
    fn left_by(
        &mut self,
        x: &'static ast::StmtWith,
        mut out: String,
        swallows: bool,
        [exc, flow, handling]: [String; 3],
        exits: &mut dyn FnMut(&mut Gen, &str) -> R<(String, String)>,
    ) -> R<String> {
        let offset = at(&x.items[0].context_expr);
        let label = self.push(FrameKind::Finally, "leaving");
        let mut names = Vec::new();
        changed_names(&x.body, &mut names);
        let before = self.cx.assigned.clone();
        let body = self.block(&x.body);
        let used = self.cx.frames.pop().map_or([false; 3], |f| f.used);
        let body = body?;
        if swallows {
            self.forget(&names);
        }
        // Rust cannot tell that what the block gives a value has one after it
        self.cx.assigned = before.clone();
        let (stops, passed) = exits(self, &exc)?;
        let mut arms = String::new();
        if used[0] {
            let v = self.temp("v");
            arms.push_str(&format!("Ok(py::Flow::Return({v})) => {{ {} }}\n", self.leave_return(&v)));
        }
        for (i, leave) in [(1, true), (2, false)] {
            if used[i] {
                let how = if leave { "Break" } else { "Continue" };
                let code = self.jump(leave, offset)?;
                arms.push_str(&format!("Ok(py::Flow::{how}) => {{ {code} }}\n"));
            }
        }
        let throw = self.throw(&exc);
        let ret = self.fact(&self.return_key());
        let ret = if self.cx.yields.is_none() && self.cx.func == 0 { "()".to_string() } else { self.rust(&ret) };
        out.push_str(&format!(
            "let {flow}: py::Res<py::Flow<{ret}>> = '{label}: {{\n{body}Ok(py::Flow::Next)\n}};\n\
             let {flow} = match {flow} {{\n\
             Err({exc}) => {{ let {handling} = py::Handling::new(&{exc}); let stopped = {stops}; drop({handling}); if stopped {{ Ok(py::Flow::Next) }} else {{ Err({exc}) }} }}\n\
             Ok(left) => {{ let _ = {}; Ok(left) }}\n}};\n\
             match {flow} {{\n{arms}Ok(_) => {{}}\nErr({exc}) => {{ {throw}; }}\n}}\n",
            passed
        ));
        self.cx.assigned = before;
        if !swallows && diverges(&x.body) {
            out.push_str("unreachable!();\n");
            self.cx.assigned = None;
        }
        Ok(out)
    }

    /// `with contextlib.suppress(...):` is `try` with handlers that do nothing
    fn suppress(&mut self, x: &'static ast::StmtWith) -> R<Option<String>> {
        let mut found = None;
        for item in &x.items {
            if let Expr::Call(c) = &item.context_expr {
                if self.path(&c.func).as_deref() == Some("contextlib.suppress") {
                    found = Some((item, c));
                }
            }
        }
        let Some((item, call)) = found else { return Ok(None) };
        let offset = at(&item.context_expr);
        // the name is how `diverges` knows the block can be left early
        if dotted(&call.func).is_none_or(|n| n.rsplit('.').next() != Some("suppress")) {
            return self.no(offset, "suppress under another name");
        }
        if x.items.len() > 1 || item.optional_vars.is_some() || !call.keywords.is_empty() {
            return self.no(offset, "suppress together with `as` or another context manager");
        }
        let exc = self.temp("exc");
        let mut tests = Vec::new();
        for kind in &call.args {
            if matches!(kind, Expr::Starred(_) | Expr::Tuple(_)) {
                return self.no(offset, "these arguments for suppress()");
            }
            tests.push(self.handler_test(Some(kind), &exc, offset)?.0);
        }
        let test = if tests.is_empty() { "false".to_string() } else { tests.join(" || ") };
        let mut names = Vec::new();
        changed_names(&x.body, &mut names);
        let before = self.cx.assigned.clone();
        let label = self.push(FrameKind::Try, "attempt");
        let body = self.block(&x.body);
        self.cx.frames.pop();
        let body = body?;
        self.forget(&names);
        // what the block gives a value may have been skipped
        self.cx.assigned = before;
        let throw = self.throw(&exc);
        Ok(Some(format!(
            "match '{label}: {{\n{body}Ok::<(), py::Exc>(())\n}} {{\nOk(()) => {{}}\nErr({exc}) if {test} => {{}}\nErr({exc}) => {{ {throw}; }}\n}}"
        )))
    }

    /// `del obj.name`: the object's own value goes; a class's value still shows
    fn delete_attribute(&mut self, a: &'static ast::ExprAttribute, offset: u32) -> R<String> {
        self.deletes_attributes = true;
        let obj = self.value(&a.value)?;
        let obj = self.unopt(obj);
        let name = a.attr.as_str();
        let class = match self.t.see(&obj.ty) {
            Ty::Class(c) => c,
            Ty::Unknown => return Ok(String::new()),
            _ => return self.no(offset, format!("`del` of the attribute {name} on this value")),
        };
        let Some(owner) = self.field(class, name).filter(|_| self.method(class, name).is_none_or(|id| self.keeps_on_object(id))) else {
            return self.no(offset, format!("`del` of {name}, which is not an attribute the object is given"));
        };
        if self.is_data(owner) {
            return self.no(offset, format!("`del` of a field of the data class {}", self.class(owner).name));
        }
        if self.late.insert((owner, name.to_string())) {
            self.t.changed = true;
        }
        let cell = self.field_cell(&obj, owner, name);
        // the object may be held directly or by reference
        let held = self.rust(&Ty::Class(class));
        Ok(self.up(&format!("{cell}.unset(py::Object::class_name(std::borrow::Borrow::<{held}>::borrow(&{})), {name:?})", obj.head())) + ";\n")
    }

    fn delete(&mut self, x: &'static ast::StmtDelete) -> R<String> {
        let mut out = String::new();
        for target in &x.targets {
            if let Expr::Attribute(a) = target {
                out.push_str(&self.delete_attribute(a, at(target))?);
                continue;
            }
            let Expr::Subscript(s) = target else { return self.no(at(target), "`del` of anything but an item or an attribute") };
            if self.environ_read(&s.value).is_some() {
                let key = self.as_type(&s.slice, &Ty::Str)?;
                out.push_str(&self.up(&format!("py::files::environ_pop({})", key.by_ref())));
                out.push_str(";\n");
                continue;
            }
            let obj = self.value(&s.value)?;
            let obj = self.unopt(obj);
            let code = match self.t.see(&obj.ty) {
                Ty::List(_) if matches!(*s.slice, Expr::Slice(_)) => {
                    let Expr::Slice(part) = &*s.slice else { continue };
                    let (a, b) = (self.bound(part.lower.as_deref())?, self.bound(part.upper.as_deref())?);
                    let step = self.bound(part.step.as_deref())?;
                    self.up(&format!("{}.delete_slice({a}, {b}, {step})", obj.head()))
                }
                Ty::List(_) | Ty::Deque(_) => {
                    let i = self.as_type(&s.slice, &Ty::Int)?;
                    self.up(&format!("{}.delete({})", obj.head(), i.own()))
                }
                Ty::Dict(k, _) => {
                    let key = self.put(&s.slice, &k)?;
                    self.up(&format!("{}.delete({})", obj.head(), expr::typed_ref(&key)))
                }
                Ty::Unknown => continue,
                _ => return self.no(at(target), "`del` here"),
            };
            out.push_str(&format!("{code};\n"));
        }
        Ok(out)
    }

    // ------------------------------------------------------- functions ----

    /// The class's own names that an expression in its body uses
    pub(super) fn class_names(&mut self, class: usize, e: X) -> R<std::collections::HashMap<String, (String, Ty)>> {
        let (used, inside) = crate::model::class_body_names(e);
        let mut out = std::collections::HashMap::new();
        let attrs: Vec<(String, X)> = self.class(class).attrs.iter().map(|(n, v, _)| (n.clone(), *v)).filter(|(n, _)| used.contains(n)).collect();
        for (name, value) in attrs {
            if at(value) > at(e) && out.contains_key(&name) {
                return self.no(at(e), format!("{name}, which the class body changes later"));
            }
            if at(value) < at(e) {
                let kept = self.class_attribute(class, &name, at(e))?;
                out.insert(name, (kept.code, kept.ty));
            }
        }
        let fields: Vec<(String, X)> = self.class(class).fields.iter().filter_map(|f| Some((f.name.clone(), f.default?))).collect();
        for (name, value) in fields.into_iter().filter(|(n, v)| used.contains(n) && at(*v) < at(e)) {
            if !matches!(value, Expr::Constant(_)) {
                return self.no(at(e), format!("a default made from the field {name}"));
            }
            let made = self.value(value)?;
            out.insert(name, (format!("({})", typed(&made)), made.ty));
        }
        match inside.iter().find(|n| out.contains_key(*n)) {
            Some(n) => self.no(at(e), format!("{n} in and outside a comprehension or lambda in a class body")),
            None => Ok(out),
        }
    }

    /// Defaults are worked out once, where the function is defined
    fn defaults(&mut self, id: usize) -> R<String> {
        let mut out = String::new();
        let params: Vec<(String, X)> = self.m.funcs[id].params.iter().filter_map(|p| Some((p.name.clone(), p.default?))).collect();
        for (name, default) in params {
            if self.plain_default(id, default) {
                continue;
            }
            let key = local(id, &name);
            let hint = self.facts.get(&key).cloned().unwrap_or(Ty::Unknown);
            let names = match self.m.funcs[id].class {
                Some(class) => self.class_names(class, default)?,
                None => Default::default(),
            };
            self.cx.layers.push(names);
            let made = self.expr(default, &hint);
            self.cx.layers.pop();
            let made = self.store(&key, made?)?;
            out.push_str(&format!("py::set_global(&{}, {});\n", Gen::default_static(id, &name), made.own()));
        }
        Ok(out)
    }

    fn class_stmt(&mut self, s: &'static Stmt) -> R<String> {
        let Some(class) = self.m.by_node.get(&(s as *const Stmt as usize)).copied() else { return Ok(String::new()) };
        let mut out = String::new();
        // a class written in the body is made where it stands among the values
        let mut inner: Vec<&'static Stmt> = self.class(class).nested.clone();
        if !self.class(class).is_enum {
            let attrs: Vec<(String, X)> = self.class(class).attrs.iter().map(|(n, v, _)| (n.clone(), *v)).collect();
            for (name, value) in attrs {
                // there it means the class's own text, which is not kept
                if crate::model::names_in(value).iter().any(|n| n == "__doc__") {
                    return self.no(at(value), "__doc__ in a class body");
                }
                while inner.first().is_some_and(|s| u32::from(rustpython_parser::ast::Ranged::start(*s)) < at(value)) {
                    out.push_str(&self.class_stmt(inner.remove(0))?);
                }
                let key = (Slot::Attr, class, name.clone());
                let hint = self.facts.get(&key).cloned().unwrap_or(Ty::Unknown);
                let names = self.class_names(class, value)?;
                self.cx.layers.push(names);
                let made = self.expr(value, &hint);
                self.cx.layers.pop();
                let made = self.store(&key, made?)?;
                out.push_str(&format!("py::set_global(&{}, {});\n", self.attr_static(class, &name), made.own()));
            }
        }
        for s in inner {
            out.push_str(&self.class_stmt(s)?);
        }
        let methods: Vec<usize> = self.class(class).methods.iter().map(|(_, id)| *id).collect();
        for id in methods {
            out.push_str(&self.defaults(id)?);
        }
        Ok(out)
    }

    /// A function inside a function becomes a value that keeps what it uses
    fn def_stmt(&mut self, s: &'static Stmt) -> R<String> {
        let Stmt::FunctionDef(f) = s else { return Ok(String::new()) };
        let Some(id) = self.m.by_node.get(&(s as *const Stmt as usize)).copied() else { return Ok(String::new()) };
        if self.cx.func == 0 && self.m.top_funcs.get(f.name.as_str()) == Some(&id) {
            // the name stays the function; what else a decorator does, happens
            let mut out = self.defaults(id)?;
            for dec in f.decorator_list.iter().rev() {
                // `lru_cache(maxsize=None)` is known by what is called
                let callee = match dec {
                    Expr::Call(c) => &*c.func,
                    other => other,
                };
                let path = self.path(callee).unwrap_or_default();
                let short = path.rsplit('.').next().unwrap_or("");
                if self.m.decorator_does_nothing(dec) || matches!(short, "wraps" | "lru_cache" | "cache" | "overload" | "final" | "override" | "abstractmethod" | "no_type_check") {
                    continue;
                }
                let exit = path == "atexit.register";
                if exit && crate::model::params(&f.args).iter().any(|p| p.default.is_none()) {
                    return self.no(at(dec), "atexit.register with a function that needs arguments");
                }
                let params = self.m.funcs[id].params.iter().map(|p| self.fact(&local(id, &p.name))).collect();
                // registered without arguments: its defaults apply
                let params: Vec<Ty> = if exit { vec![] } else { params };
                let ret = Box::new(self.fact(&(Slot::Return, id, String::new())));
                let made = self.func_value(Box::leak(Box::new(Expr::Name(ast::ExprName { range: f.range, id: f.name.clone(), ctx: ast::ExprContext::Load }))), &Ty::Func(params, ret))?;
                if exit {
                    out.push_str(&format!("{{ let registered = {}; py::at_exit(Box::new(move || registered().map(|_| ()))); }}\n", made.own()));
                    continue;
                }
                let args = vec![Arg::done(made)];
                let done = if name_of(dec).is_some_and(|n| self.m.top_funcs.contains_key(n)) {
                    self.call_with(dec, dec, args, &Ty::Unknown)?
                } else {
                    let dec_val = self.value(dec)?;
                    self.call_value(dec_val, args, at(dec))?
                };
                out.push_str(&format!("let _ = {};\n", done.code));
            }
            return Ok(out);
        }
        let name = f.name.to_string();
        let params: Vec<Ty> = self.m.funcs[id].params.iter().map(|p| self.fact(&local(id, &p.name))).collect();
        let ret = self.fact(&(Slot::Return, id, String::new()));
        let ty = Ty::Func(params, Box::new(ret));
        // a decorated name holds whatever the decorator returns, not this
        if f.decorator_list.is_empty() {
            self.feed(&local(self.cx.func, &name), &ty);
        }
        let used = names_used(&f.args, &f.body);
        let (mut closure, clones) = self.capture(&used, |g| g.nested_body(id))?;
        if self.m.funcs[id].generator {
            // each call of a nested generator keeps its own handles on what it captured
            let again: String = clones.split("let ").filter_map(|c| c.split_once(" = ")).map(|(n, _)| format!("let {n} = {n}.clone();\n")).collect();
            if let Some(body) = closure.find("{\n") {
                closure.insert_str(body + 2, &again);
            }
        }
        let shape = self.rust(&ty);
        let code = format!("{{ {clones}std::rc::Rc::new({closure}) as {shape} }}");
        // the cache goes around what the decorators written below it made
        let keep = |gen: &mut Gen, made: E, plain: bool| -> R<E> {
            let Some(kept) = gen.m.funcs[id].remembers else { return Ok(made) };
            let (params, ret) = match gen.full(&made.ty) {
                Ty::Func(params, ret) => (params, ret),
                Ty::Unknown => return Ok(made),
                other => return gen.no(f.range.start().into(), format!("a cache around {}", gen.show(&other))),
            };
            let (code, shape) = (made.own(), gen.rust(&made.ty));
            let names: Vec<String> = (0..params.len()).map(|i| format!("p{i}")).collect();
            let head: Vec<String> = params.iter().zip(&names).map(|(t, n)| format!("{n}: {}", gen.rust(t))).collect();
            let kinds: Vec<ParamKind> = gen.m.funcs[id].params.iter().map(|p| p.kind).collect();
            let kind = |i: usize| kinds.get(i).filter(|_| plain).copied().unwrap_or(ParamKind::Normal);
            let keys: Vec<String> = names.iter().enumerate().map(|(i, n)| Self::cache_key(&kind(i), n)).collect();
            let (names, head, keys, ret) = (names.join(", "), head.join(", "), keys.join(", "), gen.rust(&ret));
            let code = format!(
                "{{ let (__made, __kept) = ({code}, py::Kept::<{ret}>::new({:?}));\nstd::rc::Rc::new(move |{head}| -> py::Res<{ret}> {{\n\
                 let __asked = py::asked_all(vec![{keys}], {});\nif let Some(__done) = __kept.get(&__asked) {{ return Ok(__done); }}\n\
                 let __done = __made({names})?;\n__kept.put(__asked, __done.clone());\nOk(__done)\n}}) as {shape} }}",
                kept.most, kept.typed
            );
            Ok(E::atom(code, made.ty))
        };
        let mut made = E::atom(code, ty);
        let mut plain = true;
        for dec in f.decorator_list.iter().rev() {
            let dname = match dec {
                Expr::Call(c) => dotted(&c.func).unwrap_or_default(),
                other => dotted(other).unwrap_or_default(),
            };
            let short = dname.rsplit('.').next().unwrap_or("");
            let callee = if let Expr::Call(c) = dec { &*c.func } else { dec };
            if matches!(self.path(callee).as_deref(), Some("functools.lru_cache" | "functools.cache")) {
                made = keep(self, made, plain)?;
                continue;
            }
            if matches!(short, "wraps" | "overload" | "abstractmethod" | "override" | "final" | "no_type_check") {
                continue;
            }
            plain = false;
            let args = vec![Arg::done(made)];
            // a function called by name learns the types of what it is given
            made = if self.path(dec).is_some() || name_of(dec).is_some_and(|n| self.m.top_funcs.contains_key(n)) {
                self.call_with(dec, dec, args, &Ty::Unknown)?
            } else {
                let dec_val = self.value(dec)?;
                self.call_value(dec_val, args, at(dec))?
            };
        }
        self.assign_name(&name, made, start(s), false)
    }

    /// Whether what the function gives becomes an attribute, as with `cached_property`
    pub fn keeps_on_object(&self, id: usize) -> bool {
        self.m.funcs[id].remembers.is_some_and(|kept| kept.on_object)
    }

    /// An argument as a cache tells it from others
    fn cache_key(kind: &ParamKind, name: &str) -> String {
        let how = if matches!(kind, ParamKind::Keywords) { "asked_named" } else { "asked" };
        format!("py::{how}(&{name})?")
    }

    /// The body of a function that gives again what it gave before, if it is one
    pub fn remembering(&mut self, id: usize, ret: &str, body: String) -> R<String> {
        let Some(kept) = self.m.funcs[id].remembers else { return Ok(body) };
        let class = self.m.funcs[id].class;
        if let (true, Some(class)) = (kept.on_object, class) {
            let name = self.m.funcs[id].name.clone();
            let owner = self.declare_field(class, &name);
            let (field, back) = ((Slot::Field, owner, name.clone()), (Slot::Return, id, String::new()));
            let ty = self.fact(&back);
            self.feed(&field, &ty);
            // what the program sets it to is given as well
            let ty = self.fact(&field);
            self.feed(&back, &ty);
            let cell = format!("self.{}()", self.field_fn(owner, &name));
            let made = self.coerce(E::atom("__done", self.fact(&back)), &ty)?.own();
            let given = self.coerce(E::atom("__done", ty), &self.fact(&back))?.own();
            return Ok(format!(
                "if let Some(__done) = {cell}.peek() {{\nreturn Ok({given});\n}}\n\
                 let __done = (|| -> py::Res<{ret}> {{\n{body}}})()?;\n{cell}.set({{ let __done = __done.clone(); {made} }});\nOk(__done)\n"
            ));
        }
        let f = &self.m.funcs[id];
        let mut keys: Vec<String> = f
            .params
            .iter()
            .map(|p| match self.consts.iter().any(|c| names::const_name(c) == p.name) {
                true => Self::cache_key(&p.kind, &format!("{}_", p.name)),
                false => Self::cache_key(&p.kind, &ident(&p.name)),
            })
            .collect();
        if matches!(f.kind, FnKind::Property | FnKind::Method | FnKind::Setter) {
            keys.insert(0, "py::asked(self)?".to_string());
        }
        Ok(format!(
            "let __kept = py::Kept::of(&G_kept_{id}, {:?});\nlet __asked = py::asked_all(vec![{}], {});\n\
             if let Some(__done) = __kept.get(&__asked) {{\nreturn Ok(__done);\n}}\n\
             let __done = (move || -> py::Res<{ret}> {{\n{body}}})()?;\n__kept.put(__asked, __done.clone());\nOk(__done)\n",
            kept.most,
            keys.join(", "),
            kept.typed
        ))
    }

    fn nested_body(&mut self, id: usize) -> R<String> {
        let inner = self.context(id, self.cx.me.clone(), self.cx.layers.clone());
        let outer = std::mem::replace(&mut self.cx, inner);
        let body = self.function_body(id);
        let head = self.parameters(id);
        let ret = self.fact(&self.return_key());
        let ret = self.rust(&ret);
        self.cx = outer;
        Ok(format!("move |{}| -> py::Res<{ret}> {{\n{}}}", head.join(", "), body?))
    }

    pub fn context(&self, id: usize, me: String, layers: Vec<HashMap<String, (String, Ty)>>) -> Ctx {
        Ctx {
            func: id,
            frames: vec![Frame { kind: FrameKind::Func, label: String::new(), used: [false; 3], flag: None }],
            layers,
            assigned: Some(self.m.funcs[id].params.iter().map(|p| p.name.clone()).collect()),
            me,
            ..Ctx::default()
        }
    }

    /// `name: Type` for each parameter
    pub fn parameters(&mut self, id: usize) -> Vec<String> {
        let params: Vec<String> = self.m.funcs[id].params.iter().map(|p| p.name.clone()).collect();
        let one = |name: String| {
            let changes = self.m.funcs[id].names.get(&name).is_some_and(|l| l.sets > 1);
            let ty = self.rust(&self.fact(&local(id, &name)));
            let code = if self.consts.iter().any(|c| names::const_name(c) == name) { format!("{name}_") } else { ident(&name) };
            format!("{}{code}: {ty}", if changes { "mut " } else { "" })
        };
        params.into_iter().map(one).collect()
    }

    fn recursive(&self, id: usize) -> bool {
        let mut seen = HashSet::new();
        let mut todo = vec![id];
        while let Some(from) = todo.pop() {
            for (a, b) in &self.calls {
                if *a == from && seen.insert(*b) {
                    todo.push(*b);
                }
            }
        }
        seen.contains(&id)
    }

    /// Declarations for the variables that could not be declared in place
    fn declarations(&mut self, id: usize) -> String {
        let f = &self.m.funcs[id];
        let mut names: Vec<(u32, String)> = f
            .names
            .iter()
            .filter(|(name, _)| !f.params.iter().any(|p| p.name == **name) && !self.cx.inline.contains(*name))
            .filter(|(name, _)| {
                id != 0
                    || !(self.is_global(name)
                        || self.m.top_funcs.contains_key(*name)
                        || self.m.aliases.contains_key(*name)
                        || self.m.class_ids.contains_key(*name))
            })
            .map(|(name, l)| (l.first, name.clone()))
            .collect();
        names.sort();
        let mut out = String::new();
        for (_, name) in names {
            let code = self.local_name(&name);
            let ty = self.rust(&self.fact(&local(id, &name)));
            let key = (id, name);
            out.push_str(&if self.shared.contains(&key) {
                format!("let {code} = py::Shared::<{ty}>::empty();\n")
            } else if self.maybe.contains(&key) {
                format!("let mut {code}: Option<{ty}> = None;\n")
            } else {
                format!("let mut {code}: {ty};\n")
            });
        }
        out
    }

    /// The inside of a function; `self.cx` is already set up for it
    pub fn function_body(&mut self, id: usize) -> R<String> {
        if self.m.funcs[id].stub {
            let class = self.m.funcs[id].class.map_or(String::new(), |c| self.class(c).name.clone());
            let text = format!("'{class}' object has no attribute '{}'", self.m.funcs[id].name);
            return Ok(format!("Err(py::Exc::new(\"AttributeError\", {text:?}))\n"));
        }
        let body = self.m.funcs[id].body;
        let generator = self.m.funcs[id].generator;
        let key = (Slot::Return, id, String::new());
        let falls = !diverges(body);
        if generator {
            self.cx.yields = Some(self.temp("made"));
            if !self.fixed.contains(&key) {
                let item = self.t.site(id, usize::MAX);
                self.feed(&key, &Ty::Iter(Box::new(item)));
            }
        } else if falls && !self.fixed.contains(&key) {
            self.feed(&key, &Ty::None);
        }
        let mut first = String::new();
        if id != 0 && !generator && self.recursive(id) {
            first.push_str(&format!("let _depth = {};\n", self.up("py::enter()")));
        }
        let params: Vec<String> = self.m.funcs[id].params.iter().map(|p| p.name.clone()).collect();
        for name in params {
            if self.shared.contains(&(id, name.clone())) {
                let code = self.local_name(&name);
                first.push_str(&format!("let {code} = py::Shared::new({code});\n"));
            }
        }
        let code = self.block(body)?;
        let declared = self.declarations(id);
        let tail = if generator {
            let out = self.cx.yields.clone().unwrap_or_default();
            let Ty::Iter(item) = self.fact(&key) else { return Ok(String::new()) };
            let item = self.rust(&item);
            return Ok(format!("Ok(py::Iter::generator(move |{out}: py::Yield<{item}>| async move {{\n{first}{declared}{code}Ok(())\n}}))\n"));
        } else if !falls {
            String::new()
        } else {
            match self.full(&self.fact(&key)) {
                Ty::None | Ty::Unknown => "Ok(())\n".to_string(),
                Ty::Opt(_) => "Ok(None)\n".to_string(),
                Ty::Any => "Ok(py::Value::None)\n".to_string(),
                _ => "Err(py::Exc::new(\"TypeError\", \"a function ended without returning a value\"))\n".to_string(),
            }
        };
        Ok(format!("{first}{declared}{code}{tail}"))
    }
}

/// For a call of `.open(...)` with a written-out mode, whether it is binary
fn opened_binary(e: &Expr) -> Option<bool> {
    let Expr::Call(call) = e else { return None };
    let Expr::Attribute(attr) = &*call.func else { return None };
    if attr.attr.as_str() != "open" {
        return None;
    }
    let named = call.keywords.iter().find(|k| k.arg.as_deref() == Some("mode")).map(|k| &k.value);
    match call.args.first().or(named) {
        None => Some(false),
        Some(Expr::Constant(c)) => match &c.value {
            ast::Constant::Str(mode) => Some(mode.contains('b')),
            _ => None,
        },
        Some(_) => None,
    }
}
