//! Python's `urllib`: which calls `runtime/urls.rs` and `runtime/web.rs` answer
use super::builtins::Given;
use super::call::Arg;
use super::*;
use rustpython_parser::ast::Expr;

const PARTS: Ty = Ty::Native("url parts");
pub(super) const REQUEST: Ty = Ty::Native("web request");
pub(super) const RESPONSE: Ty = Ty::Native("web response");
const HEADERS: Ty = Ty::Native("web headers");
const OPENER: Ty = Ty::Native("web opener");

/// The classes: where they are, what `type()` calls them, and their type here
pub(super) const CLASSES: &[(&str, &str, Ty)] = &[
    ("urllib.request.Request", "Request", REQUEST),
    ("urllib.request.OpenerDirector", "OpenerDirector", OPENER),
    ("http.client.HTTPResponse", "HTTPResponse", RESPONSE),
    ("http.client.HTTPMessage", "HTTPMessage", HEADERS),
    ("urllib.parse.SplitResult", "SplitResult", PARTS),
    ("urllib.parse.ParseResult", "ParseResult", PARTS),
];

pub(super) fn class_type(path: &str) -> Option<Ty> {
    CLASSES.iter().find(|(full, ..)| *full == path).map(|(.., ty)| ty.clone())
}

fn texts() -> Ty {
    Ty::List(Box::new(Ty::Tuple(vec![Ty::Str, Ty::Str])))
}

impl Gen {
    /// A function of `urllib.parse`
    pub(super) fn addresses(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        let name = path.rsplit('.').next().unwrap_or("");
        let (code, ty) = match name {
            "quote" | "quote_plus" => {
                let slots = self.slots(g, path, &["string", "safe"], 2)?;
                let text = self.seen(slots[0], g.offset)?;
                let safe = self.text_or(slots[1], if name == "quote" { "/" } else { "" })?;
                (format!("py::urls::quote({text}, {safe}, {})", name == "quote_plus"), Ty::Str)
            }
            "unquote" | "unquote_plus" => {
                let slots = self.slots(g, path, &["string"], 1)?;
                let text = self.text_or_none(self.required(slots[0], g.offset)?, name)?;
                (format!("py::urls::unquote({text}, {})", name == "unquote_plus"), Ty::Str)
            }
            "urlencode" => {
                let slots = self.slots(g, path, &["query", "doseq", "safe", "encoding", "errors", "quote_via"], 3)?;
                let plus = match slots[5].map(|a| a.written().and_then(|e| self.path(e))) {
                    None => true,
                    Some(Some(way)) if way == "urllib.parse.quote_plus" => true,
                    Some(Some(way)) if way == "urllib.parse.quote" => false,
                    _ => return self.no(g.offset, "urlencode() with a quote_via of its own"),
                };
                if slots[3].is_some() || slots[4].is_some() {
                    return self.no(g.offset, "urlencode() with an encoding");
                }
                let query = self.seen(slots[0], g.offset)?;
                let (each, safe) = (self.truth_or(slots[1], false)?, self.text_or(slots[2], "")?);
                (format!("py::urls::urlencode({query}, {each}, {safe}, {plus})"), Ty::Str)
            }
            "parse_qs" | "parse_qsl" => {
                let names = ["qs", "keep_blank_values", "strict_parsing", "encoding", "errors", "max_num_fields", "separator"];
                let slots = self.slots(g, path, &names, names.len())?;
                if slots[3].is_some() || slots[4].is_some() {
                    return self.no(g.offset, format!("{name}() with an encoding"));
                }
                let query = self.text_or_none(self.required(slots[0], g.offset)?, name)?;
                let (blanks, strict) = (self.truth_or(slots[1], false)?, self.truth_or(slots[2], false)?);
                let (most, separator) = (self.maybe_int(slots[5])?, self.text_or(slots[6], "&")?);
                let ty = if name == "parse_qsl" { texts() } else { Ty::Dict(Box::new(Ty::Str), Box::new(Ty::List(Box::new(Ty::Str)))) };
                (format!("py::urls::{name}({query}, {blanks}, {strict}, {most}, {separator})"), ty)
            }
            "urlsplit" | "urlparse" => {
                let slots = self.slots(g, path, &["url", "scheme", "allow_fragments"], 3)?;
                let url = self.text_or_none(self.required(slots[0], g.offset)?, name)?;
                let (scheme, fragments) = (self.text_or(slots[1], "")?, self.truth_or(slots[2], true)?);
                (format!("py::urls::{name}({url}, {scheme}, {fragments})"), PARTS)
            }
            "urlunsplit" | "urlunparse" => {
                let slots = self.slots(g, path, &["components"], 1)?;
                let parts = self.seen(slots[0], g.offset)?;
                (format!("py::urls::together({parts}, {})", if name == "urlunsplit" { 5 } else { 6 }), Ty::Str)
            }
            "urljoin" => {
                let slots = self.slots(g, path, &["base", "url", "allow_fragments"], 3)?;
                let base = self.arg(self.required(slots[0], g.offset)?, &Ty::Str)?;
                let url = self.arg(self.required(slots[1], g.offset)?, &Ty::Str)?;
                let fragments = self.truth_or(slots[2], true)?;
                let known = self.full(&base.ty) == Ty::Str && self.full(&url.ty) == Ty::Str;
                let (ty, call) = if known { (Ty::Str, "urljoin") } else { (Ty::Any, "urljoin_any") };
                let (base, url) = (self.coerce(base, &ty)?, self.coerce(url, &ty)?);
                (format!("py::urls::{call}({}, {}, {fragments})", base.by_ref(), url.by_ref()), Ty::Str)
            }
            _ => return Ok(None),
        };
        Ok(Some(E::atom(self.up(&code), ty)))
    }

