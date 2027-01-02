// `urllib.parse`: taking addresses apart and putting them together
use super::*;

/// The characters Python takes off the front of an address
fn blank(c: char) -> bool {
    c <= ' '
}

const RELATIVE: &[&str] = &[
    "", "ftp", "http", "gopher", "nntp", "imap", "wais", "file", "https", "shttp", "mms", "prospero", "rtsp", "rtsps", "rtspu",
    "sftp", "svn", "svn+ssh", "ws", "wss",
];
const WITH_HOST: &[&str] = &[
    "", "ftp", "http", "gopher", "nntp", "telnet", "imap", "wais", "file", "mms", "https", "shttp", "snews", "prospero", "rtsp",
    "rtsps", "rtspu", "rsync", "svn", "svn+ssh", "sftp", "nfs", "git", "git+ssh", "ws", "wss", "itms-services",
];
const WITH_PARAMS: &[&str] = &[
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu", "sip", "sips", "mms", "sftp", "tel",
];

fn wrong(text: &str) -> Exc {
    Exc::new("ValueError", text)
}

// ------------------------------------------------------------- the parts ----

struct Pieces {
    scheme: Str,
    netloc: Str,
    path: Str,
    /// Only `urlparse` has them
    params: Option<Str>,
    query: Str,
    fragment: Str,
}

/// `SplitResult` or `ParseResult`: a tuple whose items have names
#[derive(Clone)]
pub struct Parts(Rc<Pieces>);

impl Parts {
    pub fn all(&self) -> Tup<Str> {
        let p = &self.0;
        let mut items = vec![p.scheme.clone(), p.netloc.clone(), p.path.clone()];
        items.extend(p.params.clone());
        items.extend([p.query.clone(), p.fragment.clone()]);
        Tup::new(items)
    }
    /// Whether this is a `SplitResult`, or a `ParseResult`
    pub fn is_called(&self, class: &str) -> bool {
        self.class_name() == class
    }
    pub fn scheme(&self) -> Str {
        self.0.scheme.clone()
    }
    pub fn netloc(&self) -> Str {
        self.0.netloc.clone()
    }
    pub fn path(&self) -> Str {
        self.0.path.clone()
    }
    pub fn params(&self) -> Res<Str> {
        self.0.params.clone().ok_or_else(|| no_attribute(self.class_name(), "params"))
    }
    pub fn query(&self) -> Str {
        self.0.query.clone()
    }
    pub fn fragment(&self) -> Str {
        self.0.fragment.clone()
    }
    fn user(&self) -> Option<&str> {
        self.0.netloc.rsplit_once('@').map(|(user, _)| user)
    }
    pub fn username(&self) -> Option<Str> {
        self.user().map(|user| Str::from(user.split(':').next().unwrap_or_default()))
    }
    pub fn password(&self) -> Option<Str> {
        self.user()?.split_once(':').map(|(_, word)| Str::from(word))
    }
    /// The host and the port as they are written
    fn place(&self) -> (&str, Option<&str>) {
        let all = self.0.netloc.rsplit_once('@').map_or(&*self.0.netloc, |(_, place)| place);
        let (host, port) = match all.split_once('[') {
            Some((_, inside)) => {
                let (host, after) = inside.split_once(']').unwrap_or((inside, ""));
                (host, after.split_once(':').map(|(_, port)| port))
            }
            None => all.split_once(':').map_or((all, None), |(host, port)| (host, Some(port))),
        };
        (host, port.filter(|port| !port.is_empty()))
    }
    pub fn hostname(&self) -> Option<Str> {
        let (host, _) = self.place();
        if host.is_empty() {
            return None;
        }
        let (name, zone) = host.find('%').map_or((host, ""), |at| host.split_at(at));
        Some(Str::from(format!("{}{zone}", &*Str::from(name).lower())))
    }
    pub fn port(&self) -> Res<Option<i64>> {
        let Some(port) = self.place().1 else { return Ok(None) };
        if !port.bytes().all(|c| c.is_ascii_digit()) {
            return Err(wrong(&format!("Port could not be cast to integer value as {}", str_repr(port))));
        }
        match port.trim_start_matches('0').parse::<i64>() {
            Ok(number) if number <= 65535 => Ok(Some(number)),
            Err(_) if port.bytes().all(|c| c == b'0') => Ok(Some(0)),
            _ => Err(wrong("Port out of range 0-65535")),
        }
    }
    pub fn geturl(&self) -> Str {
        let p = &self.0;
        unsplit(&p.scheme, &p.netloc, &with_params(&p.path, p.params.as_deref().unwrap_or("")), &p.query, &p.fragment)
    }
    /// `_replace`, given each name with its value
    pub fn replace(&self, changes: Vec<(&str, Str)>) -> Res<Parts> {
        let p = &self.0;
        let mut made = Pieces {
            scheme: p.scheme.clone(),
            netloc: p.netloc.clone(),
            path: p.path.clone(),
            params: p.params.clone(),
            query: p.query.clone(),
            fragment: p.fragment.clone(),
        };
        for (name, value) in changes {
            match name {
                "scheme" => made.scheme = value,
                "netloc" => made.netloc = value,
                "path" => made.path = value,
                "params" if made.params.is_some() => made.params = Some(value),
                "query" => made.query = value,
                "fragment" => made.fragment = value,
                _ => return Err(wrong(&format!("Got unexpected field names: [{}]", str_repr(name)))),
            }
        }
        Ok(Parts(Rc::new(made)))
    }
}

