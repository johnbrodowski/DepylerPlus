//! Classes. A class and everything based on it is one Rust type, so a list of
//! the base class can hold any of them, and they share the same object.
use super::names::ident;
use super::*;

fn chain(parts: Vec<(usize, String)>, other: String) -> String {
    let mut arms: Vec<(String, Vec<usize>)> = Vec::new();
    for (id, code) in parts {
        match arms.iter_mut().find(|(c, _)| *c == code) {
            Some((_, ids)) => ids.push(id),
            None => arms.push((code, vec![id])),
        }
    }
    let arms: Vec<String> = arms
        .into_iter()
        .filter(|(code, _)| *code != other)
        .map(|(code, ids)| format!("{} => {code},\n", ids.iter().map(usize::to_string).collect::<Vec<_>>().join(" | ")))
        .collect();
    if arms.is_empty() {
        other
    } else {
        format!("match self.class_id() {{\n{}_ => {other},\n}}", arms.concat())
    }
}

/// One `match` over the classes of a family for a method of the shared trait
fn by_class(family: &[usize], mut one: impl FnMut(usize) -> String) -> String {
    let parts: Vec<(usize, String)> = family.iter().map(|c| (*c, one(*c))).collect();
    let last = parts.last().map_or(String::new(), |(_, code)| code.clone());
    chain(parts, last)
}

impl Gen {
    /// A method used on a base class that only subclasses define. Python finds
    /// it on the object, so the base gets one that says the object has none.
    pub fn stub_method(&mut self, class: usize, name: &str) -> Option<usize> {
        let below = self.family(class).into_iter().filter(|c| *c != class).find_map(|c| self.method(c, name))?;
        let f = &self.m.funcs[below];
        if !matches!(f.kind, FnKind::Method | FnKind::Property) {
            return None;
        }
        let names = f.params.iter().map(|p| (p.name.clone(), Local { first: f.offset, last: f.offset, sets: 1, captured: false })).collect();
        let stub = Func {
            name: f.name.clone(),
            class: Some(class),
            parent: f.parent,
            kind: f.kind,
            self_name: f.self_name.clone(),
            params: f.params.clone(),
            body: &[],
            returns: f.returns,
            offset: f.offset,
            generator: false,
            stub: true,
            names,
            globals: Default::default(),
            nested: Default::default(),
        };
        let id = self.m.funcs.len();
        self.m.funcs.push(stub);
        self.m.classes[class].methods.push((name.to_string(), id));
        self.t.changed = true;
        Some(id)
    }

    /// The class that holds the field, declaring it here if none does yet
    pub fn declare_field(&mut self, class: usize, name: &str) -> usize {
        if let Some(owner) = self.field(class, name) {
            return owner;
        }
        // An object attribute that replaces a class attribute belongs where that
        // is defined, so that methods of the base class see it too
        let class = self.lineage(class).into_iter().rev().find(|c| self.class(*c).attrs.iter().any(|(n, _, _)| n == name)).unwrap_or(class);
        self.fields.insert((class, name.to_string()), class);
        self.t.changed = true;
        // A class based on this one may have been seen first: move its field up
        for c in self.family(class).into_iter().filter(|c| *c != class) {
            if self.fields.remove(&(c, name.to_string())).is_some() {
                let old = (Slot::Field, c, name.to_string());
                let new = (Slot::Field, class, name.to_string());
                if self.fixed.remove(&old) {
                    if let Some(ty) = self.facts.remove(&old) {
                        self.fix(new, ty);
                    }
                } else if let Some(ty) = self.facts.remove(&old) {
                    self.feed(&new, &ty);
                }
            }
        }
        class
    }

    pub fn is_data(&self, class: usize) -> bool {
        self.lineage(class).into_iter().any(|c| self.class(c).data.is_some())
    }

    /// Methods Python calls without being asked to by name
    pub fn special_methods(&mut self) {
        for class in 0..self.m.classes.len() {
            if let Some(id) = self.method(class, "__format__") {
                if let Some(spec) = self.m.funcs[id].params.first() {
                    let key = local(self.canon(id), &spec.name.clone());
                    self.feed(&key, &Ty::Str);
                }
            }
            for name in ["__eq__", "__lt__", "__le__", "__gt__", "__ge__"] {
                let Some(id) = self.method(class, name) else { continue };
                let id = self.canon(id);
                let Some(other) = self.m.funcs[id].params.first() else { continue };
                if other.ann.is_none() {
                    let key = local(id, &other.name.clone());
                    let ty = Ty::Class(self.m.funcs[id].class.unwrap_or(class));
                    self.feed(&key, &ty);
                }
            }
        }
    }

