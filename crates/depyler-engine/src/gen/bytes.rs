//! Python's `bytes`: how it is made, its methods, and patterns made of bytes
use super::builtins::Given;
use super::call::Arg;
use super::*;

const PATTERN: Ty = Ty::Native("bytes regex");

/// The encodings and error handlers the support code knows
const ENCODINGS: &[&str] = &[
    "utf_8", "utf8", "u8", "utf", "cp65001", "ascii", "us_ascii", "646", "latin_1", "latin1", "latin", "l1", "iso_8859_1",
    "iso8859_1", "iso8859", "8859", "cp819",
];
const HANDLERS: &[&str] = &["strict", "replace", "ignore"];

/// The most arguments a method takes, and the names they may be given by
fn parameters(method: &str) -> Option<(usize, &'static [&'static str])> {
    Some(match method {
        "decode" | "encode" => (2, &["encoding", "errors"]),
        "split" | "rsplit" => (2, &["sep", "maxsplit"]),
        "splitlines" => (1, &["keepends"]),
        "expandtabs" => (1, &["tabsize"]),
        "hex" => (1, &["sep"]),
        "lower" | "upper" | "swapcase" | "capitalize" | "title" => (0, &[]),
        "isdigit" | "isalpha" | "isalnum" | "isspace" | "isascii" | "isupper" | "islower" | "istitle" => (0, &[]),
        "strip" | "lstrip" | "rstrip" | "removeprefix" | "removesuffix" | "partition" | "rpartition" => (1, &[]),
        "join" | "zfill" => (1, &[]),
        "ljust" | "rjust" | "center" => (2, &[]),
        "replace" | "startswith" | "endswith" | "find" | "rfind" | "index" | "rindex" | "count" => (3, &[]),
        _ => return None,
    })
}

impl Gen {
    pub(super) fn check_call(&self, g: &Given, what: &str, most: usize, names: &[&str]) -> R<()> {
        let named = g.named.iter().all(|a| a.name.as_deref().is_some_and(|n| names.contains(&n)));
        if g.at.len() + g.named.len() <= most && named && !g.at.iter().any(|a| a.star) {
            return Ok(());
        }
        self.no(g.offset, format!("these arguments for {what}()"))
    }

    fn bytes_arg(&mut self, a: &Arg) -> R<String> {
        Ok(self.bytes_like(a)?.by_ref())
    }

    /// An argument that may be bytes or a bytearray, as the bytes it holds now
    pub(super) fn bytes_like(&mut self, a: &Arg) -> R<E> {
        let made = self.arg(a, &Ty::Bytes)?;
        self.held_bytes(made)
    }
    pub(super) fn held_bytes(&mut self, made: E) -> R<E> {
        let made = if self.full(&made.ty) == opt(Ty::Native("bytearray")) { self.unopt(made) } else { made };
        if self.full(&made.ty) == Ty::Native("bytearray") {
            return Ok(E::atom(format!("{}.bytes()", made.head()), Ty::Bytes));
        }
        self.coerce(made, &Ty::Bytes)
    }

    /// Pieces of data to loop over, some of which may be bytearrays
    pub(super) fn iter_bytes(&mut self, a: &Arg) -> R<String> {
        if a.written().is_some_and(|e| matches!(e, Expr::List(_) | Expr::ListComp(_))) {
            return self.iter_arg_as(a, &Ty::Bytes);
        }
        let (code, ty) = self.iter_arg(a)?;
        if self.full(&ty) == Ty::Native("bytearray") {
            return Ok(format!("{code}.map(|x| x.bytes())"));
        }
        self.convert_items(code, &ty, &Ty::Bytes)
    }

    /// What `find` and `in` look for: bytes, or a number standing for one byte
    pub fn needle(&mut self, e: E) -> R<String> {
        let e = self.unopt(e);
        Ok(match self.full(&e.ty) {
            Ty::Int | Ty::Bool => {
                let number = self.coerce(e, &Ty::Int)?;
                format!("&{}", self.up(&format!("py::byte_needle({})", number.code)))
            }
            Ty::Any => format!("&{}", self.up(&format!("py::needle({})", e.by_ref()))),
            _ => self.held_bytes(e)?.by_ref(),
        })
    }