    /// A text, or what may be `None`, which each function takes in its own way
    fn text_or_none(&mut self, a: &Arg, name: &str) -> R<String> {
        let made = self.arg(a, &Ty::Str)?;
        if self.full(&made.ty) == Ty::Str {
            return Ok(made.by_ref());
        }
        let made = self.coerce(made, &Ty::Any)?;
        Ok(format!("&{}", self.up(&format!("py::urls::given({}, {name:?})", made.by_ref()))))
    }
    /// A value of any type, only looked at
    fn seen(&mut self, a: Option<&Arg>, offset: u32) -> R<String> {
        let made = self.arg(self.required(a, offset)?, &Ty::Unknown)?;
        Ok(self.look(made)?.by_ref())
    }
    fn text_or(&mut self, a: Option<&Arg>, default: &str) -> R<String> {
        match a {
            Some(a) => self.text_arg(a),
            None => Ok(E::text(default).by_ref()),
        }
    }
    fn truth_or(&mut self, a: Option<&Arg>, default: bool) -> R<String> {
        match a {
            Some(a) => {
                let made = self.arg(a, &Ty::Bool)?;
                Ok(self.truth(&made))
            }
            None => Ok(default.to_string()),
        }
    }
    /// What is sent along with a request
    fn sent(&mut self, a: Option<&Arg>) -> R<String> {
        let Some(a) = a else { return Ok("py::Value::None".to_string()) };
        let made = self.arg(a, &Ty::Unknown)?;
        let held = matches!(self.full(&made.ty), Ty::Native("bytearray"));
        let made = if held { self.held_bytes(made)? } else { made };
        Ok(self.coerce(made, &Ty::Any)?.own())
    }
    /// A `Request`, or the address one is made of
    fn asked(&mut self, a: Option<&Arg>, data: Option<&Arg>, offset: u32) -> R<String> {
        let made = self.arg(self.required(a, offset)?, &Ty::Unknown)?;
        if self.full(&made.ty) == REQUEST {
            return Ok(made.by_ref());
        }
        let made = self.coerce(made, &Ty::Any)?;
        let first = if data.is_some_and(|d| !d.written().is_some_and(is_none)) { "data" } else { "timeout" };
        Ok(format!("&{}", self.up(&format!("py::web::request_of({}, {first:?})", made.by_ref()))))
    }