impl Object for Parts {
    fn class_name(&self) -> &'static str {
        if self.0.params.is_some() { "ParseResult" } else { "SplitResult" }
    }
    fn qualified_name(&self) -> &'static str {
        if self.0.params.is_some() { "urllib.parse.ParseResult" } else { "urllib.parse.SplitResult" }
    }
    fn classes(&self) -> &'static [&'static str] {
        if self.0.params.is_some() { &["ParseResult", "tuple"] } else { &["SplitResult", "tuple"] }
    }
    fn kinds(&self) -> Option<&'static [&'static str]> {
        Some(data_kinds("tuple"))
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        let names: &[&str] = if self.0.params.is_some() {
            &["scheme", "netloc", "path", "params", "query", "fragment"]
        } else {
            &["scheme", "netloc", "path", "query", "fragment"]
        };
        let shown: Vec<String> = names.iter().zip(self.all().iter()).map(|(name, part)| format!("{name}={}", part.repr())).collect();
        format!("{}({})", self.class_name(), shown.join(", "))
    }
    fn obj_eq(&self, other: &Self) -> bool {
        self.all().py_eq(&other.all())
    }
    fn obj_hash(&self) -> u64 {
        self.all().to_value().py_hash()
    }
    fn obj_cmp(&self, other: &Self) -> Res<Ordering> {
        self.all().py_cmp(&other.all())
    }
    fn obj_compares(&self) -> bool {
        true
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "scheme" => self.scheme().to_value(),
            "netloc" => self.netloc().to_value(),
            "path" => self.path().to_value(),
            "params" => self.params()?.to_value(),
            "query" => self.query().to_value(),
            "fragment" => self.fragment().to_value(),
            "username" => self.username().to_value(),
            "password" => self.password().to_value(),
            "hostname" => self.hostname().to_value(),
            "port" => self.port()?.to_value(),
            _ => return Err(no_attribute(self.class_name(), name)),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        match (name, args.as_slice()) {
            ("as a tuple" | "as a named tuple", _) => Ok(self.all().to_value()),
            ("geturl", []) => Ok(self.geturl().to_value()),
            ("__getitem__", [Value::Int(at)]) => Ok(self.all().at(*at)?.to_value()),
            ("index" | "count", _) => call(&self.all().to_value(), name, args),
            _ => cannot(&format!("{name}() of a {}", self.class_name())),
        }
    }
    fn call_kw(&self, name: &str, args: Vec<Value>, kwargs: Vec<(&str, Value)>) -> Res<Value> {
        if name != "_replace" || !args.is_empty() {
            cannot(&format!("{name}() of a {}", self.class_name()));
        }
        let changes = kwargs.into_iter().map(|(name, value)| Ok((name, Str::from_value(&value)?))).collect::<Res<Vec<_>>>()?;
        Ok(self.replace(changes)?.to_value())
    }
}