    /// Every definition of a method takes and gives the same types
    pub fn unify_overrides(&mut self) -> R<()> {
        for id in 0..self.m.funcs.len() {
            let f = &self.m.funcs[id];
            if f.class.is_none() || f.name == "__init__" || f.kind == FnKind::Setter || self.canon(id) != id {
                continue;
            }
            let all = self.overrides(id);
            if all.len() < 2 {
                continue;
            }
            let count = f.params.len();
            if let Some(other) = all.iter().find(|i| self.m.funcs[**i].params.len() != count) {
                return no(self.m.funcs[*other].offset, "an override with a different number of parameters");
            }
            let mut slots: Vec<Vec<Key>> = (0..count).map(|i| all.iter().map(|f| local(*f, &self.m.funcs[*f].params[i].name)).collect()).collect();
            slots.push(all.iter().map(|f| (Slot::Return, *f, String::new())).collect());
            for keys in slots {
                let known: Vec<Ty> = keys.iter().filter_map(|k| self.facts.get(k).cloned()).collect();
                for key in &keys {
                    for ty in &known {
                        self.feed(key, ty);
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether a field may be read before anything has set it
    pub fn find_late_fields(&mut self) {
        let fields: Vec<(usize, String)> = self.fields.keys().cloned().collect();
        for (class, name) in fields {
            if self.is_data(class) && self.class(class).fields.iter().any(|f| f.name == name) {
                continue;
            }
            let set = self.method(class, "__init__").is_some_and(|id| {
                let me = self.m.funcs[id].self_name.clone().unwrap_or_default();
                always_sets(self.m.funcs[id].body, &format!("{me}.{name}"))
            });
            if !set {
                self.late.insert((class, name));
            }
        }
    }

    // --------------------------------------------------------- writing ----

    fn method_code(&mut self, id: usize) -> R<String> {
        let kind = self.m.funcs[id].kind;
        // A generator outlives the call, so it keeps its own handle on the object
        let owned = self.m.funcs[id].generator && !matches!(kind, FnKind::Static | FnKind::ClassMethod);
        self.cx = self.context(id, if owned { "me_" } else { "self" }.to_string(), Vec::new());
        let mut body = self.function_body(id)?;
        if owned {
            body.insert_str(0, "let me_ = self.clone();\n");
        }
        let mut head = self.parameters(id);
        if !matches!(kind, FnKind::Static | FnKind::ClassMethod) {
            head.insert(0, "&self".to_string());
        }
        let ret = self.rust(&self.fact(&(Slot::Return, id, String::new())));
        Ok(format!("pub fn {}({}) -> py::Res<{ret}> {{\n{body}}}\n", self.impl_fn(id), head.join(", ")))
    }

    /// The method run for an object of each class, when subclasses differ
    fn dispatcher(&mut self, canon: usize) -> R<Option<String>> {
        let f = &self.m.funcs[canon];
        let skip = f.name == "__init__" || matches!(f.kind, FnKind::Setter | FnKind::Static | FnKind::ClassMethod);
        let Some(class) = f.class.filter(|_| !skip && self.canon(canon) == canon && self.overrides(canon).len() >= 2) else {
            return Ok(None);
        };
        let name = f.name.clone();
        let count = f.params.len();
        let types: Vec<String> = (0..count).map(|i| self.rust(&self.fact(&local(canon, &self.m.funcs[canon].params[i].name)))).collect();
        let head: Vec<String> = types.iter().enumerate().map(|(i, t)| format!("p{i}: {t}")).collect();
        let args = (0..count).map(|i| format!("p{i}")).collect::<Vec<_>>().join(", ");
        let found: Vec<(usize, usize)> = self.family(class).into_iter().filter_map(|c| Some((c, self.method(c, &name)?))).collect();
        if self.strict {
            found.iter().try_for_each(|(_, id)| self.same_signature(canon, *id))?;
        }
        let parts: Vec<(usize, String)> = found.into_iter().map(|(c, id)| (c, format!("self.{}({args})", self.impl_fn(id)))).collect();
        let body = chain(parts, format!("self.{}({args})", self.impl_fn(canon)));
        let ret = self.rust(&self.fact(&(Slot::Return, canon, String::new())));
        let head = std::iter::once("&self".to_string()).chain(head).collect::<Vec<_>>().join(", ");
        Ok(Some(format!("pub fn {}({head}) -> py::Res<{ret}> {{\n{body}\n}}\n", self.method_fn(canon))))
    }

    /// The methods of a family are called through one signature, so each has to
    /// take and give what the first one does
    fn same_signature(&self, first: usize, other: usize) -> R<()> {
        let (a, b) = (&self.m.funcs[first], &self.m.funcs[other]);
        let result = |id| (Slot::Return, id, String::new());
        let params = a.params.iter().zip(&b.params).map(|(p, q)| (local(first, &p.name), local(other, &q.name), q.name.as_str()));
        for (one, two, name) in params.chain(std::iter::once((result(first), result(other), "return"))) {
            let (want, have) = (self.fact(&one), self.fact(&two));
            if self.rust(&want) != self.rust(&have) {
                let what = if name == "return" { "a result".to_string() } else { format!("a parameter `{name}`") };
                let (have, want) = (self.show(&self.full(&have)), self.show(&self.full(&want)));
                return self.no(b.offset as u32, format!("an override of {} with {what} of type {have} where the base has {want}", b.name));
            }
        }
        Ok(())
    }

    /// `new`, or `new_Name` for each class of a family
    fn constructor(&mut self, class: usize) -> String {
        let name = self.rust(&Ty::Class(class));
        let new = self.new_fn(class);
        let exception = self.class(class).exc_base.is_some();
        let make = format!("let __obj = {name}::blank({class});\n");
        let store = |values: String| format!("__obj.exc_args().set(py::Tup::new({values}));\n");
        if let Some(init) = self.method(class, "__init__") {
            let head: Vec<String> = self.parameters(init).iter().map(|p| p.strip_prefix("mut ").unwrap_or(p).to_string()).collect();
            let params: Vec<String> = head.iter().map(|p| p.split(':').next().unwrap_or("").to_string()).collect();
            let mut body = make;
            if exception {
                // `e.args` holds the very objects that were passed, unless
                // `super().__init__` puts its own arguments in their place
                let replaced = self.args_replaced(init);
                if !replaced {
                    let taken: Vec<String> = self.m.funcs[init].params.iter().map(|p| p.name.clone()).collect();
                    taken.iter().for_each(|p| self.hand_out(&local(init, p)));
                }
                let how = if replaced { "py::look" } else { "py::value" };
                let values: Vec<String> = params.iter().map(|p| format!("{how}(&{p})")).collect();
                body.push_str(&store(format!("vec![{}]", values.join(", "))));
            }
            body.push_str(&format!("__obj.{}({})?;\n", self.impl_fn(init), params.join(", ")));
            return format!("pub fn {new}({}) -> py::Res<{name}> {{\n{body}Ok(__obj)\n}}\n", head.join(", "));
        }
        if let Some(fields) = self.data_fields(class) {
            let mut head = Vec::new();
            let mut body = make;
            let mut values = Vec::new();
            for (c, i) in fields {
                let field = self.class(c).fields[i].name.clone();
                let owner = self.field(c, &field).unwrap_or(c);
                if exception {
                    self.hand_out(&(Slot::Field, owner, field.clone()));
                }
                let ty = self.rust(&self.fact(&(Slot::Field, owner, field.clone())));
                let code = ident(&field);
                head.push(format!("{code}: {ty}"));
                values.push(format!("py::value(&{code})"));
                body.push_str(&format!("__obj.{}().set({code});\n", self.field_fn(owner, &field)));
            }
            if exception {
                body = body.replacen(";\n", &format!(";\n{}", store(format!("vec![{}]", values.join(", ")))), 1);
            }
            if let Some(post) = self.method(class, "__post_init__") {
                body.push_str(&format!("__obj.{}()?;\n", self.method_fn(post)));
            }
            return format!("pub fn {new}({}) -> py::Res<{name}> {{\n{body}Ok(__obj)\n}}\n", head.join(", "));
        }
        if exception {
            let body = make + &store("args".to_string());
            return format!("pub fn {new}(args: Vec<py::Value>) -> py::Res<{name}> {{\n{body}Ok(__obj)\n}}\n");
        }
        if let Some(base) = self.class(class).builtin_base.clone() {
            return match base.as_str() {
                "str" => format!("pub fn {new}(v: py::Str) -> py::Res<{name}> {{\n{make}__obj.__inner().set(v);\nOk(__obj)\n}}\n"),
                "int" => format!("pub fn {new}(v: i64) -> py::Res<{name}> {{\n{make}__obj.__inner().set(v);\nOk(__obj)\n}}\n"),
                _ => format!("pub fn {new}() -> py::Res<{name}> {{\n{make}Ok(__obj)\n}}\n"),
            };
        }
        format!("pub fn {new}() -> py::Res<{name}> {{\n{make}Ok(__obj)\n}}\n")
    }

    /// Sets the fields of a dataclass base when `super().__init__` is called
    fn data_setter(&mut self, class: usize) -> Option<String> {
        let wanted = self.m.classes.iter().any(|c| c.base == Some(class));
        let fields = self.data_fields(class).filter(|_| wanted)?;
        let mut head = vec!["&self".to_string()];
        let mut body = String::new();
        for (c, i) in fields {
            let field = self.class(c).fields[i].name.clone();
            let owner = self.field(c, &field).unwrap_or(c);
            let ty = self.rust(&self.fact(&(Slot::Field, owner, field.clone())));
            head.push(format!("{}: {ty}", ident(&field)));
            body.push_str(&format!("self.{}().set({});\n", self.field_fn(owner, &field), ident(&field)));
        }
        Some(format!("pub fn {}_data({}) {{\n{body}}}\n", self.class(class).name, head.join(", ")))
    }

    /// `self.method(...)` for the methods of the shared trait
    fn ask(&self, class: usize, method: &str) -> Option<String> {
        let id = self.method(class, method)?;
        Some(format!("py::must(self.{}())", self.method_fn(id)))
    }

    fn field_names(&self, class: usize) -> Vec<(usize, String)> {
        let Some(fields) = self.data_fields(class) else { return Vec::new() };
        let one = |(c, i): (usize, usize)| {
            let name = self.class(c).fields[i].name.clone();
            (self.field(c, &name).unwrap_or(c), name)
        };
        fields.into_iter().map(one).collect()
    }

    fn repr_of(&self, class: usize) -> String {
        if let Some(call) = self.ask(class, "__repr__") {
            return format!("py::Py::py_str(&{call})");
        }
        if self.class(class).exc_base.is_some() {
            return "{\nlet args: Vec<String> = self.exc_args().get().iter().map(|v| py::Py::repr(&v)).collect();\nformat!(\"{}({})\", py::Object::class_name(self), args.join(\", \"))\n}".to_string();
        }
        if let Some(base) = &self.class(class).builtin_base {
            return match base.as_str() {
                "str" | "int" => "py::Py::repr(&self.__inner().get())".to_string(),
                _ => "py::Py::repr(self.__inner())".to_string(),
            };
        }
        if self.class(class).library == Some("thread") {
            return "self.__library().describe(py::Object::class_name(self))".to_string();
        }
        if self.is_data(class) {
            let parts: Vec<String> = self
                .field_names(class)
                .into_iter()
                .map(|(owner, name)| format!("format!(\"{name}={{}}\", py::Py::repr(&self.{}().get()))", self.field_fn(owner, &name)))
                .collect();
            return format!("{{\nlet parts: Vec<String> = vec![{}];\nformat!(\"{{}}({{}})\", py::Object::class_name(self), parts.join(\", \"))\n}}", parts.join(", "));
        }
        "format!(\"<__main__.{} object at 0x{:016X}>\", py::Object::class_name(self), py::Object::address(self))".to_string()
    }

    fn str_of(&self, class: usize) -> String {
        if let Some(call) = self.ask(class, "__str__") {
            return format!("py::Py::py_str(&{call})");
        }
        if let Some(base) = &self.class(class).builtin_base {
            if self.method(class, "__repr__").is_none() {
                return match base.as_str() {
                    "str" | "int" => "py::Py::py_str(&self.__inner().get())".to_string(),
                    _ => "py::Py::py_str(self.__inner())".to_string(),
                };
            }
        }
        match &self.class(class).exc_base {
            Some(base) if self.method(class, "__repr__").is_none() => format!("py::exc_text({base:?}, &self.exc_args().get().0)"),
            _ => "py::Object::obj_repr(self)".to_string(),
        }
    }

    fn truth_of(&self, class: usize) -> String {
        if let Some(call) = self.ask(class, "__bool__") {
            return format!("py::Py::truthy(&{call})");
        }
        if let Some(base) = &self.class(class).builtin_base {
            if self.method(class, "__len__").is_none() {
                return match base.as_str() {
                    "str" | "int" => "py::Py::truthy(&self.__inner().get())".to_string(),
                    _ => "py::Py::truthy(self.__inner())".to_string(),
                };
            }
        }
        match self.ask(class, "__len__") {
            Some(call) => format!("py::Py::truthy(&{call})"),
            None => "true".to_string(),
        }
    }

    /// `__eq__`, `__lt__` and friends called with another object of the family
    fn compare_with(&mut self, id: usize, other: &str) -> String {
        let call = self.call_with_other(id, other);
        format!("py::Py::truthy(&py::must({call}))")
    }

    fn call_with_other(&mut self, id: usize, other: &str) -> String {
        let canon = self.canon(id);
        let Some(param) = self.m.funcs[canon].params.first().map(|p| p.name.clone()) else { return "Ok::<bool, py::Exc>(false)".to_string() };
        let arg = match self.full(&self.fact(&local(canon, &param))) {
            Ty::Any => format!("py::value({other})"),
            Ty::Opt(_) => format!("Some({other}.clone())"),
            _ => format!("{other}.clone()"),
        };
        format!("self.{}({arg})", self.method_fn(id))
    }

    fn equal_of(&mut self, class: usize) -> String {
        if let Some(id) = self.method(class, "__eq__") {
            return self.compare_with(id, "other");
        }
        if self.is_data(class) && !self.lineage(class).iter().any(|c| self.class(*c).data.as_ref().is_some_and(|d| d.no_eq)) {
            let mut all = vec!["self.class_id() == other.class_id()".to_string()];
            for (owner, name) in self.field_names(class) {
                let f = self.field_fn(owner, &name);
                all.push(format!("py::eq(&self.{f}().get(), &other.{f}().get())"));
            }
            return all.join(" && ");
        }
        if let Some(base) = &self.class(class).builtin_base {
            return match base.as_str() {
                "str" | "int" => "py::eq(&self.__inner().get(), &other.__inner().get())".to_string(),
                _ => "py::eq(self.__inner(), other.__inner())".to_string(),
            };
        }
        "py::Object::address(self) == py::Object::address(other)".to_string()
    }

    fn hash_of(&self, class: usize) -> String {
        if let Some(call) = self.ask(class, "__hash__") {
            return format!("py::Py::py_hash(&{call})");
        }
        if self.class(class).data.as_ref().is_some_and(|d| d.frozen) {
            let parts: String = self
                .field_names(class)
                .into_iter()
                .map(|(owner, name)| format!("h = h.wrapping_mul(1000003) ^ py::Py::py_hash(&self.{}().get());\n", self.field_fn(owner, &name)))
                .collect();
            return format!("{{\nlet mut h: u64 = 0;\n{parts}h\n}}");
        }
        if let Some(base) = &self.class(class).builtin_base {
            if matches!(base.as_str(), "str" | "int") {
                return "py::Py::py_hash(&self.__inner().get())".to_string();
            }
        }
        "py::Object::address(self) as u64".to_string()
    }

    fn compares(&self, class: usize) -> bool {
        ["__lt__", "__le__", "__gt__", "__ge__"].iter().any(|name| self.method(class, name).is_some())
    }

    fn is_ordered_data(&self, class: usize) -> bool {
        !self.compares(class) && self.class(class).data.as_ref().is_some_and(|d| d.order)
    }

    /// The comparison methods of a class, each by the sign that calls it
    fn rich_of(&mut self, class: usize) -> String {
        if self.is_ordered_data(class) {
            return "Some(py::Object::obj_cmp(self, other).map(|order| match op {\npy::Cmp::Lt => order.is_lt(),\npy::Cmp::Le => order.is_le(),\npy::Cmp::Gt => order.is_gt(),\npy::Cmp::Ge => order.is_ge(),\n}))".to_string();
        }
        let mut arms = String::new();
        for (name, sign) in [("__lt__", "Lt"), ("__le__", "Le"), ("__gt__", "Gt"), ("__ge__", "Ge")] {
            if let Some(id) = self.method(class, name) {
                let call = self.call_with_other(id, "other");
                arms.push_str(&format!("py::Cmp::{sign} => Some({call}.map(|answer| py::Py::truthy(&answer))),\n"));
            }
        }
        format!("match op {{\n{arms}_ => None,\n}}")
    }

    fn order_of(&mut self, class: usize) -> String {
        if self.is_ordered_data(class) {
            let parts: String = self
                .field_names(class)
                .into_iter()
                .map(|(owner, name)| {
                    let f = self.field_fn(owner, &name);
                    format!("match py::Py::py_cmp(&self.{f}().get(), &other.{f}().get())? {{\nstd::cmp::Ordering::Equal => {{}}\norder => return Ok(order),\n}}\n")
                })
                .collect();
            return format!("{{\n{parts}Ok(std::cmp::Ordering::Equal)\n}}");
        }
        "py::rich_order(self, other)".to_string()
    }

    /// Whether this `__init__` is certain to lead to the built-in one, which
    /// takes the place of the arguments kept when the exception was made
    fn args_replaced(&self, init: usize) -> bool {
        let base = self.m.funcs[init].class.and_then(|c| self.class(c).base);
        calls_base_init(self.m.funcs[init].body) && base.and_then(|c| self.method(c, "__init__")).is_none_or(|next| self.args_replaced(next))
    }

    /// What is kept here is also reached by code that does not know its type,
    /// so it has to be the same object to both
    fn hand_out(&mut self, key: &Key) {
        let ty = self.t.see(&self.fact(key));
        self.t.escape(&ty);
    }

    fn value_of_attribute(&mut self, class: usize, name: &str) -> Option<String> {
        if let Some(id) = self.method(class, name).filter(|i| self.m.funcs[*i].kind == FnKind::Property) {
            self.hand_out(&(Slot::Return, id, String::new()));
            return Some(format!("Ok(py::value(&self.{}()?))", self.method_fn(id)));
        }
        if let Some(owner) = self.field(class, name) {
            let cell = self.field_fn(owner, name);
            self.hand_out(&(Slot::Field, owner, name.to_string()));
            if let Some(holder) = self.attr_owner(class, name) {
                self.hand_out(&(Slot::Attr, holder, name.to_string()));
                let shared = format!("py::global(&{}, {name:?})?", self.attr_static(holder, name));
                return Some(format!("Ok(match self.{cell}().peek() {{ Some(v) => py::value(&v), None => py::value(&{shared}) }})"));
            }
            let class = self.class(class).name.clone();
            return Some(format!("Ok(py::value(&self.{cell}().try_get({class:?}, {name:?})?))"));
        }
        let owner = self.attr_owner(class, name)?;
        self.hand_out(&(Slot::Attr, owner, name.to_string()));
        Some(format!("Ok(py::value(&py::global(&{}, {name:?})?))", self.attr_static(owner, name)))
    }

    fn call_of_method(&mut self, class: usize, name: &str) -> Option<String> {
        let id = self.method(class, name).filter(|i| self.m.funcs[*i].kind == FnKind::Method)?;
        let canon = self.canon(id);
        let simple = self.m.funcs[id].params.iter().all(|p| p.kind == ParamKind::Normal);
        let needed = self.m.funcs[id].params.iter().filter(|p| p.default.is_none()).count();
        let params: Vec<String> = self.m.funcs[canon].params.iter().map(|p| p.name.clone()).collect();
        if simple {
            params.iter().for_each(|p| self.hand_out(&local(canon, p)));
            self.hand_out(&(Slot::Return, canon, String::new()));
        }
        let args: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let ty = self.rust(&self.fact(&local(canon, p)));
                format!("py::cast::<{ty}>(&args[{i}])?")
            })
            .collect();
        let count = params.len();
        let shown = format!("{}.{name}()", self.class(class).name);
        if !simple {
            return Some(format!("{{ let _ = args; py::cannot(\"calling {shown} on a value of unknown type\") }}"));
        }
        let short = if needed < count {
            format!("py::cannot(\"calling {shown} without all its arguments on a value of unknown type\")")
        } else {
            format!("return Err(py::Exc::new(\"TypeError\", \"{shown} is missing an argument\"))")
        };
        let takes = if needed < count { format!("from {} to {}", needed + 1, count + 1) } else { format!("{}", count + 1) };
        let plural = if count == 0 { "" } else { "s" };
        let checks = format!(
            "if args.len() < {count} {{ {short} }}\nif args.len() > {count} {{ return Err(py::Exc::new(\"TypeError\", &format!(\"{shown} takes {takes} positional argument{plural} but {{}} {{}} given\", args.len() + 1, if args.is_empty() {{ \"was\" }} else {{ \"were\" }}))) }}\n"
        );
        Some(format!("{{ {checks}Ok(py::value(&self.{}({})?)) }}", self.method_fn(id), args.join(", ")))
    }

    fn object_trait(&mut self, root: usize, family: &[usize]) -> String {
        let name = self.rust(&Ty::Class(root));
        let class_name = by_class(family, |c| format!("{:?}", self.class(c).name));
        let classes = by_class(family, |c| {
            let mut names: Vec<String> = self.lineage(c).into_iter().map(|b| format!("{:?}", crate::link::identity(&self.class(b).name))).collect();
            if let Some(base) = &self.class(c).exc_base {
                names.push(format!("{base:?}"));
            }
            if let Some(base) = &self.class(c).builtin_base {
                names.push(format!("{base:?}"));
            }
            format!("&[{}]", names.join(", "))
        });
        let repr = by_class(family, |c| self.repr_of(c));
        let text = by_class(family, |c| self.str_of(c));
        let truth = by_class(family, |c| self.truth_of(c));
        let equal = by_class(family, |c| self.equal_of(c));
        let hash = by_class(family, |c| self.hash_of(c));
        let order = by_class(family, |c| self.order_of(c));
        let rich = by_class(family, |c| self.rich_of(c));
        let compares = by_class(family, |c| self.compares(c).to_string());
        let none = "Err(py::no_attribute(py::Object::class_name(self), name))";
        let mut attrs: Vec<String> = self.dyn_attrs.iter().cloned().collect();
        attrs.sort();
        let mut calls: Vec<String> = self.dyn_calls.iter().cloned().collect();
        calls.sort();
        let mut attr_arms = String::new();
        for a in attrs {
            let parts: Vec<(usize, String)> = family.iter().filter_map(|c| Some((*c, self.value_of_attribute(*c, &a)?))).collect();
            if !parts.is_empty() {
                attr_arms.push_str(&format!("{a:?} => {},\n", chain(parts, none.to_string())));
            }
        }
        let mut call_arms = String::new();
        for m in calls {
            let parts: Vec<(usize, String)> = family.iter().filter_map(|c| Some((*c, self.call_of_method(*c, &m)?))).collect();
            if !parts.is_empty() {
                call_arms.push_str(&format!("{m:?} => {},\n", chain(parts, none.to_string())));
            }
        }
        let args = match self.class(root).exc_base {
            Some(_) => "fn obj_args(&self) -> Vec<py::Value> {\nself.exc_args().get().iter().collect()\n}\n",
            None => "",
        };
        let mut out = format!(
            "impl py::Object for {name} {{\n\
             fn class_name(&self) -> &'static str {{\n{class_name}\n}}\n\
             fn classes(&self) -> &'static [&'static str] {{\n{classes}\n}}\n\
             fn address(&self) -> usize {{\nstd::rc::Rc::as_ptr(&self.0) as *const u8 as usize\n}}\n\
             fn obj_repr(&self) -> String {{\n{repr}\n}}\n\
             fn obj_str(&self) -> String {{\n{text}\n}}\n\
             fn obj_truthy(&self) -> bool {{\n{truth}\n}}\n\
             fn obj_eq(&self, other: &Self) -> bool {{\n{equal}\n}}\n\
             fn obj_hash(&self) -> u64 {{\n{hash}\n}}\n\
             fn obj_cmp(&self, other: &Self) -> py::Res<std::cmp::Ordering> {{\nlet _ = other;\n{order}\n}}\n\
             fn obj_rich(&self, op: py::Cmp, other: &Self) -> Option<py::Res<bool>> {{\nlet _ = other;\n{rich}\n}}\n\
             fn obj_compares(&self) -> bool {{\n{compares}\n}}\n{args}"
        );
        if family.iter().any(|c| self.method(*c, "__format__").is_some()) {
            let format = by_class(family, |c| match self.method(c, "__format__") {
                Some(id) => format!("self.{}(py::Str::from(spec)).map(|text| text.to_string())", self.method_fn(id)),
                None if self.method(c, "__str__").is_some() => "if spec.is_empty() { Ok(py::Object::obj_str(self)) } else { Err(py::Exc::new(\"TypeError\", \"unsupported format string passed to __format__\")) }".to_string(),
                None => "Ok(py::Object::obj_str(self))".to_string(),
            });
            out.push_str(&format!("fn obj_format(&self, spec: &str) -> py::Res<String> {{\n{format}\n}}\n"));
        }
        if !attr_arms.is_empty() {
            out.push_str(&format!("fn attr(&self, name: &str) -> py::Res<py::Value> {{\nmatch name {{\n{attr_arms}_ => {none},\n}}\n}}\n"));
        }
        if !call_arms.is_empty() {
            out.push_str(&format!("fn call(&self, name: &str, args: Vec<py::Value>) -> py::Res<py::Value> {{\nmatch name {{\n{call_arms}_ => {{\nlet _ = args;\n{none}\n}}\n}}\n}}\n"));
        }
        out + "}\n"
    }

    /// The Rust type for a class without a base, and everything based on it
    pub fn class_code(&mut self, root: usize) -> R<String> {
        let name = self.rust(&Ty::Class(root));
        let family = self.family(root);
        let mut fields: Vec<(usize, String)> = self.fields.keys().filter(|(c, _)| family.contains(c)).cloned().collect();
        fields.sort();
        let mut slots = String::from("__class: u16,\n");
        let mut defaults = String::from("__class,\n");
        let mut inherent = format!("fn blank(__class: u16) -> {name} {{\n{name}(std::rc::Rc::new({name}_Data::new(__class)))\n}}\n");
        inherent.push_str("pub fn class_id(&self) -> u16 {\nself.0.__class\n}\n");
        for (owner, field) in &fields {
            let code = self.field_fn(*owner, field);
            let ty = self.rust(&self.fact(&(Slot::Field, *owner, field.clone())));
            slots.push_str(&format!("{code}: py::Field<{ty}>,\n"));
            defaults.push_str(&format!("{code}: Default::default(),\n"));
            inherent.push_str(&format!("pub fn {code}(&self) -> &py::Field<{ty}> {{\n&self.0.{code}\n}}\n"));
        }
        if let Some(library) = self.class(root).library {
            let kind = if library == "thread" { "py::thread::Thread" } else { "py::server::Handler" };
            slots.push_str(&format!("__library: {kind},\n"));
            defaults.push_str("__library: Default::default(),\n");
            inherent.push_str(&format!("pub fn __library(&self) -> &{kind} {{\n&self.0.__library\n}}\n"));
        }
        if self.class(root).exc_base.is_some() {
            slots.push_str("__exc: py::Field<py::Tup<py::Value>>,\n");
            defaults.push_str("__exc: Default::default(),\n");
            inherent.push_str("pub fn exc_args(&self) -> &py::Field<py::Tup<py::Value>> {\n&self.0.__exc\n}\n");
        }
        if let Some(base) = self.class(root).builtin_base.clone() {
            let (fty, def) = match base.as_str() {
                "str" => ("py::Field<py::Str>", "Default::default()"),
                "int" => ("py::Field<i64>", "Default::default()"),
                "dict" => ("py::Dict<py::Value, py::Value>", "py::Dict::new(vec![])"),
                _ => ("py::List<py::Value>", "py::List::new(vec![])"),
            };
            slots.push_str(&format!("__inner: {fty},\n"));
            defaults.push_str(&format!("__inner: {def},\n"));
            inherent.push_str(&format!("pub fn __inner(&self) -> &{fty} {{\n&self.0.__inner\n}}\n"));
        }
        for class in &family {
            inherent.push_str(&self.constructor(*class));
            if self.class(*class).data.is_some() {
                inherent.push_str(&self.data_setter(*class).unwrap_or_default());
            }
            let methods: Vec<(String, usize)> = self.class(*class).methods.clone();
            for (i, (key, id)) in methods.iter().enumerate() {
                // A later definition of the same name replaces an earlier one
                if methods[i + 1..].iter().any(|(k, _)| k == key) {
                    continue;
                }
                inherent.push_str(&self.method_code(*id)?);
                inherent.push_str(&self.dispatcher(*id)?.unwrap_or_default());
            }
        }
        let object = self.object_trait(root, &family);
        Ok(format!(
            "#[allow(non_camel_case_types)]\nstruct {name}_Data {{\n{slots}}}\nimpl {name}_Data {{\nfn new(__class: u16) -> Self {{\nSelf {{\n{defaults}}}\n}}\n}}\n\
             #[derive(Clone)]\npub struct {name}(std::rc::Rc<{name}_Data>);\nimpl {name} {{\n{inherent}}}\n{object}"
        ))
    }

    // ------------------------------------------------------------ enums ----

    fn enum_values(&mut self, class: usize) -> R<Vec<(String, String)>> {
        let attrs: Vec<(String, X)> = self.class(class).attrs.iter().map(|(n, v, _)| (n.clone(), *v)).filter(|(n, _)| !n.starts_with('_')).collect();
        let key = (Slot::Attr, class, "value".to_string());
        let mut out = Vec::new();
        let mut next = 1i64;
        self.cx = self.context(0, String::new(), Vec::new());
        for (name, value) in attrs {
            let auto = matches!(value, Expr::Call(c) if self.path(&c.func).as_deref() == Some("enum.auto"));
            let made = if auto {
                E::atom(next.to_string(), Ty::Int)
            } else {
                if has_call(value) {
                    return no(at(value), "an enum value that is worked out by a call");
                }
                self.expr(value, &Ty::Unknown)?
            };
            if let Expr::Constant(c) = value {
                if let rustpython_parser::ast::Constant::Int(n) = &c.value {
                    next = n.to_string().parse().unwrap_or(next);
                }
            }
            next += 1;
            let made = self.store(&key, made)?;
            out.push((name, expr::typed(&made)));
        }
        Ok(out)
    }

    /// Teach the types of enum values before anything reads them
    pub fn learn_enum(&mut self, class: usize) {
        let _ = self.enum_values(class);
    }

    pub fn enum_code(&mut self, class: usize) -> R<String> {
        let name = self.rust(&Ty::Class(class));
        let shown = self.class(class).name.clone();
        let kind = crate::link::identity(&shown);
        let members = self.enum_values(class)?;
        let variants: Vec<String> = members.iter().map(|(n, _)| ident(n)).collect();
        let value = self.rust(&self.fact(&(Slot::Attr, class, "value".to_string())));
        let arms = |f: &dyn Fn(&str, &str) -> String| members.iter().map(|(n, v)| f(n, v)).collect::<String>();
        let names = arms(&|n, _| format!("{name}::{} => py::s({n:?}),\n", ident(n)));
        let values = arms(&|n, v| format!("{name}::{} => {v},\n", ident(n)));
        let by_name = arms(&|n, _| format!("{n:?} => Ok({name}::{}),\n", ident(n)));
        let mut inherent = format!(
            "pub fn all() -> Vec<{name}> {{\nvec![{}]\n}}\n\
             pub fn name(&self) -> py::Str {{\nmatch *self {{\n{names}}}\n}}\n\
             pub fn value(&self) -> {value} {{\nmatch *self {{\n{values}}}\n}}\n\
             pub fn by_name(name: &py::Str) -> py::Res<{name}> {{\nmatch &**name {{\n{by_name}_ => Err(py::Exc::with_args(\"KeyError\", vec![py::value(name)])),\n}}\n}}\n\
             pub fn by_value(value: &{value}) -> py::Res<{name}> {{\n{name}::all().into_iter().find(|m| py::eq(&m.value(), value)).ok_or_else(|| py::Exc::new(\"ValueError\", &format!(\"{{}} is not a valid {shown}\", py::Py::repr(value))))\n}}\n",
            variants.iter().map(|v| format!("{name}::{v}")).collect::<Vec<_>>().join(", ")
        );
        let methods: Vec<(String, usize)> = self.class(class).methods.clone();
        for (_, id) in methods {
            inherent.push_str(&self.method_code(id)?);
        }
        let repr = match self.ask(class, "__repr__") {
            Some(call) => format!("py::Py::py_str(&{call})"),
            None => format!("format!(\"<{shown}.{{}}: {{}}>\", py::Py::py_str(&self.name()), py::Py::repr(&self.value()))"),
        };
        let text = match self.ask(class, "__str__") {
            Some(call) => format!("py::Py::py_str(&{call})"),
            None if self.class(class).int_enum => "py::Py::py_str(&self.value())".to_string(),
            None => format!("format!(\"{shown}.{{}}\", py::Py::py_str(&self.name()))"),
        };
        let order = if self.class(class).int_enum {
            "py::Py::py_cmp(&self.value(), &other.value())".to_string()
        } else {
            format!("Err(py::Exc::new(\"TypeError\", \"'<' not supported between instances of '{shown}' and '{shown}'\"))")
        };
        Ok(format!(
            "#[allow(non_camel_case_types)]\n#[derive(Clone, Copy, PartialEq, Eq, Hash)]\npub enum {name} {{\n{},\n}}\nimpl {name} {{\n{inherent}}}\n\
             impl py::Object for {name} {{\n\
             fn class_name(&self) -> &'static str {{\n{shown:?}\n}}\n\
             fn classes(&self) -> &'static [&'static str] {{\n&[{kind:?}]\n}}\n\
             fn address(&self) -> usize {{\n*self as usize + 1\n}}\n\
             fn obj_repr(&self) -> String {{\n{repr}\n}}\n\
             fn obj_str(&self) -> String {{\n{text}\n}}\n\
             fn obj_eq(&self, other: &Self) -> bool {{\nself == other\n}}\n\
             fn obj_hash(&self) -> u64 {{\n*self as u64\n}}\n\
             fn obj_cmp(&self, other: &Self) -> py::Res<std::cmp::Ordering> {{\nlet _ = other;\n{order}\n}}\n\
             fn attr(&self, name: &str) -> py::Res<py::Value> {{\nmatch name {{\n\"name\" => Ok(py::value(&self.name())),\n\"value\" => Ok(py::value(&self.value())),\n_ => Err(py::no_attribute({shown:?}, name)),\n}}\n}}\n\
             }}\n",
            variants.join(",\n")
        ))
    }
}

/// Whether these statements are certain to run `super().__init__`
fn calls_base_init(body: Body) -> bool {
    body.iter().any(|s| {
        let Stmt::Expr(e) = s else { return false };
        let Expr::Call(call) = &*e.value else { return false };
        let Expr::Attribute(a) = &*call.func else { return false };
        a.attr.as_str() == "__init__" && matches!(&*a.value, Expr::Call(c) if name_of(&c.func) == Some("super"))
    })
}

/// Whether every way through these statements sets `path`
fn always_sets(body: Body, path: &str) -> bool {
    body.iter().any(|s| match s {
        Stmt::Assign(a) => a.targets.iter().any(|t| sets(t, path)),
        Stmt::AnnAssign(a) => a.value.is_some() && sets(&a.target, path),
        Stmt::If(x) => always_sets(&x.body, path) && (always_sets(&x.orelse, path) || diverges_by_raise(&x.orelse)),
        Stmt::With(x) => always_sets(&x.body, path),
        _ => false,
    })
}
fn diverges_by_raise(body: Body) -> bool {
    body.iter().any(|s| matches!(s, Stmt::Raise(_)))
}
fn sets(target: &Expr, path: &str) -> bool {
    match target {
        Expr::Tuple(t) => t.elts.iter().any(|x| sets(x, path)),
        _ => dotted(target).as_deref() == Some(path),
    }
}