    /// A function or class of `urllib.request`
    pub(super) fn web(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        let (code, ty) = match path {
            "urllib.request.Request" => {
                let names = ["url", "data", "headers", "origin_req_host", "unverifiable", "method"];
                let slots = self.slots(g, path, &names, names.len())?;
                if slots[3].is_some() || slots[4].is_some() {
                    return self.no(g.offset, "a Request with origin_req_host or unverifiable");
                }
                let url = self.text_arg(self.required(slots[0], g.offset)?)?;
                let data = self.sent(slots[1])?;
                let headers = match slots[2] {
                    Some(a) => self.seen(Some(a), g.offset)?,
                    None => "&py::Value::Dict(py::Dict::new(vec![]))".to_string(),
                };
                let method = match slots[5] {
                    Some(a) => self.arg_as(a, &opt(Ty::Str))?.own(),
                    None => "None".to_string(),
                };
                (format!("py::web::Request::new({url}, {data}, {headers}, {method})"), REQUEST)
            }
            "urllib.request.urlopen" => {
                let slots = self.slots(g, path, &["url", "data", "timeout"], 3)?;
                let (asked, data, limit) = (self.asked(slots[0], slots[1], g.offset)?, self.sent(slots[1])?, self.seconds(slots[2])?);
                (format!("py::web::urlopen({asked}, {data}, {limit})"), RESPONSE)
            }
            "urllib.request.build_opener" => {
                let proxies = match (g.at.as_slice(), g.named.is_empty()) {
                    ([], true) => "None".to_string(),
                    ([handler], true) => self.proxies(handler, g.offset)?,
                    _ => return self.no(g.offset, "build_opener() with more than one handler"),
                };
                (format!("py::web::build_opener({proxies})"), OPENER)
            }
            _ => return Ok(None),
        };
        Ok(Some(E::atom(self.up(&code), ty)))
    }

    /// The proxies of a `ProxyHandler(...)` written where it is used
    fn proxies(&mut self, handler: &Arg, offset: u32) -> R<String> {
        let call = match handler.written() {
            Some(Expr::Call(c)) if self.path(&c.func).as_deref() == Some("urllib.request.ProxyHandler") => c,
            Some(e) if self.path(e).as_deref() == Some("urllib.request.ProxyHandler") => return Ok("None".to_string()),
            _ => return self.no(offset, "build_opener() with anything but a ProxyHandler"),
        };
        let given = Given::new(super::call::args_of(call), offset);
        let slots = self.slots(&given, "ProxyHandler", &["proxies"], 1)?;
        match slots[0] {
            Some(a) if !a.written().is_some_and(is_none) => Ok(format!("Some({})", self.seen(Some(a), offset)?)),
            _ => Ok("None".to_string()),
        }
    }