/// An address between brackets, which has to be one of IPv6
fn check_bracketed(host: &str) -> Res<()> {
    if let Some(rest) = host.strip_prefix('v') {
        let fine = rest.split_once('.').is_some_and(|(number, after)| {
            !number.is_empty() && number.bytes().all(|c| c.is_ascii_hexdigit()) && !after.is_empty()
        });
        return if fine { Ok(()) } else { Err(wrong("IPvFuture address is invalid")) };
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return Err(wrong("An IPv4 address cannot be in brackets"));
    }
    let (address, zone) = host.split_once('%').map_or((host, None), |(address, zone)| (address, Some(zone)));
    let zoned = zone.is_none_or(|zone| !zone.is_empty() && !zone.contains('%'));
    if zoned && address.parse::<std::net::Ipv6Addr>().is_ok() {
        return Ok(());
    }
    Err(wrong(&format!("{} does not appear to be an IPv4 or IPv6 address", str_repr(host))))
}

fn check_netloc(netloc: &str) -> Res<()> {
    let (open, close) = (netloc.contains('['), netloc.contains(']'));
    if open != close {
        return Err(wrong("Invalid IPv6 URL"));
    }
    if !open {
        return Ok(());
    }
    let place = netloc.rsplit_once('@').map_or(netloc, |(_, place)| place);
    match place.split_once('[') {
        Some((before, inside)) => {
            let (host, after) = inside.split_once(']').unwrap_or((inside, ""));
            if !before.is_empty() || !after.is_empty() && !after.starts_with(':') {
                return Err(wrong("Invalid IPv6 URL"));
            }
            check_bracketed(host)
        }
        None => check_bracketed(place.split(':').next().unwrap_or_default()),
    }
}

/// Characters that stand for text with one of `/?#@:` in it
fn hides_a_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x2047..=0x2049 | 0x2100 | 0x2101 | 0x2105 | 0x2106 | 0x2a74 | 0xfe13 | 0xfe16 | 0xfe55 | 0xfe56 | 0xfe5f | 0xfe6b | 0xff03
            | 0xff0f | 0xff1a | 0xff1f | 0xff20
    )
}