    /// The `encoding` and `errors` of a call. Ones written out are checked here
    fn codec_args(&mut self, encoding: Option<&Arg>, errors: Option<&Arg>) -> R<(String, String)> {
        let mut one = |a: Option<&Arg>, default: &str, known: &[&str], what: &str| -> R<String> {
            let Some(a) = a else { return Ok(format!("{default:?}")) };
            if let Some(name) = a.written().and_then(text) {
                let plain = name.to_ascii_lowercase().replace(['-', ' '], "_");
                if !known.contains(&plain.as_str()) {
                    return self.no(0, format!("the {what} {name:?}"));
                }
                return Ok(format!("{name:?}"));
            }
            self.text_arg(a)
        };
        Ok((one(encoding, "utf-8", ENCODINGS, "encoding")?, one(errors, "strict", HANDLERS, "error handler")?))
    }

    /// `text.encode(...)`
    pub fn str_encoding(&mut self, text: &str, g: &Given) -> R<E> {
        self.check_call(g, "encode", 2, &["encoding", "errors"])?;
        let (encoding, errors) = self.codec_args(g.get(0, "encoding"), g.get(1, "errors"))?;
        Ok(E::atom(self.up(&format!("{text}.encode({encoding}, {errors})")), Ty::Bytes))
    }

    /// `str(data, encoding, errors)`
    pub fn str_decoding(&mut self, g: &Given) -> R<E> {
        self.check_call(g, "str", 3, &["encoding", "errors"])?;
        let data = self.arg(g.need(0)?, &Ty::Unknown)?;
        let data = self.unopt(data);
        let (encoding, errors) = self.codec_args(g.get(1, "encoding"), g.get(2, "errors"))?;
        let code = match self.full(&data.ty) {
            Ty::Unknown => return Ok(E::unknown()),
            Ty::Bytes => format!("{}.decode({encoding}, {errors})", data.head()),
            Ty::Native("bytearray") => format!("{}.bytes().decode({encoding}, {errors})", data.head()),
            Ty::Any => format!("py::decode_value({}, {encoding}, {errors})", data.by_ref()),
            other => return self.no(g.offset, format!("str() with an encoding of {}", self.show(&other))),
        };
        Ok(E::atom(self.up(&code), Ty::Str))
    }

    /// `bytes(...)`
    pub fn bytes_new(&mut self, g: &Given) -> R<E> {
        self.check_call(g, "bytes", 3, &["encoding", "errors"])?;
        let Some(source) = g.at.first() else {
            if !g.named.is_empty() {
                return self.no(g.offset, "bytes() without a value to encode");
            }
            return Ok(E::atom("py::b(b\"\")", Ty::Bytes));
        };
        let (encoding, errors) = (g.get(1, "encoding"), g.get(2, "errors"));
        if encoding.is_some() {
            let text = self.arg_as(source, &Ty::Str)?.head();
            let (encoding, errors) = self.codec_args(encoding, errors)?;
            return Ok(E::atom(self.up(&format!("{text}.encode({encoding}, {errors})")), Ty::Bytes));
        }
        if errors.is_some() {
            return self.no(g.offset, "bytes() with errors and no encoding");
        }
        if source.written().is_some_and(|e| matches!(e, Expr::List(_) | Expr::ListComp(_) | Expr::GeneratorExp(_))) {
            return self.bytes_of_numbers(source);
        }
        let made = self.arg(source, &Ty::Unknown)?;
        let made = self.unopt(made);
        Ok(match self.full(&made.ty) {
            Ty::Unknown => E::unknown(),
            Ty::Bytes => made,
            Ty::Native("bytearray") => E::atom(format!("{}.bytes()", made.head()), Ty::Bytes),
            Ty::Int | Ty::Bool => {
                let count = self.coerce(made, &Ty::Int)?;
                E::atom(self.up(&format!("py::zero_bytes({})", count.code)), Ty::Bytes)
            }
            Ty::Any => {
                if self.m.classes.iter().any(|c| c.methods.iter().any(|(n, _)| n == "__bytes__")) {
                    return self.no(g.offset, "bytes() of a value of unknown type in a program with __bytes__");
                }
                E::atom(self.up(&format!("py::bytes_of({})", made.by_ref())), Ty::Bytes)
            }
            Ty::List(_) | Ty::Set(_) | Ty::VTuple(_) | Ty::Tuple(_) | Ty::Deque(_) | Ty::Iter(_) | Ty::Dict(..) => {
                self.bytes_of_numbers(&Arg::done(made))?
            }
            other => return self.no(g.offset, format!("bytes() of {}", self.show(&other))),
        })
    }

    fn bytes_of_numbers(&mut self, source: &Arg) -> R<E> {
        let items = self.iter_arg_as(source, &Ty::Int)?;
        Ok(E::atom(self.up(&format!("py::bytes_from_ints({items})")), Ty::Bytes))
    }