    pub(super) fn web_method(&mut self, obj: &E, kind: &str, name: &str, g: &Given) -> R<Option<E>> {
        let head = obj.head();
        if kind == "url parts" && name == "_replace" && g.at.is_empty() {
            let mut changes = Vec::new();
            for a in &g.named {
                let Some(field) = &a.name else { return Ok(None) };
                changes.push(format!("({field:?}, {})", self.arg_as(a, &Ty::Str)?.own()));
            }
            return Ok(Some(E::atom(self.up(&format!("{head}.replace(vec![{}])", changes.join(", "))), PARTS)));
        }
        if kind == "web opener" && name == "open" {
            let slots = self.slots(g, "open", &["fullurl", "data", "timeout"], 3)?;
            let (asked, data, limit) = (self.asked(slots[0], slots[1], g.offset)?, self.sent(slots[1])?, self.seconds(slots[2])?);
            return Ok(Some(E::atom(self.up(&format!("{head}.open({asked}, {data}, {limit})")), RESPONSE)));
        }
        if matches!((kind, name), ("web request", "add_header" | "add_unredirected_header")) {
            let slots = self.slots(g, name, &["key", "val"], 2)?;
            let key = self.text_arg(self.required(slots[0], g.offset)?)?;
            let value = self.arg_as(self.required(slots[1], g.offset)?, &Ty::Any)?;
            return Ok(Some(E::atom(format!("{head}.{name}({key}, {})", value.own()), Ty::None)));
        }
        if !g.named.is_empty() || g.at.iter().any(|a| a.star) {
            return Ok(None);
        }
        let plain = |code: &str, ty: Ty| Ok(Some(E::atom(format!("{head}.{code}()"), ty)));
        let count = g.at.len();
        match (kind, name, count) {
            ("url parts", "geturl", 0) => plain("geturl", Ty::Str),
            ("web request", "get_method", 0) => plain("get_method", Ty::Str),
            ("web request", "get_full_url", 0) => plain("full_url", Ty::Str),
            ("web request", "header_items", 0) => plain("header_items", Ty::List(Box::new(Ty::Tuple(vec![Ty::Any, Ty::Any])))),
            ("web request", "has_header", 1) => Ok(Some(E::atom(format!("{head}.has_header({})", self.text_arg(g.need(0)?)?), Ty::Bool))),
            ("web request", "remove_header", 1) => Ok(Some(E::atom(format!("{head}.remove_header({})", self.text_arg(g.need(0)?)?), Ty::None))),
            ("web request", "get_header", 1 | 2) => {
                let key = self.text_arg(g.need(0)?)?;
                let other = if count == 2 { self.arg_as(g.need(1)?, &Ty::Any)?.own() } else { "py::Value::None".to_string() };
                Ok(Some(E::atom(format!("{head}.get_header({key}).unwrap_or({other})"), Ty::Any)))
            }
            ("web response", "readline", 1) => {
                let most = self.arg_as(g.need(0)?, &Ty::Int)?;
                Ok(Some(E::atom(self.up(&format!("{head}.readline(Some({}))", most.own())), Ty::Bytes)))
            }
            ("web response", "read" | "readline", 0 | 1) => {
                let most = self.maybe_int(g.at.first())?;
                Ok(Some(E::atom(self.up(&format!("{head}.{name}({most})")), Ty::Bytes)))
            }
            ("web response", "readlines", 0) => Ok(Some(E::atom(self.up(&format!("{head}.readlines()")), Ty::List(Box::new(Ty::Bytes))))),
            ("web response", "close", 0) => plain("close", Ty::None),
            ("web response", "isclosed", 0) => plain("isclosed", Ty::Bool),
            ("web response", "getcode", 0) => plain("status", Ty::Int),
            ("web response", "geturl", 0) => plain("url", Ty::Str),
            ("web response", "info", 0) => plain("headers", HEADERS),
            ("web response", "getheaders", 0) => plain("headers().items", texts()),
            ("web response", "getheader", 1 | 2) | ("web headers", "get", 1 | 2) => {
                let key = self.text_arg(g.need(0)?)?;
                let found = format!("{head}.{name}({key})");
                if count == 1 || g.at[1].written().is_some_and(is_none) {
                    return Ok(Some(E::atom(found, opt(Ty::Str))));
                }
                let other = self.arg(g.need(1)?, &Ty::Str)?;
                if self.full(&other.ty) == Ty::Str {
                    let v = self.temp("v");
                    return Ok(Some(E::atom(format!("{{ let {v} = {}; {found}.unwrap_or({v}) }}", other.own()), Ty::Str)));
                }
                let other = self.coerce(other, &Ty::Any)?;
                if name == "getheader" {
                    return Ok(Some(E::atom(self.up(&format!("{head}.getheader_or({key}, {})", other.own())), Ty::Any)));
                }
                Ok(Some(E::atom(format!("{found}.map_or({}, py::Value::Str)", other.own()), Ty::Any)))
            }
            ("web headers", "get_all", 1) => {
                Ok(Some(E::atom(format!("{head}.get_all({})", self.text_arg(g.need(0)?)?), opt(Ty::List(Box::new(Ty::Str))))))
            }
            ("web headers", "keys" | "values", 0) => plain(name, Ty::List(Box::new(Ty::Str))),
            ("web headers", "items", 0) => plain("items", texts()),
            ("web headers", "get_content_type", 0) => plain("get_content_type", Ty::Str),
            ("web headers", "get_content_charset", 0) => plain("get_content_charset", opt(Ty::Str)),
            _ => Ok(None),
        }
    }