/// `urlsplit`
pub fn urlsplit(url: &Str, scheme: &Str, fragments: bool) -> Res<Parts> {
    let tidy = |text: &str| text.replace(['\t', '\r', '\n'], "");
    let whole = tidy(url.trim_start_matches(blank));
    let mut scheme = tidy(scheme.trim_matches(blank));
    let mut rest = whole.as_str();
    if let Some((first, after)) = rest.split_once(':') {
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
        if first.starts_with(|c: char| c.is_ascii_alphabetic()) && first.chars().all(named) {
            scheme = first.to_ascii_lowercase();
            rest = after;
        }
    }
    let mut netloc = "";
    if let Some(after) = rest.strip_prefix("//") {
        (netloc, rest) = after.split_at(after.find(['/', '?', '#']).unwrap_or(after.len()));
        check_netloc(netloc)?;
    }
    let (mut fragment, mut query) = ("", "");
    if fragments {
        (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    }
    if let Some((path, after)) = rest.split_once('?') {
        (rest, query) = (path, after);
    }
    if netloc.chars().any(hides_a_mark) {
        return Err(wrong(&format!("netloc '{netloc}' contains invalid characters under NFKC normalization")));
    }
    Ok(Parts(Rc::new(Pieces {
        scheme: Str::from(scheme),
        netloc: Str::from(netloc),
        path: Str::from(rest),
        params: None,
        query: Str::from(query),
        fragment: Str::from(fragment),
    })))
}

/// `urlparse`
pub fn urlparse(url: &Str, scheme: &Str, fragments: bool) -> Res<Parts> {
    let split = urlsplit(url, scheme, fragments)?;
    let p = &split.0;
    let mut cut = None;
    if WITH_PARAMS.contains(&&*p.scheme) {
        let last = p.path.rfind('/').unwrap_or(0);
        cut = p.path[last..].find(';').map(|at| last + at);
    }
    let (path, params) = cut.map_or((&*p.path, ""), |at| (&p.path[..at], &p.path[at + 1..]));
    Ok(Parts(Rc::new(Pieces {
        scheme: p.scheme.clone(),
        netloc: p.netloc.clone(),
        path: Str::from(path),
        params: Some(Str::from(params)),
        query: p.query.clone(),
        fragment: p.fragment.clone(),
    })))
}

fn with_params(path: &str, params: &str) -> String {
    if params.is_empty() { path.to_string() } else { format!("{path};{params}") }
}

fn unsplit(scheme: &str, netloc: &str, path: &str, query: &str, fragment: &str) -> Str {
    let mut url = String::new();
    if !scheme.is_empty() {
        url = format!("{scheme}:");
    }
    if !netloc.is_empty() {
        url.push_str(&format!("//{netloc}"));
        if !path.is_empty() && !path.starts_with('/') {
            url.push('/');
        }
    } else if path.starts_with("//") || !scheme.is_empty() && WITH_HOST.contains(&scheme) && (path.is_empty() || path.starts_with('/')) {
        url.push_str("//");
    }
    url.push_str(path);
    for (mark, part) in [('?', query), ('#', fragment)] {
        if !part.is_empty() {
            url.push(mark);
            url.push_str(part);
        }
    }
    Str::from(url)
}

/// `urlunsplit` of five parts, or `urlunparse` of six
pub fn together(parts: &Value, count: usize) -> Res<Str> {
    let given: Vec<Value> = parts.iter()?.collect();
    match given.first() {
        None => return Err(Exc::new("IndexError", "tuple index out of range")),
        Some(Value::None) if given.iter().any(|part| matches!(part, Value::Str(text) if !text.is_empty())) => {
            return Err(Exc::new("TypeError", "Cannot mix str and non-str arguments"));
        }
        Some(Value::None) => cannot("putting an address together from nothing, which Python makes bytes of"),
        _ => {}
    }
    if given.len() != count {
        // Python counts one of its own with them
        return Err(wrong(&match given.len() < count {
            true => format!("not enough values to unpack (expected {}, got {})", count + 1, given.len() + 1),
            false => format!("too many values to unpack (expected {})", count + 1),
        }));
    }
    let mut texts = Vec::new();
    for part in &given {
        texts.push(match part {
            Value::Str(text) => text.clone(),
            Value::None => Str::from(""),
            _ => cannot("putting an address together from anything but text"),
        });
    }
    let t = |i: usize| &*texts[i];
    Ok(match count {
        6 => unsplit(t(0), t(1), &with_params(t(2), t(3)), t(4), t(5)),
        _ => unsplit(t(0), t(1), t(2), t(3), t(4)),
    })
}

/// The text given to `name`; `None` where Python takes that for none
pub fn given(value: &Value, name: &str) -> Res<Str> {
    match (value, name) {
        (Value::Str(text), _) => Ok(text.clone()),
        (Value::None, "parse_qs" | "parse_qsl" | "urljoin") => Ok(Str::from("")),
        (Value::None, "unquote") => Err(Exc::new("TypeError", "argument of type 'NoneType' is not iterable")),
        (Value::None, "unquote_plus") => Err(no_attribute("NoneType", "replace")),
        _ => cannot(&format!("{name}() of a {}", value.type_name())),
    }
}
/// `urljoin` with one that may be `None`
pub fn urljoin_any(base: &Value, url: &Value, fragments: bool) -> Res<Str> {
    if let (false, Value::None) = (base.truthy(), url) {
        cannot("urljoin() that gives None");
    }
    urljoin(&given(base, "urljoin")?, &given(url, "urljoin")?, fragments)
}

/// `urljoin`
pub fn urljoin(base: &Str, url: &Str, fragments: bool) -> Res<Str> {
    if base.is_empty() {
        return Ok(url.clone());
    }
    if url.is_empty() {
        return Ok(base.clone());
    }
    let old = urlparse(base, &Str::from(""), fragments)?;
    let new = urlparse(url, &old.0.scheme, fragments)?;
    let (o, n) = (&old.0, &new.0);
    if n.scheme != o.scheme || !RELATIVE.contains(&&*n.scheme) {
        return Ok(url.clone());
    }
    let params = |p: &Pieces| p.params.clone().unwrap_or_else(|| Str::from(""));
    let mut netloc = n.netloc.clone();
    if WITH_HOST.contains(&&*n.scheme) {
        if !netloc.is_empty() {
            return Ok(unsplit(&n.scheme, &netloc, &with_params(&n.path, &params(n)), &n.query, &n.fragment));
        }
        netloc = o.netloc.clone();
    }
    if n.path.is_empty() && params(n).is_empty() {
        let query = if n.query.is_empty() { &o.query } else { &n.query };
        return Ok(unsplit(&n.scheme, &netloc, &with_params(&o.path, &params(o)), query, &n.fragment));
    }
    let mut segments: Vec<&str> = Vec::new();
    if !n.path.starts_with('/') {
        segments = str::split(&o.path, '/').collect();
        // what follows the last slash is not a folder
        if segments.last().is_some_and(|last| !last.is_empty()) {
            segments.pop();
        }
        segments.extend(str::split(&n.path, '/'));
        let last = segments.len().saturating_sub(1);
        let mut at = 0;
        segments.retain(|segment| {
            at += 1;
            at == 1 || at > last || !segment.is_empty()
        });
    } else {
        segments.extend(str::split(&n.path, '/'));
    }
    let mut path: Vec<&str> = Vec::new();
    for segment in &segments {
        match *segment {
            ".." => drop(path.pop()),
            "." => {}
            other => path.push(other),
        }
    }
    if matches!(segments.last(), Some(&("." | ".."))) {
        path.push("");
    }
    let path = path.join("/");
    let path = if path.is_empty() { "/" } else { &path };
    Ok(unsplit(&n.scheme, &netloc, &with_params(path, &params(n)), &n.query, &n.fragment))
}

// --------------------------------------------------------------- quoting ----

pub fn quote_bytes(data: &[u8], safe: &str) -> String {
    let mut out = String::with_capacity(data.len());
    for &c in data {
        if c.is_ascii_alphanumeric() || b"_.-~".contains(&c) || c.is_ascii() && safe.as_bytes().contains(&c) {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

/// `quote`, or `quote_plus` where a space becomes a plus
pub fn quote(value: &Value, safe: &str, plus: bool) -> Res<Str> {
    let made = |data: &[u8]| {
        if plus && data.contains(&b' ') {
            return quote_bytes(data, &format!("{safe} ")).replace(' ', "+");
        }
        quote_bytes(data, safe)
    };
    match value {
        Value::Str(text) => Ok(Str::from(made(text.as_bytes()))),
        Value::Bytes(data) => Ok(Str::from(made(data))),
        Value::Obj(_) => cannot("quote() of an object"),
        _ => Err(Exc::new("TypeError", "quote_from_bytes() expected bytes")),
    }
}

/// `unquote_to_bytes`
pub fn unquote_bytes(text: &[u8]) -> Vec<u8> {
    let digit = |at: usize| text.get(at).and_then(|c| (*c as char).to_digit(16));
    let (mut out, mut i) = (Vec::with_capacity(text.len()), 0);
    while i < text.len() {
        match (text[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// `unquote`, or `unquote_plus` where a plus becomes a space
pub fn unquote(text: &Str, plus: bool) -> Res<Str> {
    let text = if plus { text.replace('+', " ") } else { text.to_string() };
    if !text.contains('%') {
        return Ok(Str::from(text));
    }
    // what is not ASCII stays, and keeps what is on its two sides apart
    let mut out = String::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let plain = rest.find(|c: char| !c.is_ascii()).unwrap_or(rest.len());
        let (run, after) = rest.split_at(plain);
        out.push_str(&Bytes::from(unquote_bytes(run.as_bytes())).decode("utf-8", "replace")?);
        let other = after.find(|c: char| c.is_ascii()).unwrap_or(after.len());
        let (kept, after) = after.split_at(other);
        out.push_str(kept);
        rest = after;
    }
    Ok(Str::from(out))
}

/// `urlencode`
pub fn urlencode(query: &Value, each: bool, safe: &str, plus: bool) -> Res<Str> {
    let refused = || Exc::new("TypeError", "not a valid non-string sequence or mapping object");
    let pairs: Vec<Value> = match query {
        Value::Dict(dict) => dict.items().map(|pair| pair.to_value()).collect(),
        Value::List(_) | Value::Tuple(_) | Value::Str(_) | Value::Bytes(_) | Value::Deque(_) => {
            let items: Vec<Value> = query.iter()?.collect();
            if items.first().is_some_and(|first| !first.is_a("tuple")) {
                return Err(refused());
            }
            items
        }
        Value::Set(set) if set.length() == 0 => Vec::new(),
        Value::Obj(_) => cannot("urlencode() of an object"),
        _ => return Err(refused()),
    };
    let quoted = |value: &Value| match value {
        Value::Bytes(_) => quote(value, safe, plus),
        _ => quote(&Value::Str(Str::from(value.py_str())), safe, plus),
    };
    let mut out: Vec<String> = Vec::new();
    for pair in pairs {
        let items = pair.iter().map_err(|_| Exc::new("TypeError", &format!("cannot unpack non-iterable {} object", pair.type_name())))?;
        let mut pair = unpack(items, 2)?;
        let (Some(name), Some(value)) = (pair.next(), pair.next()) else { continue };
        let name = quoted(&name)?;
        let several = each && matches!(value, Value::List(_) | Value::Tuple(_) | Value::Dict(_) | Value::Set(_) | Value::Deque(_));
        if each && matches!(value, Value::Obj(_)) {
            cannot("urlencode() of an object with doseq");
        }
        if several {
            for one in value.iter()? {
                out.push(format!("{name}={}", quoted(&one)?));
            }
        } else {
            out.push(format!("{name}={}", quoted(&value)?));
        }
    }
    Ok(Str::from(out.join("&")))
}

/// `parse_qsl`
pub fn parse_qsl(query: &Str, blanks: bool, strict: bool, most: Option<i64>, separator: &Str) -> Res<List<(Str, Str)>> {
    if separator.is_empty() {
        return Err(wrong("Separator must be of type string or bytes."));
    }
    let mut out = Vec::new();
    if query.is_empty() {
        return Ok(List::new(out));
    }
    if most.is_some_and(|most| most < 1 + query.matches(&**separator).count() as i64) {
        return Err(wrong("Max number of fields exceeded"));
    }
    for field in str::split(query, &**separator) {
        if field.is_empty() && !strict {
            continue;
        }
        let (name, value) = match field.split_once('=') {
            Some(pair) => pair,
            None if strict => return Err(wrong(&format!("bad query field: {}", str_repr(field)))),
            None => (field, ""),
        };
        if !value.is_empty() || blanks {
            out.push((unquote(&Str::from(name), true)?, unquote(&Str::from(value), true)?));
        }
    }
    Ok(List::new(out))
}

/// `parse_qs`
pub fn parse_qs(query: &Str, blanks: bool, strict: bool, most: Option<i64>, separator: &Str) -> Res<Dict<Str, List<Str>>> {
    let out: Dict<Str, List<Str>> = Dict::new(Vec::new());
    for (name, value) in parse_qsl(query, blanks, strict, most, separator)?.iter() {
        match out.get(&name) {
            Some(list) => list.append(value),
            None => out.put(name, List::new(vec![value])),
        }
    }
    Ok(out)
}

/// `_splittype`: what is before the first colon, in lower case, and the rest
pub fn scheme_of(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.split_once(':')?;
    (!scheme.is_empty() && !scheme.contains('/')).then(|| (Str::from(scheme).lower().to_string(), rest))
}

/// `_splithost`: the host of `//host/path` if there is one, and the path
pub fn host_of(rest: &str) -> (Option<&str>, String) {
    let Some(after) = rest.strip_prefix("//") else { return (None, rest.to_string()) };
    let (host, path) = after.split_at(after.find(['/', '#', '?']).unwrap_or(after.len()));
    (Some(host), if path.is_empty() || path.starts_with('/') { path.to_string() } else { format!("/{path}") })
}