    /// `bytes.fromhex(text)`, and the other methods called on the class
    pub fn bytes_class_call(&mut self, name: &str, mut args: Vec<Arg>, whole: X, want: &Ty) -> R<E> {
        let offset = at(whole);
        if args.is_empty() || args.iter().any(|a| a.star || a.spread || a.name.is_some()) {
            return self.no(offset, format!("these arguments for bytes.{name}()"));
        }
        let first = args.remove(0);
        if name == "fromhex" {
            if !args.is_empty() {
                return self.no(offset, "these arguments for bytes.fromhex()");
            }
            let text = self.text_arg(&first)?;
            return Ok(E::atom(self.up(&format!("py::fromhex({text})")), Ty::Bytes));
        }
        let me = self.arg_as(&first, &Ty::Bytes)?;
        self.library_method(me, Ty::Bytes, name, args, whole, want)
    }

    /// The prefixes given to `startswith` or `endswith`, as a Rust slice
    fn affix_list(&mut self, a: &Arg, name: &str, offset: u32) -> R<String> {
        if let Some(Expr::Tuple(t)) = a.written() {
            let mut parts = Vec::new();
            for e in &t.elts {
                parts.push(self.as_type(e, &Ty::Bytes)?.own());
            }
            return Ok(format!("&[{}]", parts.join(", ")));
        }
        let made = self.arg(a, &Ty::Bytes)?;
        let made = self.unopt(made);
        Ok(match self.full(&made.ty) {
            Ty::Bytes | Ty::Unknown => format!("std::slice::from_ref({})", made.by_ref()),
            Ty::Native("bytearray") => format!("&[{}.bytes()]", made.head()),
            Ty::Any => format!("&{}", self.up(&format!("py::affixes({}, {name:?})", made.by_ref()))),
            Ty::Tuple(_) | Ty::VTuple(_) => {
                let all = self.coerce(made, &Ty::VTuple(Box::new(Ty::Bytes)))?;
                format!("&{}.0", all.head())
            }
            other => return self.no(offset, format!("{name}() of {}", self.show(&other))),
        })
    }