    pub(super) fn web_attribute(&mut self, obj: &E, kind: &str, name: &str) -> Option<E> {
        let (call, fails, ty) = match (kind, name) {
            ("url parts", "scheme" | "netloc" | "path" | "query" | "fragment") => (name, false, Ty::Str),
            ("url parts", "params") => (name, true, Ty::Str),
            ("url parts", "username" | "password" | "hostname") => (name, false, opt(Ty::Str)),
            ("url parts", "port") => (name, true, opt(Ty::Int)),
            ("web request", "full_url" | "selector") => (name, false, Ty::Str),
            ("web request", "type") => ("scheme", false, Ty::Str),
            ("web request", "host") => (name, false, opt(Ty::Str)),
            ("web request", "data") => (name, false, Ty::Any),
            ("web request", "method") => (name, true, Ty::Str),
            ("web request", "headers") => (name, false, Ty::Dict(Box::new(Ty::Any), Box::new(Ty::Any))),
            ("web response", "status" | "code") => ("status", false, Ty::Int),
            ("web response", "version") => (name, false, Ty::Int),
            ("web response", "reason" | "msg") => ("reason", false, Ty::Str),
            ("web response", "url") => (name, false, Ty::Str),
            ("web response", "length") => (name, false, opt(Ty::Int)),
            ("web response", "closed") => (name, false, Ty::Bool),
            ("web response", "headers") => (name, false, HEADERS),
            ("web opener", "addheaders") => (name, false, texts()),
            _ => return None,
        };
        let code = format!("{}.{call}()", obj.head());
        Some(E::atom(if fails { self.up(&code) } else { code }, ty))
    }

    pub(super) fn set_web(&mut self, obj: &E, kind: &str, name: &str, value: E, offset: u32) -> R<String> {
        let head = obj.head();
        match (kind, name) {
            ("web request", "data") => {
                let value = if self.full(&value.ty) == Ty::Native("bytearray") { self.held_bytes(value)? } else { value };
                Ok(format!("{head}.set_data({});", self.coerce(value, &Ty::Any)?.own()))
            }
            ("web request", "method") => Ok(format!("{head}.set_method({});", self.coerce(value, &Ty::Str)?.by_ref())),
            ("web opener", "addheaders") => Ok(format!("{head}.set_addheaders({});", self.coerce(value, &texts())?.own())),
            _ => self.no(offset, format!("setting {name} of {}", self.show(&obj.ty))),
        }
    }
}

impl Gen {
    pub(super) fn parts_as_tuple(&self, e: E) -> E {
        if self.t.see(&e.ty) == PARTS { self.as_sequence(e) } else { e }
    }
}

impl Gen {
    /// `tempfile.NamedTemporaryFile`
    pub(super) fn temporary_file(&mut self, g: &Given) -> R<E> {
        let names = ["mode", "buffering", "encoding", "newline", "suffix", "prefix", "dir", "delete"];
        let slots = self.slots(g, "tempfile.NamedTemporaryFile", &names, names.len())?;
        let written = |a: Option<&Arg>| a.and_then(Arg::written).and_then(super::text).map(str::to_string);
        let mode = if slots[0].is_some() { written(slots[0]) } else { Some("w+b".to_string()) };
        let Some(mode) = mode.filter(|m| !m.contains('+') || m.contains('b')) else {
            return self.no(g.offset, "this mode for NamedTemporaryFile()");
        };
        let plain = |a: Option<&Arg>| a.is_none_or(|a| a.written().is_some_and(is_none));
        let known = written(slots[2]).is_some_and(|e| e.to_ascii_lowercase().replace(['-', '_'], "") == "utf8");
        if !plain(slots[1]) || !(plain(slots[2]) || known) || !(plain(slots[3]) || written(slots[3]).is_some()) {
            return self.no(g.offset, "these arguments for NamedTemporaryFile()");
        }
        let newline = written(slots[3]).map_or("None".to_string(), |n| format!("Some({n:?})"));
        let mut parts = Vec::new();
        for (i, a) in slots[4..7].iter().enumerate() {
            parts.push(match a {
                None => "None".to_string(),
                Some(a) if i == 2 && !a.written().is_some_and(is_none) => format!("Some(({}).clone())", self.file_name(a)?),
                Some(a) => self.arg_as(a, &opt(Ty::Str))?.own(),
            });
        }
        let passing = self.truth_or(slots[7], true)?;
        let ty = Ty::Native(if mode.contains('b') { "binary file" } else { "file" });
        Ok(E::atom(self.up(&format!("py::folders::temporary({mode:?}, {newline}, [{}], {passing})", parts.join(", "))), ty))
    }
}
