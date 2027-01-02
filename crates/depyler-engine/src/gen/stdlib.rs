//! `base64`, `hashlib`, `struct`, `bisect`, `functools.partial`, `textwrap`, `warnings`
//! and `logging`
use super::builtins::Given;
use super::call::Arg;
use super::expr::typed;
use super::names::ident;
use super::*;
use crate::runtime::codecs::Item;

const LOGGER: Ty = Ty::Native("logger");
const FILE: Ty = Ty::Native("file");
/// Function values with more parameters than this have no Rust type here
const MOST_PARAMETERS: usize = 5;

/// The logging methods and the level each one logs at
fn level_of(name: &str) -> Option<i64> {
    Some(match name {
        "debug" => 10,
        "info" => 20,
        "warning" => 30,
        "error" => 40,
        "critical" | "fatal" => 50,
        _ => return None,
    })
}

/// A function `partial` binds arguments to
enum Target {
    /// Its definition is known: its number and how to reach it
    User(usize, Reach),
    Library(String),
    /// A function held as a value
    Value,
}
enum Reach {
    Top,
    Nested(String),
    Class(usize),
    Method(usize, String),
}

impl Gen {
    /// The arguments of a call in the order the function names its parameters.
    /// Only the first `positional` of them may be given without their names.
    pub(super) fn slots<'a>(&self, g: &'a Given, what: &str, names: &[&str], positional: usize) -> R<Vec<Option<&'a Arg>>> {
        let refuse = || self.no(g.offset, format!("these arguments for {what}()"));
        if g.at.len() > positional || g.at.iter().any(|a| a.star) {
            return refuse();
        }
        let mut out: Vec<Option<&Arg>> = vec![None; names.len()];
        for (i, a) in g.at.iter().enumerate() {
            out[i] = Some(a);
        }
        for a in &g.named {
            match a.name.as_deref().and_then(|n| names.iter().position(|x| *x == n)) {
                Some(i) if out[i].is_none() => out[i] = Some(a),
                _ => return refuse(),
            }
        }
        Ok(out)
    }

    pub(super) fn required<'a>(&self, a: Option<&'a Arg>, offset: u32) -> R<&'a Arg> {
        a.map_or_else(|| self.no(offset, "a call without enough arguments"), Ok)
    }

    /// A value of any type as a `py::Value`, without changing its type
    fn boxed(&mut self, a: &Arg) -> R<String> {
        let made = self.arg(a, &Ty::Unknown)?;
        let from = self.full(&made.ty);
        if !self.prints_as_python(&from) {
            return self.no(0, format!("passing a value of type {} here", self.show(&from)));
        }
        Ok(match from {
            Ty::Any => made.own(),
            // only read while it is passed, so a typed container stays as it is
            _ if super::convert::holds_mutable(&from) => self.look(made)?.code,
            _ => self.to_any(made, &from).code,
        })
    }

    pub(super) fn prints_as_python(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Iter(_) | Ty::Func(..) | Ty::Type(_) | Ty::Ext(_) => false,
            Ty::Native(n) => matches!(*n, "logger" | "namespace" | "argparser" | "commands" | "socket" | "thread" | "server" | "sqlite connection" | "sqlite cursor" | "url parts" | "web request" | "web response" | "web headers" | "web opener"),
            other => other.children().into_iter().all(|t| self.prints_as_python(t)),
        }
    }

    /// A list of values, some of which may be spread with `*`
    fn boxed_list(&mut self, args: Vec<Arg>) -> R<String> {
        let args = self.open_stars(args)?;
        let mut items = Vec::new();
        for a in &args {
            if a.star {
                let (code, ty) = self.iter_arg(a)?;
                let one = self.boxed(&Arg::done(E::place("x", ty)))?;
                items.push((true, format!("{code}.map(|x| {one})")));
            } else {
                items.push((false, self.boxed(a)?));
            }
        }
        if items.iter().all(|(star, _)| !star) {
            let all: Vec<String> = items.into_iter().map(|(_, code)| code).collect();
            return Ok(format!("vec![{}]", all.join(", ")));
        }
        let out = self.temp("values");
        let steps: String = items
            .into_iter()
            .map(|(star, code)| if star { format!("{out}.extend({code}); ") } else { format!("{out}.push({code}); ") })
            .collect();
        Ok(format!("{{ let mut {out} = Vec::<py::Value>::new(); {steps}{out} }}"))
    }

    pub(super) fn stdlib(&mut self, module: &str, name: &str, g: &Given, whole: X, want: &Ty) -> R<Option<E>> {
        match module {
            "base64" => self.base64(name, g),
            "hashlib" => self.hashlib(name, g),
            "struct" => self.structure(name, g),
            "bisect" => self.bisect(name, g),
            "textwrap" if name == "dedent" => {
                let slots = self.slots(g, name, &["text"], 1)?;
                let text = self.text_arg(self.required(slots[0], g.offset)?)?;
                Ok(Some(E::atom(format!("py::tools::dedent({text})"), Ty::Str)))
            }
            "functools" if name == "partial" => self.partial(g, whole, want).map(Some),
            "warnings" => self.warnings(name, g),
            "logging" => self.logging(name, g),
            _ => Ok(None),
        }
    }

    // --------------------------------------------------------- base64 ----

    /// What a decoder takes: bytes, or a string of ASCII
    fn encoded_arg(&mut self, a: &Arg) -> R<String> {
        let made = self.arg(a, &Ty::Bytes)?;
        let made = self.unopt(made);
        Ok(match self.full(&made.ty) {
            Ty::Str => format!("&{}", self.up(&format!("py::codecs::ascii_text({})", made.by_ref()))),
            Ty::Any => format!("&{}", self.up(&format!("py::codecs::encoded({})", made.by_ref()))),
            _ => self.held_bytes(made)?.by_ref(),
        })
    }

    fn base64(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        let (decoding, names): (bool, &[&str]) = match name {
            "b64encode" => (false, &["s", "altchars"]),
            "b64decode" => (true, &["s", "altchars", "validate"]),
            "standard_b64encode" | "urlsafe_b64encode" => (false, &["s"]),
            "standard_b64decode" | "urlsafe_b64decode" => (true, &["s"]),
            _ => return Ok(None),
        };
        let slots = self.slots(g, name, names, names.len())?;
        let data = self.required(slots[0], g.offset)?;
        let data = if decoding { self.encoded_arg(data)? } else { self.bytes_like(data)?.by_ref() };
        let altchars = match slots.get(1).copied().flatten().filter(|a| !a.written().is_some_and(is_none)) {
            _ if name.starts_with("urlsafe") => "Some(&py::b(b\"-_\"))".to_string(),
            Some(a) if decoding => format!("Some({})", self.encoded_arg(a)?),
            Some(a) => format!("Some({})", self.bytes_like(a)?.by_ref()),
            None => "None".to_string(),
        };
        let code = if decoding {
            let strict = match slots.get(2).copied().flatten() {
                Some(a) => {
                    let made = self.arg(a, &Ty::Bool)?;
                    self.truth(&made)
                }
                None => "false".to_string(),
            };
            format!("py::codecs::b64decode({data}, {altchars}, {strict})")
        } else {
            format!("py::codecs::b64encode({data}, {altchars})")
        };
        Ok(Some(E::atom(self.up(&code), Ty::Bytes)))
    }

    // -------------------------------------------------------- hashlib ----

    /// What is to be hashed. Python refuses text and the like while running
    fn hashed(&mut self, a: &Arg) -> R<String> {
        let made = self.arg(a, &Ty::Bytes)?;
        match self.full(&made.ty) {
            Ty::Bytes | Ty::Unknown | Ty::Never | Ty::Native("bytearray") => Ok(self.held_bytes(made)?.by_ref()),
            _ => {
                let value = self.coerce(made, &Ty::Any)?;
                Ok(format!("&{}", self.up(&format!("py::hashes::data({})", value.by_ref()))))
            }
        }
    }

    fn hashlib(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        if name == "file_digest" {
            return self.file_digest(g).map(Some);
        }
        let hash = |code: String| E::atom(code, Ty::Native("hash"));
        // the last is for how the hash is used, and changes nothing
        let (names, data): (&[&str], usize) = match name {
            "md5" | "sha1" | "sha224" | "sha256" | "sha384" | "sha512" => (&["string", "usedforsecurity"], 0),
            "new" => (&["name", "data", "usedforsecurity"], 1),
            _ => return Ok(None),
        };
        let slots = self.slots(g, name, names, data + 1)?;
        let which = match name {
            "new" => self.arg_as(self.required(slots[0], g.offset)?, &Ty::Str)?.by_ref(),
            _ => format!("{name:?}"),
        };
        if let Some(a) = slots[data + 1] {
            if !matches!(a.written(), Some(Expr::Constant(_))) {
                return self.no(g.offset, "a usedforsecurity= that is worked out");
            }
        }
        let data = match slots[data] {
            Some(a) => self.hashed(a)?,
            None => "&py::b(b\"\")".to_string(),
        };
        Ok(Some(hash(self.up(&format!("py::hashes::Hash::new({which}, {data})")))))
    }

    /// `hashlib.file_digest(f, "sha256")`, or with `hashlib.sha256` itself
    fn file_digest(&mut self, g: &Given) -> R<E> {
        let slots = self.slots(g, "file_digest", &["fileobj", "digest"], 2)?;
        let file = self.arg_as(self.required(slots[0], g.offset)?, &Ty::Native("binary file"))?;
        let digest = self.required(slots[1], g.offset)?;
        let named = digest.written().and_then(|e| self.path(e)).and_then(|p| p.strip_prefix("hashlib.").map(str::to_string));
        let which = match named {
            Some(name) => format!("{name:?}"),
            None => self.arg_as(digest, &Ty::Str)?.by_ref(),
        };
        Ok(E::atom(self.up(&format!("py::hashes::Hash::of_file({}, {which})", file.by_ref())), Ty::Native("hash")))
    }

    pub(super) fn hash_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let me = obj.head();
        Ok(Some(match name {
            "update" => {
                let data = self.hashed(g.need(0)?)?;
                E::atom(format!("{me}.update({data})"), Ty::None)
            }
            "digest" => E::atom(format!("{me}.digest()"), Ty::Bytes),
            "hexdigest" => E::atom(format!("{me}.hexdigest()"), Ty::Str),
            "copy" => E::atom(format!("{me}.copy()"), Ty::Native("hash")),
            _ => return Ok(None),
        }))
    }

    // --------------------------------------------------------- struct ----

    /// The format of a `struct` call, which has to be written out so that the
    /// types of the values are known
    fn format_of(&self, a: &Arg, offset: u32) -> R<(String, Vec<Item>)> {
        let Some(format) = a.written().and_then(text) else {
            return self.no(offset, "a struct format that is not written out");
        };
        match crate::runtime::codecs::items(format) {
            Ok(items) => Ok((format!("{format:?}"), items)),
            Err(_) => self.no(offset, format!("the struct format {format:?}")),
        }
    }

    /// The format of a call whose result has the same type whatever it says
    fn any_format(&mut self, a: &Arg, offset: u32) -> R<String> {
        if a.written().and_then(text).is_some() {
            return Ok(self.format_of(a, offset)?.0);
        }
        Ok(self.arg_as(a, &Ty::Str)?.by_ref())
    }

    fn structure(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        let offset = g.offset;
        match name {
            "pack" => {
                if !g.named.is_empty() || g.at.first().is_some_and(|a| a.star) {
                    return self.no(offset, "these arguments for pack()");
                }
                let format = self.any_format(g.need(0)?, offset)?;
                let mut values = Vec::new();
                for a in &g.at[1..] {
                    let made = if a.star { None } else { Some(self.arg(a, &Ty::Unknown)?) };
                    values.push(match made {
                        Some(made) if self.full(&made.ty) == Ty::Native("bytearray") => Arg::done(self.held_bytes(made)?),
                        _ => a.clone(),
                    });
                }
                let values = self.boxed_list(values)?;
                Ok(Some(E::atom(self.up(&format!("py::codecs::pack({format}, {values})")), Ty::Bytes)))
            }
            "calcsize" => {
                let slots = self.slots(g, name, &["format"], 1)?;
                let format = self.any_format(self.required(slots[0], offset)?, offset)?;
                Ok(Some(E::atom(self.up(&format!("py::codecs::calcsize({format})")), Ty::Int)))
            }
            "unpack" | "unpack_from" | "iter_unpack" => {
                let names: &[&str] = if name == "unpack_from" { &["format", "buffer", "offset"] } else { &["format", "buffer"] };
                let slots = self.slots(g, name, names, names.len())?;
                let layout = self.fields_of(self.required(slots[0], offset)?, offset)?;
                let format = &layout.format;
                let data = self.bytes_like(self.required(slots[1], offset)?)?.by_ref();
                let call = match name {
                    "unpack" => format!("py::codecs::unpack({format}, {data})"),
                    "iter_unpack" => format!("py::codecs::iter_unpack({format}, {data})"),
                    _ => {
                        let from = self.int_or(slots[2], "0")?;
                        format!("py::codecs::unpack_from({format}, {data}, {from})")
                    }
                };
                let values = self.temp("values");
                let (row, ty) = self.row_of(&values, &layout, offset)?;
                let call = self.up(&call);
                if name != "iter_unpack" {
                    return Ok(Some(E::atom(format!("{{ let {values} = {call}; {row} }}"), ty)));
                }
                let (rows, one) = (self.temp("rows"), self.temp("values"));
                let (row, _) = self.row_of(&one, &layout, offset)?;
                let kept = self.rust(&ty);
                let code = format!(
                    "{{ let mut {rows} = Vec::<{kept}>::new(); for {one} in {call} {{ {rows}.push({row}); }} let mut {rows} = {rows}.into_iter(); py::Iter::from_fn(move || Ok({rows}.next())) }}"
                );
                Ok(Some(E::atom(code, Ty::Iter(Box::new(ty)))))
            }
            _ => Ok(None),
        }
    }

    /// What a format says the values are: written out, or worked out with
    /// `%d` in it and every field of one kind. Of any other format the values
    /// are only known while running
    fn fields_of(&mut self, a: &Arg, offset: u32) -> R<Fields> {
        if let Some(Expr::BinOp(b)) = a.written().filter(|_| a.written().and_then(text).is_none()) {
            if let Some(item) = (b.op == rustpython_parser::ast::Operator::Mod).then(|| text(&b.left).and_then(one_kind)).flatten() {
                let format = self.arg_as(a, &Ty::Str)?.by_ref();
                return Ok(Fields { format, items: vec![item], many: true });
            }
        }
        if a.written().and_then(text).is_none() {
            let format = self.arg_as(a, &Ty::Str)?.by_ref();
            return Ok(Fields { format, items: Vec::new(), many: true });
        }
        let (format, items) = self.format_of(a, offset)?;
        Ok(Fields { format, items, many: false })
    }

    /// The tuple made of the values named `v`, with the type of every item
    fn row_of(&mut self, v: &str, layout: &Fields, offset: u32) -> R<(String, Ty)> {
        if layout.many && layout.items.is_empty() {
            return Ok((format!("py::Tup::new({v})"), Ty::VTuple(Box::new(Ty::Any))));
        }
        let types: Vec<Ty> = layout
            .items
            .iter()
            .map(|i| match i {
                Item::Int => Ty::Int,
                Item::Bool => Ty::Bool,
                Item::Float => Ty::Float,
                Item::Bytes => Ty::Bytes,
            })
            .collect();
        let alike = types.windows(2).all(|w| w[0] == w[1]);
        if types.is_empty() || (types.len() > 8 && !alike) {
            return self.no(offset, "an unpack that gives no values, or more than 8 of different types");
        }
        if layout.many || types.len() > 8 {
            let item = self.rust(&types[0]);
            let all = self.up(&format!("{v}.iter().map(py::cast::<{item}>).collect::<py::Res<Vec<_>>>()"));
            return Ok((format!("py::Tup::new({all})"), Ty::VTuple(Box::new(types[0].clone()))));
        }
        let mut parts = Vec::new();
        for (i, ty) in types.iter().enumerate() {
            let ty = self.rust(ty);
            parts.push(self.up(&format!("py::cast::<{ty}>(&{v}[{i}])")));
        }
        let comma = if parts.len() == 1 { "," } else { "" };
        Ok((format!("({}{comma})", parts.join(", ")), Ty::Tuple(types)))
    }

    // --------------------------------------------------------- bisect ----

    fn bisect(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        let (insert, right) = match name {
            "bisect_left" => (false, false),
            "bisect" | "bisect_right" => (false, true),
            "insort_left" => (true, false),
            "insort" | "insort_right" => (true, true),
            _ => return Ok(None),
        };
        let offset = g.offset;
        let slots = self.slots(g, name, &["a", "x", "lo", "hi", "key"], 4)?;
        let seq = self.arg(self.required(slots[0], offset)?, &Ty::Unknown)?;
        let seq = self.unopt(seq);
        let (seq, item) = match self.t.see(&seq.ty) {
            Ty::List(item) => (seq, *item),
            Ty::VTuple(item) if !insert => (seq, *item),
            Ty::Tuple(items) if !insert => {
                let one = items.iter().fold(Ty::Unknown, |t, x| self.t.join(&t, x));
                (self.coerce(seq, &Ty::VTuple(Box::new(one.clone())))?, one)
            }
            Ty::Any => (self.coerce(seq, &list(Ty::Any))?, Ty::Any),
            Ty::Unknown => return Ok(Some(E::unknown())),
            other => return self.no(offset, format!("{name} on {}", self.show(&other))),
        };
        let item_type = self.rust(&item);
        let (mut key, wanted) = match slots[4].filter(|k| !k.written().is_some_and(is_none)) {
            Some(k) => self.inline(k, std::slice::from_ref(&item), &Ty::Unknown)?,
            None => (format!("|v: {item_type}| -> py::Res<{item_type}> {{ Ok(v) }}"), item.clone()),
        };
        let x = self.required(slots[1], offset)?;
        let x = if insert {
            self.item(x, &item)?
        } else {
            let hint = self.t.see(&wanted);
            let made = self.arg(x, &hint)?;
            if self.full(&made.ty) == Ty::Float && self.full(&wanted) == Ty::Int {
                // whole numbers are compared with a float as floats
                let inner = self.temp("key");
                key = format!("{{ let mut {inner} = {key}; move |v: {item_type}| -> py::Res<f64> {{ Ok({inner}(v)? as f64) }} }}");
                made
            } else {
                self.put_made(made, &wanted)?
            }
        };
        let (low, high) = (self.int_or(slots[2], "0")?, self.maybe_int(slots[3])?);
        let (s, v) = (self.temp("seq"), self.temp("x"));
        let (call, ty) = if insert {
            (format!("py::tools::insort(&{s}, {v}, {low}, {high}, {key}, {right})"), Ty::None)
        } else {
            let at = format!("{s}.length(), |i| {s}.at(i)");
            (format!("py::tools::bisect({at}, &{v}, {low}, {high}, {key}, {right})"), Ty::Int)
        };
        let call = self.up(&call);
        Ok(Some(E::atom(format!("{{ let {s} = {}; let {v} = {}; {call} }}", seq.own(), typed(&x)), ty)))
    }

    // ------------------------------------------------------- warnings ----

    /// A warning class: the built-in one, or the number of the program's own
    fn warning_class(&mut self, a: &Arg, offset: u32) -> R<(String, Option<usize>)> {
        let written = a.written().and_then(dotted).unwrap_or_default();
        if let Some(id) = self.m.class_ids.get(&written).copied() {
            let base = self.class(id).exc_base.clone().unwrap_or_default();
            if crate::runtime::exception_is(&base, "Warning") {
                return Ok((self.class(id).name.clone(), Some(id)));
            }
        }
        if crate::runtime::is_exception(&written) && crate::runtime::exception_is(&written, "Warning") {
            return Ok((written, None));
        }
        self.no(offset, format!("this warning category {written}"))
    }

    fn warnings(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        let offset = g.offset;
        let code = match name {
            "warn" => self.warn(g)?,
            "filterwarnings" | "simplefilter" => {
                let names: &[&str] = if name == "simplefilter" {
                    &["action", "category", "lineno", "append"]
                } else {
                    &["action", "message", "category", "module", "lineno", "append"]
                };
                let slots = self.slots(g, name, names, names.len())?;
                let slot = |wanted: &str| names.iter().position(|n| *n == wanted).and_then(|i| slots[i]);
                for unsupported in ["message", "module", "lineno"] {
                    let plain = slot(unsupported).and_then(Arg::written).is_none_or(|e| {
                        text(e) == Some("") || matches!(e, Expr::Constant(c) if c.value == rustpython_parser::ast::Constant::Int(0.into()))
                    });
                    if !plain {
                        return self.no(offset, format!("the {unsupported} of a warnings filter"));
                    }
                }
                let action = self.text_arg(self.required(slots[0], offset)?)?;
                let category = match slot("category") {
                    Some(a) => self.warning_class(a, offset)?.0,
                    None => "Warning".to_string(),
                };
                let append = match slot("append") {
                    Some(a) => {
                        let made = self.arg(a, &Ty::Bool)?;
                        self.truth(&made)
                    }
                    None => "false".to_string(),
                };
                self.up(&format!("py::logging::filter_warnings({action}, {category:?}, {append})"))
            }
            "resetwarnings" => {
                self.slots(g, name, &[], 0)?;
                "py::logging::reset_warnings()".to_string()
            }
            _ => return Ok(None),
        };
        Ok(Some(E::atom(code, Ty::None)))
    }

    fn warn(&mut self, g: &Given) -> R<String> {
        let offset = g.offset;
        let slots = self.slots(g, "warn", &["message", "category", "stacklevel"], 3)?;
        let message = self.arg(self.required(slots[0], offset)?, &Ty::Str)?;
        let (category, own) = match slots[1].filter(|a| !a.written().is_some_and(is_none)) {
            Some(a) => self.warning_class(a, offset)?,
            None => ("UserWarning".to_string(), None),
        };
        // only says which line Python names, which is not printed here
        let mut first = String::new();
        if let Some(level) = slots[2] {
            first = format!("let _ = {}; ", typed(&self.arg_as(level, &Ty::Int)?));
        }
        let kind = self.full(&message.ty);
        let is_exception = match kind {
            Ty::Exc => true,
            Ty::Class(c) => self.class(c).exc_base.is_some(),
            Ty::Any => return self.no(offset, "warnings.warn of a value of unknown type"),
            _ => false,
        };
        let warning = match own {
            _ if kind == Ty::Unknown => "py::Exc::new(\"UserWarning\", \"\")".to_string(),
            Some(_) if is_exception => return self.no(offset, "a warning object together with a category of the program's own"),
            _ if is_exception => self.coerce(message, &Ty::Exc)?.own(),
            Some(id) => {
                let made = self.construct(id, vec![Arg::done(message)], offset)?;
                self.coerce(made, &Ty::Exc)?.own()
            }
            None => {
                let value = self.boxed(&Arg::done(message))?;
                format!("py::Exc::with_args({category:?}, vec![{value}])")
            }
        };
        let builtin = if own.is_some() { "UserWarning".to_string() } else { category };
        let w = self.temp("warning");
        let call = self.up(&format!("py::logging::warn({w}, {builtin:?}, {offset})"));
        Ok(format!("{{ let {w} = {warning}; {first}{call} }}"))
    }

    // -------------------------------------------------------- logging ----

    fn logging(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        match name {
            "basicConfig" => self.basic_config(g).map(Some),
            "getLogger" => {
                let slots = self.slots(g, name, &["name"], 1)?;
                let which = match slots[0].filter(|a| !a.written().is_some_and(is_none)) {
                    Some(a) => {
                        let made = self.arg(a, &Ty::Str)?;
                        match self.full(&made.ty) {
                            Ty::Opt(_) => format!("({}).as_ref()", made.own()),
                            _ => format!("Some({})", self.coerce(made, &Ty::Str)?.by_ref()),
                        }
                    }
                    None => "None".to_string(),
                };
                Ok(Some(E::atom(format!("py::logging::get_logger({which})"), LOGGER)))
            }
            _ if name == "log" || level_of(name).is_some() => {
                let (level, message, args) = self.record(name, g)?;
                let code = self.up(&format!("py::logging::root_log({level}, {message}, {args})"));
                Ok(Some(E::atom(code, Ty::None)))
            }
            _ => Ok(None),
        }
    }

    /// The level, message and arguments of a logging call
    fn record(&mut self, name: &str, g: &Given) -> R<(String, String, String)> {
        if !g.named.is_empty() {
            return self.no(g.offset, format!("keyword arguments for the logging call {name}()"));
        }
        let first = usize::from(name == "log");
        if g.at.len() <= first || g.at[..=first].iter().any(|a| a.star) {
            return self.no(g.offset, "a logging call without its message");
        }
        let level = match level_of(name) {
            Some(level) => level.to_string(),
            None => typed(&self.arg_as(&g.at[0], &Ty::Int)?),
        };
        let message = self.boxed(&g.at[first])?;
        let args = self.boxed_list(g.at[first + 1..].to_vec())?;
        Ok((level, message, args))
    }

    fn basic_config(&mut self, g: &Given) -> R<E> {
        let offset = g.offset;
        for a in &g.named {
            let option = a.name.as_deref().unwrap_or("**");
            if !["stream", "format", "level", "force"].contains(&option) {
                return self.no(offset, format!("the logging option {option}"));
            }
        }
        if !g.at.is_empty() {
            return self.no(offset, "basicConfig with positional arguments");
        }
        let given = |name: &str| g.named(name).filter(|a| !a.written().is_some_and(is_none));
        let stream = match given("stream") {
            Some(a) => format!("Some({})", self.arg_as(a, &FILE)?.own()),
            None => "None".to_string(),
        };
        let format = match given("format") {
            Some(a) => {
                let Some(format) = a.written().and_then(text) else {
                    return self.no(offset, "a logging format that is not written out");
                };
                if let Err(what) = crate::runtime::logging::check_format(format) {
                    return self.no(offset, format!("the logging format {format:?}: {what}"));
                }
                format!("Some(&py::s({format:?}))")
            }
            None => "None".to_string(),
        };
        let level = match g.named("level") {
            Some(a) => self.boxed(a)?,
            None => "py::Value::None".to_string(),
        };
        let force = match g.named("force") {
            Some(a) => {
                let made = self.arg(a, &Ty::Bool)?;
                self.truth(&made)
            }
            None => "false".to_string(),
        };
        let code = self.up(&format!("py::logging::basic_config({stream}, {format}, &{level}, {force})"));
        Ok(E::atom(code, Ty::None))
    }

    pub(super) fn logger_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let log = obj.head();
        Ok(Some(match name {
            "setLevel" => {
                let slots = self.slots(g, name, &["level"], 1)?;
                let level = self.boxed(self.required(slots[0], g.offset)?)?;
                E::atom(self.up(&format!("{log}.set_level(&{level})")), Ty::None)
            }
            "isEnabledFor" => {
                let slots = self.slots(g, name, &["level"], 1)?;
                let level = typed(&self.arg_as(self.required(slots[0], g.offset)?, &Ty::Int)?);
                E::atom(format!("{log}.enabled({level})"), Ty::Bool)
            }
            "getEffectiveLevel" => {
                self.slots(g, name, &[], 0)?;
                E::atom(format!("{log}.effective_level()"), Ty::Int)
            }
            _ if name == "log" || level_of(name).is_some() => {
                let (level, message, args) = self.record(name, g)?;
                E::atom(self.up(&format!("{log}.log({level}, {message}, {args})")), Ty::None)
            }
            _ => return Ok(None),
        }))
    }

    // ------------------------------------------------------- partial ----

    fn target(&mut self, func: X) -> R<(Target, Option<E>)> {
        if let Expr::Name(n) = func {
            let name = n.id.as_str();
            if self.is_variable(name) {
                return Ok(match self.owner(name).and_then(|f| self.m.funcs[f].nested.get(name).copied()) {
                    Some(id) => (Target::User(id, Reach::Nested(name.to_string())), None),
                    None => (Target::Value, None),
                });
            }
            if let Some(id) = self.m.top_funcs.get(name).copied() {
                return Ok((Target::User(id, Reach::Top), None));
            }
            if let Some(class) = self.m.class_ids.get(name).copied() {
                let Some(id) = self.method(class, "__init__") else {
                    return self.no(at(func), format!("partial of the class {name}, which has no __init__"));
                };
                return Ok((Target::User(id, Reach::Class(class)), None));
            }
        }
        if let Some(path) = self.path(func) {
            return Ok((Target::Library(path), None));
        }
        if let Expr::Attribute(a) = func {
            let obj = self.value(&a.value)?;
            if let Ty::Class(c) = self.t.see(&obj.ty) {
                let name = a.attr.as_str();
                if let Some(id) = self.method(c, name).filter(|i| self.m.funcs[*i].kind == FnKind::Method) {
                    return Ok((Target::User(id, Reach::Method(c, name.to_string())), Some(obj)));
                }
            }
        }
        Ok((Target::Value, None))
    }

    /// Work out a bound argument now and keep it in a variable
    fn hold_bound(&mut self, a: &Arg, key: Option<Key>, lets: &mut String) -> R<Arg> {
        let v = self.temp("bound");
        let (code, ty) = match key {
            Some(key) => {
                let code = self.give(a, &key)?;
                (code, self.fact(&key))
            }
            None => {
                let made = self.arg(a, &Ty::Unknown)?;
                (typed(&made), made.ty)
            }
        };
        lets.push_str(&format!("let {v} = {code}; "));
        Ok(Arg { name: a.name.clone(), ..Arg::done(E::place(v, ty)) })
    }

    /// `functools.partial(f, ...)`: a function of the parameters left over.
    /// The bound values are worked out here, once, as Python does.
    fn partial(&mut self, g: &Given, whole: X, want: &Ty) -> R<E> {
        let offset = g.offset;
        if g.at.iter().any(|a| a.star) || g.named.iter().any(|a| a.spread) {
            return self.no(offset, "partial with * or **");
        }
        let Some((first, bound)) = g.at.split_first() else { return self.no(offset, "partial without a function") };
        let Some(func) = first.written() else { return self.no(offset, "partial of this function") };
        let wanted = match self.t.see(want) {
            Ty::Opt(inner) => self.t.see(&inner),
            other => other,
        };
        let wanted = if let Ty::Func(p, _) = wanted { Some(p.len()) } else { None };
        let (target, object) = self.target(func)?;
        let mut lets = String::new();
        let mut args = Vec::new();
        let params;
        let mut held = None;
        match &target {
            Target::User(id, _) => {
                if let Some(object) = object {
                    let v = self.temp("object");
                    lets.push_str(&format!("let {v} = {}; ", object.own()));
                    held = Some(E::place(v, object.ty));
                }
                params = self.open_parameters(*id, g, bound, wanted, whole, &mut lets, &mut args)?;
            }
            Target::Library(path) => {
                if path.starts_with("functools.") || path == "super" {
                    return self.no(offset, format!("partial of {path}"));
                }
                for a in bound.iter().chain(&g.named) {
                    args.push(self.hold_bound(a, None, &mut lets)?);
                }
                // the number of parameters is not known, so one unless told
                params = (0..wanted.unwrap_or(1)).map(|i| self.t.site(whole as *const Expr as usize, i)).collect();
            }
            Target::Value => {
                let f = self.value(func)?;
                let (takes, result) = match self.t.see(&f.ty) {
                    Ty::Func(p, r) => (p, *r),
                    Ty::Unknown => return Ok(E::unknown()),
                    other => return self.no(offset, format!("partial of a value of type {}", self.show(&other))),
                };
                if !g.named.is_empty() || bound.len() > takes.len() {
                    return self.no(offset, "partial of a function value with these arguments");
                }
                let v = self.temp("function");
                lets.push_str(&format!("let {v} = {}; ", f.own()));
                held = Some(E::place(v, Ty::Func(takes.clone(), Box::new(result))));
                for (a, p) in bound.iter().zip(&takes) {
                    let hint = self.t.see(p);
                    let made = self.arg(a, &hint)?;
                    let made = self.put_made(made, p)?;
                    args.push(self.hold_bound(&Arg::done(made), None, &mut lets)?);
                }
                params = takes[bound.len()..].to_vec();
            }
        }
        if params.len() > MOST_PARAMETERS {
            return self.no(offset, "partial that leaves more than 5 parameters open");
        }
        let names: Vec<String> = params.iter().map(|_| self.temp("p")).collect();
        let head: Vec<String> = names.iter().zip(&params).map(|(n, t)| format!("{n}: {}", self.rust(t))).collect();
        // the keywords go after the values the caller fills in
        let named: Vec<Arg> = args.iter().filter(|a| a.name.is_some()).cloned().collect();
        args.retain(|a| a.name.is_none());
        args.extend(names.iter().zip(&params).map(|(n, t)| Arg::done(E::place(n.clone(), self.t.see(t)))));
        args.extend(named);
        let used = match &target {
            Target::User(_, Reach::Nested(name)) => vec![name.clone()],
            _ => Vec::new(),
        };
        let (body, clones) = self.capture(&used, |gen| {
            gen.in_closure(|gen| match target {
                Target::User(id, Reach::Top) => {
                    let name = ident(&gen.m.funcs[id].name);
                    gen.call_user(id, &name, args, offset)
                }
                Target::User(id, Reach::Nested(name)) => {
                    let f = gen.read(&name, offset)?;
                    gen.call_user(id, &f.head(), args, offset)
                }
                Target::User(_, Reach::Class(class)) => gen.construct(class, args, offset),
                Target::User(id, Reach::Method(class, name)) => match held {
                    Some(object) => gen.call_method(object, class, &name, id, args, offset),
                    None => gen.no(offset, "partial of this method"),
                },
                Target::Library(_) => gen.call_with(func, whole, args, &Ty::Unknown),
                Target::Value => match held {
                    Some(f) => gen.call_value(f, args, offset),
                    None => gen.no(offset, "partial of this value"),
                },
            })
        })?;
        let ty = Ty::Func(params, Box::new(body.ty.clone()));
        let shape = self.rust(&ty);
        let head = head.join(", ");
        let result = self.rust(&body.ty);
        let code = format!("{{ {lets}{clones}std::rc::Rc::new(move |{head}| -> py::Res<{result}> {{ Ok({}) }}) as {shape} }}", typed(&body));
        Ok(E::atom(code, ty))
    }

    /// Bind the arguments to a function whose definition is known, and give the
    /// types of the parameters its caller still has to fill
    #[allow(clippy::too_many_arguments)]
    fn open_parameters(
        &mut self,
        id: usize,
        g: &Given,
        bound: &[Arg],
        wanted: Option<usize>,
        whole: X,
        lets: &mut String,
        args: &mut Vec<Arg>,
    ) -> R<Vec<Ty>> {
        let offset = g.offset;
        let id = self.canon(id);
        let all = self.m.funcs[id].params.clone();
        let normal: Vec<&Param> = all.iter().filter(|p| p.kind == ParamKind::Normal).collect();
        let takes_rest = all.iter().any(|p| p.kind == ParamKind::Rest);
        if bound.len() > normal.len() && !takes_rest {
            return self.no(offset, "partial with more arguments than the function takes");
        }
        for (i, a) in bound.iter().enumerate() {
            let key = normal.get(i).map(|p| local(id, &p.name));
            args.push(self.hold_bound(a, key, lets)?);
        }
        let takes_keywords = all.iter().any(|p| p.kind == ParamKind::Keywords);
        for a in &g.named {
            let name = a.name.clone().unwrap_or_default();
            let hit = all.iter().find(|p| p.name == name && matches!(p.kind, ParamKind::Normal | ParamKind::KeywordOnly));
            if hit.is_none() && !takes_keywords || normal.iter().take(bound.len()).any(|p| p.name == name) {
                return self.no(offset, format!("partial with the keyword argument {name}"));
            }
            let key = hit.map(|p| local(id, &p.name));
            args.push(self.hold_bound(a, key, lets)?);
        }
        let given = |name: &str| g.named.iter().any(|a| a.name.as_deref() == Some(name));
        let open: Vec<&&Param> = normal.iter().skip(bound.len()).take_while(|p| !given(&p.name)).collect();
        let needed = open.iter().rposition(|p| p.default.is_none()).map_or(0, |i| i + 1);
        let lost = all.iter().filter(|p| matches!(p.kind, ParamKind::Normal | ParamKind::KeywordOnly) && p.default.is_none()).find(|p| {
            let filled = given(&p.name) || normal.iter().take(bound.len() + open.len()).any(|n| n.name == p.name);
            !filled
        });
        if let Some(p) = lost {
            return self.no(offset, format!("partial that leaves no way to give {}", p.name));
        }
        let count = wanted.filter(|n| (needed..=open.len()).contains(n)).unwrap_or(needed);
        let site = whole as *const Expr as usize;
        // only an annotation says what may be passed; otherwise the values the
        // caller passes later widen the parameter, as direct calls do
        let types = open[..count].iter().enumerate().map(|(i, p)| {
            let key = local(id, &p.name);
            match self.facts.get(&key) {
                Some(ty) if self.fixed.contains(&key) => ty.clone(),
                _ => self.t.site(site, i),
            }
        });
        Ok(types.collect())
    }
}


/// The format of a `struct` call, as code, and what it holds
struct Fields {
    format: String,
    items: Vec<Item>,
    /// Any number of the one item there is, or of anything when there is none
    many: bool,
}

/// The kind of every field of a format with numbers left to fill in
fn one_kind(pattern: &str) -> Option<Item> {
    let rest = pattern.replace("%d", "");
    if rest.contains('%') {
        return None;
    }
    let mut codes = rest.chars().filter(|c| !"<>=!@ ".contains(*c) && !c.is_ascii_digit()).peekable();
    codes.peek()?;
    let codes: Vec<char> = codes.collect();
    if codes.iter().all(|c| "bBhHiIlLqQnN".contains(*c)) {
        return Some(Item::Int);
    }
    codes.iter().all(|c| "efd".contains(*c)).then_some(Item::Float)
}