    pub fn bytes_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let Some((most, names)) = parameters(name).filter(|_| name != "encode") else { return Ok(None) };
        self.check_call(g, &format!("bytes.{name}"), most, names)?;
        let s = obj.head();
        let made = |code: String| E::atom(code, Ty::Bytes);
        Ok(Some(match name {
            "lower" | "upper" | "swapcase" | "capitalize" | "title" => made(format!("{s}.{name}()")),
            "isdigit" | "isalpha" | "isalnum" | "isspace" | "isascii" | "isupper" | "islower" | "istitle" => {
                E::atom(format!("{s}.{name}()"), Ty::Bool)
            }
            "strip" | "lstrip" | "rstrip" => {
                let chars = self.maybe_bytes(g.at.first())?;
                made(format!("{s}.{name}({chars})"))
            }
            "removeprefix" | "removesuffix" => {
                let part = self.bytes_arg(g.need(0)?)?;
                made(format!("{s}.{name}({part})"))
            }
            "split" | "rsplit" => {
                let sep = self.maybe_bytes(g.get(0, "sep"))?;
                let limit = self.int_or(g.get(1, "maxsplit"), "-1")?;
                E::atom(self.up(&format!("{s}.{name}({sep}, {limit})")), list(Ty::Bytes))
            }
            "splitlines" => {
                let keep = match g.get(0, "keepends") {
                    Some(a) => {
                        let flag = self.arg(a, &Ty::Bool)?;
                        self.truth(&flag)
                    }
                    None => "false".to_string(),
                };
                E::atom(format!("{s}.splitlines({keep})"), list(Ty::Bytes))
            }
            "partition" | "rpartition" => {
                let sep = self.bytes_arg(g.need(0)?)?;
                let last = name == "rpartition";
                E::atom(self.up(&format!("{s}.partition({sep}, {last})")), Ty::Tuple(vec![Ty::Bytes; 3]))
            }
            "join" => {
                let items = self.iter_bytes(g.need(0)?)?;
                made(format!("{s}.join({items})"))
            }
            "replace" => {
                let (old, new) = (self.bytes_arg(g.need(0)?)?, self.bytes_arg(g.need(1)?)?);
                let limit = self.int_or(g.at.get(2), "-1")?;
                made(format!("{s}.swap({old}, {new}, {limit})"))
            }
            "startswith" | "endswith" => {
                let parts = self.affix_list(g.need(0)?, name, g.offset)?;
                let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
                let end = name == "endswith";
                E::atom(format!("{s}.affixed({parts}, {start}, {stop}, {end})"), Ty::Bool)
            }
            "find" | "rfind" | "index" | "rindex" | "count" => {
                let wanted = self.arg(g.need(0)?, &Ty::Unknown)?;
                let wanted = self.needle(wanted)?;
                let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
                let last = name.starts_with('r');
                match name {
                    "count" => E::atom(format!("{s}.count_of({wanted}, {start}, {stop})"), Ty::Int),
                    "find" | "rfind" => E::atom(format!("{s}.position({wanted}, {start}, {stop}, {last})"), Ty::Int),
                    _ => E::atom(self.up(&format!("{s}.index_of({wanted}, {start}, {stop}, {last})")), Ty::Int),
                }
            }
            "ljust" | "rjust" | "center" => {
                let width = self.arg_as(g.need(0)?, &Ty::Int)?.own();
                let fill = match g.at.get(1) {
                    Some(a) => self.bytes_arg(a)?,
                    None => "&py::b(b\" \")".to_string(),
                };
                let align = match name {
                    "ljust" => '<',
                    "rjust" => '>',
                    _ => '^',
                };
                made(self.up(&format!("{s}.padded({width}, {fill}, {align:?})")))
            }
            "zfill" => {
                let width = self.arg_as(g.need(0)?, &Ty::Int)?.own();
                made(format!("{s}.zfill({width})"))
            }
            "expandtabs" => {
                let size = self.int_or(g.get(0, "tabsize"), "8")?;
                made(format!("{s}.expandtabs({size})"))
            }
            "hex" => {
                let sep = self.maybe_str(g.get(0, "sep"))?;
                E::atom(self.up(&format!("{s}.hex({sep})")), Ty::Str)
            }
            "decode" => {
                let (encoding, errors) = self.codec_args(g.get(0, "encoding"), g.get(1, "errors"))?;
                E::atom(self.up(&format!("{s}.decode({encoding}, {errors})")), Ty::Str)
            }
            _ => return Ok(None),
        }))
    }

    /// An optional bytes argument, `None` when left out
    fn maybe_bytes(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) if !a.written().is_some_and(is_none) => Ok(format!("Some({})", self.bytes_arg(a)?)),
            _ => Ok("None".to_string()),
        }
    }

    /// `re.<name>(pattern, ...)` where the pattern is made of bytes
    pub fn bytes_re(&mut self, name: &str, pattern: E, g: &Given, whole: X) -> R<E> {
        // how many arguments it takes, and where the flags come
        let (most, names, flags_at): (usize, &[&str], usize) = match name {
            "compile" => (2, &["flags"], 1),
            "split" => (4, &["maxsplit", "flags"], 3),
            "findall" => (3, &["flags"], 2),
            _ => return self.no(g.offset, format!("re.{name} with a bytes pattern")),
        };
        self.check_call(g, &format!("re.{name}"), most, names)?;
        let flags = self.int_or(g.get(flags_at, "flags"), "0")?;
        let code = self.up(&format!("py::regex::compile_bytes({}, {flags})", pattern.by_ref()));
        let compiled = E::atom(code, PATTERN);
        if name == "compile" {
            return Ok(compiled);
        }
        let mut rest = vec![Arg::done(self.arg_as(g.need(1)?, &Ty::Bytes)?)];
        if let Some(limit) = g.get(2, "maxsplit").filter(|_| name == "split") {
            rest.push(Arg::done(self.arg_as(limit, &Ty::Int)?));
        }
        self.library_method(compiled, PATTERN, name, rest, whole, &Ty::Unknown)
    }

    pub fn bytes_regex_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let p = obj.head();
        let code = match name {
            "split" => {
                self.check_call(g, "Pattern.split", 2, &["maxsplit"])?;
                let data = self.bytes_arg(g.need(0)?)?;
                let limit = self.int_or(g.get(1, "maxsplit"), "0")?;
                format!("{p}.split({data}, {limit})")
            }
            "findall" => {
                self.check_call(g, "Pattern.findall", 1, &[])?;
                format!("{p}.findall({})", self.bytes_arg(g.need(0)?)?)
            }
            _ => return self.no(g.offset, format!("the method {name} of a bytes pattern")),
        };
        Ok(Some(E::atom(self.up(&code), list(Ty::Bytes))))
    }
}
