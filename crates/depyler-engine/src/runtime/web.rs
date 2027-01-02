// `urllib.request`: asking a web server for something, and its answer
use super::*;
use std::cell::RefCell;
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const LONGEST_LINE: usize = 65536;
const MOST_HEADERS: usize = 100;

fn st(text: &str) -> Str {
    Str::from(text)
}
fn wrong(class: &'static str, text: &str) -> Exc {
    Exc::new(class, text)
}
/// `URLError`, whose reason is a text or another exception
fn url_error(reason: Value) -> Exc {
    Exc::with_args("urllib.error.URLError", vec![reason])
}
/// A failure while connecting or sending, as `urlopen` passes it on
fn wrapped(error: Exc) -> Exc {
    if error.is("OSError") { url_error(error.to_value()) } else { error }
}

// ------------------------------------------------------------ connection ----

fn failure(error: &std::io::Error, limited: bool) -> Exc {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    match error.raw_os_error() {
        _ if limited && matches!(error.kind(), TimedOut | WouldBlock) => net::timed_out(),
        Some(code) => net::failure(code),
        None if error.kind() == TimedOut => net::timed_out(),
        None => wrong("OSError", &error.to_string()),
    }
}

/// Python turns a host name into ASCII by rules that are not offered here
fn check_host(host: &str) -> Res<()> {
    if !host.is_ascii() {
        cannot("a host name that is not ASCII");
    }
    let labels: Vec<&str> = host.split('.').collect();
    let last = labels.len() - 1;
    if labels[..last].iter().any(|label| label.is_empty() || label.len() > 63) {
        return Err(wrong("UnicodeError", "label empty or too long"));
    }
    if labels[last].len() > 63 {
        return Err(wrong("UnicodeError", "label too long"));
    }
    Ok(())
}

/// Each address of the host is tried in turn; the last failure is the one raised
fn connect(host: &str, port: i64, limit: Option<f64>) -> Res<TcpStream> {
    check_host(host)?;
    // the system looks at the last 16 bits only
    let to = (host.to_string(), port as u16);
    let found = thread::blocking(|| to.to_socket_addrs().map(|all| all.collect::<Vec<_>>())).map_err(|e| net::unknown_host(&e))?;
    let limit = match limit {
        Some(most) if most.is_nan() => return Err(wrong("ValueError", "Invalid value NaN (not a number)")),
        Some(most) if most < 0.0 => return Err(wrong("ValueError", "Timeout value out of range")),
        // it would have to be connected at once
        Some(most) if most == 0.0 => return Err(net::failure(if cfg!(windows) { 10035 } else if cfg!(target_os = "macos") { 36 } else { 115 })),
        // more than fits into 64 bits as billionths of a second
        Some(most) if most >= 9_223_372_036.854_775 => return Err(wrong("OverflowError", "timestamp out of range for platform time_t")),
        Some(most) if most > 1e9 => return Err(wrong("OverflowError", "timeout doesn't fit into C timeval")),
        Some(most) => Some(Duration::from_secs_f64(most).max(Duration::from_millis(1))),
        None => None,
    };
    let mut failed = net::timed_out();
    for address in found {
        let made = thread::blocking(|| match limit {
            Some(limit) => TcpStream::connect_timeout(&address, limit),
            None => TcpStream::connect(address),
        });
        match made {
            Ok(stream) => {
                let ready = stream.set_read_timeout(limit).and_then(|()| stream.set_write_timeout(limit)).and_then(|()| stream.set_nodelay(true));
                ready.map_err(|e| failure(&e, false))?;
                return Ok(stream);
            }
            Err(error) => failed = failure(&error, limit.is_some()),
        }
    }
    Err(failed)
}

enum Stream {
    Plain(TcpStream),
    Secure(tls::Secure),
}

impl Stream {
    fn limited(stream: &TcpStream) -> bool {
        stream.read_timeout().is_ok_and(|limit| limit.is_some())
    }
    /// Some of what has arrived; nothing at the end
    fn take(&mut self, into: &mut [u8]) -> Res<usize> {
        match self {
            Stream::Plain(stream) => loop {
                match thread::blocking(|| stream.read(into)) {
                    Ok(count) => return Ok(count),
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(failure(&error, Self::limited(stream))),
                }
            },
            Stream::Secure(stream) => stream.take(into),
        }
    }
    fn send(&mut self, data: &[u8]) -> Res<()> {
        match self {
            Stream::Plain(stream) => thread::blocking(|| tls::send_all(stream, data, stream.read_timeout().ok().flatten())).map_err(|e| failure(&e, Self::limited(stream))),
            Stream::Secure(stream) => stream.send(data),
        }
    }
}

/// What a connection gives, read a piece at a time
struct Reader {
    stream: Stream,
    held: Vec<u8>,
    at: usize,
    /// Whether waiting for more has once taken too long
    late: bool,
}

impl Reader {
    fn new(stream: Stream) -> Reader {
        Reader { stream, held: Vec::new(), at: 0, late: false }
    }
    /// Get more where there is none left; false at the end
    fn more(&mut self) -> Res<bool> {
        if self.at < self.held.len() {
            return Ok(true);
        }
        if self.late {
            return Err(wrong("OSError", "cannot read from timed out object"));
        }
        self.held.resize(65536, 0);
        self.at = 0;
        let got = self.stream.take(&mut self.held);
        self.held.truncate(*got.as_ref().unwrap_or(&0));
        if let Err(error) = &got {
            self.late = error.is("TimeoutError");
        }
        Ok(got? > 0)
    }
    /// That many bytes, or fewer at the end
    fn read(&mut self, most: Option<usize>) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        while most.is_none_or(|most| out.len() < most) && self.more()? {
            let have = self.held.len() - self.at;
            let count = most.map_or(have, |most| have.min(most - out.len()));
            out.extend_from_slice(&self.held[self.at..self.at + count]);
            self.at += count;
        }
        Ok(out)
    }
    fn line(&mut self, most: Option<usize>) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        while most.is_none_or(|most| out.len() < most) && self.more()? {
            let have = &self.held[self.at..];
            let end = have.iter().position(|c| *c == b'\n').map(|i| i + 1);
            let count = end.unwrap_or(have.len());
            let count = most.map_or(count, |most| count.min(most - out.len()));
            out.extend_from_slice(&have[..count]);
            self.at += count;
            if out.last() == Some(&b'\n') {
                break;
            }
        }
        Ok(out)
    }
    fn short_line(&mut self, what: &str) -> Res<Vec<u8>> {
        let line = self.line(Some(LONGEST_LINE + 1))?;
        if line.len() > LONGEST_LINE {
            return Err(wrong("http.client.LineTooLong", &format!("got more than {LONGEST_LINE} bytes when reading {what}")));
        }
        Ok(line)
    }
    /// The version, number and words of the first line
    fn status(&mut self) -> Res<(String, i64, String)> {
        let line = latin(&self.short_line("status line")?);
        if line.is_empty() {
            return Err(wrong("http.client.RemoteDisconnected", "Remote end closed connection without response"));
        }
        let bad = || wrong("http.client.BadStatusLine", &line);
        let blank = |c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c);
        let (version, rest) = line.trim_start_matches(blank).split_once(blank).ok_or_else(bad)?;
        let rest = rest.trim_start_matches(blank);
        let (number, words) = rest.split_once(blank).unwrap_or((rest, ""));
        if !version.starts_with("HTTP/") || number.is_empty() {
            return Err(bad());
        }
        match int_from_str(&st(number), 10) {
            Ok(number @ 100..=999) => Ok((version.to_string(), number, words.trim_matches(blank).to_string())),
            _ => Err(bad()),
        }
    }
    fn header_lines(&mut self) -> Res<Vec<u8>> {
        let (mut out, mut count) = (Vec::new(), 0);
        loop {
            let line = self.short_line("header line")?;
            count += 1;
            if count > MOST_HEADERS {
                return Err(wrong("http.client.HTTPException", &format!("got more than {MOST_HEADERS} headers")));
            }
            out.extend_from_slice(&line);
            if matches!(line.as_slice(), b"\r\n" | b"\n" | b"") {
                return Ok(out);
            }
        }
    }
}

fn latin(data: &[u8]) -> String {
    data.iter().map(|c| *c as char).collect()
}

// --------------------------------------------------------------- headers ----

/// `http.client.HTTPMessage`: the headers of an answer
#[derive(Clone)]
pub struct Headers(Rc<(Vec<(Str, Str)>, bool)>);

impl Headers {
    /// By the rules of Python's `email.feedparser`
    fn parse(data: &[u8]) -> Headers {
        let text = latin(data);
        let mut lines: Vec<&str> = Vec::new();
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let end = rest.find(['\n', '\r']).map_or(rest.len(), |i| i + if rest[i..].starts_with("\r\n") { 2 } else { 1 });
            let (line, after) = rest.split_at(end);
            lines.push(line);
            rest = after;
        }
        let mut found: Vec<(Str, String)> = Vec::new();
        // the header that lines which begin with a blank go on with
        let mut open = false;
        // whether there are lines that Python keeps as a text of its own
        let mut more = false;
        for (at, line) in lines.iter().enumerate() {
            let named = line.find(':').filter(|i| line[..*i].bytes().all(|c| (33..=126).contains(&c)));
            if line.starts_with([' ', '\t']) {
                if let (true, Some((_, value))) = (open, found.last_mut()) {
                    value.push_str(line);
                }
            } else if line.starts_with("From ") {
                open = false;
                if at > 0 && at + 1 == lines.len() {
                    more = true;
                    break;
                }
            } else if let Some(colon) = named {
                open = colon > 0;
                if open {
                    found.push((st(&line[..colon]), line[colon + 1..].to_string()));
                }
            } else {
                more = at + 1 < lines.len() || line.trim_end_matches(['\r', '\n']) != "";
                break;
            }
        }
        let tidy = |value: String| st(value.trim_start_matches([' ', '\t', '\r', '\n']).trim_end_matches(['\r', '\n']));
        Headers(Rc::new((found.into_iter().map(|(name, value)| (name, tidy(value))).collect(), more)))
    }
    fn named(&self, name: &str) -> impl Iterator<Item = Str> + '_ {
        let name = st(name).lower();
        self.0 .0.iter().filter(move |(have, _)| have.lower() == name).map(|(_, value)| value.clone())
    }
    pub fn get(&self, name: &str) -> Option<Str> {
        let found = self.named(name).next();
        found
    }
    pub fn get_all(&self, name: &str) -> Option<List<Str>> {
        let all: Vec<Str> = self.named(name).collect();
        (!all.is_empty()).then(|| List::new(all))
    }
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    pub fn length(&self) -> i64 {
        self.0 .0.len() as i64
    }
    pub fn keys(&self) -> List<Str> {
        List::new(self.0 .0.iter().map(|(name, _)| name.clone()).collect())
    }
    pub fn values(&self) -> List<Str> {
        List::new(self.0 .0.iter().map(|(_, value)| value.clone()).collect())
    }
    pub fn items(&self) -> List<(Str, Str)> {
        List::new(self.0 .0.to_vec())
    }
    /// `dict(headers)`: each name as it is written, with the first value it has
    pub fn as_dict(&self) -> Dict<Str, Str> {
        Dict::collect(self.0 .0.iter().map(|(name, value)| (name.clone(), self.get(name).unwrap_or_else(|| value.clone()))))
    }
    pub fn get_content_type(&self) -> Str {
        let kind = self.get("content-type").map(|all| st(all.split_once(';').map_or(&*all, |(kind, _)| kind)).strip(None).lower());
        kind.filter(|kind| kind.matches('/').count() == 1).unwrap_or_else(|| st("text/plain"))
    }
    /// What `name=` says in the `Content-Type`
    fn parameter(&self, wanted: &str) -> Option<String> {
        let all = format!(";{}", &*self.get("content-type")?);
        let mut rest = all.as_str();
        let mut first = true;
        while let Some(after) = rest.strip_prefix(';') {
            let quotes = |end: usize| after[..end].matches('"').count() as i64 - after[..end].matches("\\\"").count() as i64;
            let ends = after.match_indices(';').map(|(i, _)| i);
            let end = ends.into_iter().find(|end| *end == 0 || quotes(*end) % 2 == 0).unwrap_or(after.len());
            let (part, left) = after.split_at(end);
            rest = left;
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            let name = st(name).strip(None).lower();
            if !std::mem::take(&mut first) && name.contains('*') && name.starts_with(wanted) {
                cannot("a charset* parameter in a Content-Type");
            }
            if *name == *wanted {
                let value = st(value).strip(None);
                let inside = |open: char, close: char| value.len() > 1 && value.starts_with(open) && value.ends_with(close);
                return Some(match () {
                    () if inside('"', '"') => value[1..value.len() - 1].replace("\\\\", "\\").replace("\\\"", "\""),
                    () if inside('<', '>') => value[1..value.len() - 1].to_string(),
                    () => value.to_string(),
                });
            }
        }
        None
    }
    pub fn get_content_charset(&self) -> Option<Str> {
        self.parameter("charset").filter(|name| name.is_ascii()).map(|name| st(&name).lower())
    }
    fn shown(&self) -> String {
        let mut out = String::new();
        let kind = self.get_content_type();
        if self.0 .1 || kind.starts_with("message/") || kind.starts_with("multipart/") {
            cannot("showing headers that are not all in order, or those of a message or of several parts");
        }
        for (name, value) in self.0 .0.iter() {
            let line = format!("{}: {}\n", &**name, &**value);
            if line.len() > 78 || !line.is_ascii() || value.contains(|c: char| c.is_ascii_control() && c != '\t') || &*value.strip(None) != &**value {
                cannot("showing headers of which one is long or not plain ASCII, as Python breaks them over lines");
            }
            out.push_str(&line);
        }
        out + "\n"
    }
}

impl Object for Headers {
    fn class_name(&self) -> &'static str {
        "HTTPMessage"
    }
    fn qualified_name(&self) -> &'static str {
        "http.client.HTTPMessage"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["HTTPMessage"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<http.client.HTTPMessage object at 0x{:016X}>", self.address())
    }
    fn obj_str(&self) -> String {
        self.shown()
    }
    fn obj_truthy(&self) -> bool {
        !self.0 .0.is_empty()
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let text = |i: usize| args.get(i).map_or_else(|| Err(wrong("TypeError", &format!("{name}() is missing an argument"))), Str::from_value);
        let other = || args.get(1).cloned().unwrap_or(Value::None);
        Ok(match (name, args.len()) {
            ("get", 1 | 2) => self.get(&*text(0)?).map_or_else(other, Value::Str),
            ("get_all", 1 | 2) => self.get_all(&text(0)?).map_or_else(other, List::into_value),
            ("__getitem__", 1) => self.get(&*text(0)?).to_value(),
            ("__contains__", 1) => self.has(&text(0)?).to_value(),
            ("__len__", 0) => self.length().to_value(),
            ("keys" | "as a tuple", 0) => self.keys().into_value(),
            ("values", 0) => self.values().into_value(),
            ("items", 0) => self.items().into_value(),
            ("as a dict", 0) => self.as_dict().into_value(),
            ("get_content_type", 0) => self.get_content_type().to_value(),
            ("get_content_charset", 0) => self.get_content_charset().to_value(),
            _ => cannot(&format!("{name}() of the headers of a web answer")),
        })
    }
    fn attr(&self, name: &str) -> Res<Value> {
        cannot(&format!("the attribute {name} of the headers of a web answer"))
    }
}

// ---------------------------------------------------------------- answer ----

struct Body {
    /// Gone once all was read, or the answer was closed
    from: Option<Reader>,
    nothing: bool,
    chunked: bool,
    /// What is left of the piece being read, when one is
    piece: Option<u64>,
    /// A piece came whose size makes no sense, which each read is told
    broken: bool,
    length: Option<u64>,
    closed: bool,
}

/// What can be asked while another thread waits for more of the answer
#[derive(Clone, Copy)]
struct Seen {
    closed: bool,
    gone: bool,
    length: Option<u64>,
}

struct Answer {
    body: RefCell<Body>,
    seen: std::cell::Cell<Seen>,
    status: i64,
    reason: Str,
    version: i64,
    headers: Headers,
    url: Str,
}

/// `http.client.HTTPResponse`
#[derive(Clone)]
pub struct Response(Rc<Answer>);

/// Closes the answer when a `with` block is left, however that happens
pub struct Closer(pub Response);
impl Drop for Closer {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn incomplete(partial: Vec<u8>, expected: Option<u64>) -> Exc {
    let expected = expected.map_or(Value::None, |n| Value::Int(n as i64));
    Exc::with_parts("http.client.IncompleteRead", vec![Value::Bytes(Bytes::from(partial))], (expected, Value::None))
}

fn too_long() -> Exc {
    wrong("OverflowError", "cannot fit 'int' into an index-sized integer")
}
/// A piece whose size is below zero: Python takes all there is for it, and then
/// misses the next one
fn below_zero(all: Vec<u8>) -> Exc {
    incomplete(all, None)
}

impl Body {
    fn exactly(&mut self, count: u64) -> Res<Vec<u8>> {
        let Some(from) = &mut self.from else { return Ok(Vec::new()) };
        if i64::try_from(count).is_err() {
            return Err(too_long());
        }
        let data = from.read(Some(count as usize))?;
        if (data.len() as u64) < count {
            let missing = count - data.len() as u64;
            return Err(incomplete(data, Some(missing)));
        }
        Ok(data)
    }
    /// What is left of this piece or the next one; `None` after the last
    fn next_piece(&mut self) -> Res<Option<u64>> {
        if self.broken {
            return Err(wrong("ValueError", "read length must be non-negative or -1"));
        }
        if let Some(left @ 1..) = self.piece {
            return Ok(Some(left));
        }
        if self.piece.is_some() {
            self.exactly(2)?;
        }
        let Some(from) = &mut self.from else { return Ok(None) };
        let line = latin(&from.short_line("chunk size")?);
        let line = line.split(';').next().unwrap_or_default();
        // what is a blank in text only is none in bytes
        let plain = line.chars().all(|c| c.is_ascii() && !('\x1c'..='\x1f').contains(&c));
        let size = match int_from_str(&st(line), 16) {
            Ok(size) if plain => size,
            // longer than anything can be, which is an error once it is read whole
            Err(error) if plain && error.is("OverflowError") => {
                self.piece = Some(u64::MAX);
                return Ok(self.piece);
            }
            _ => {
                self.from = None;
                return Err(incomplete(Vec::new(), None));
            }
        };
        let Ok(size) = u64::try_from(size) else {
            self.broken = size < -1;
            if self.broken {
                return self.next_piece();
            }
            self.piece = None;
            return Err(below_zero(from.read(None)?));
        };
        self.piece = Some(size).filter(|size| *size > 0);
        if size == 0 {
            while !matches!(from.short_line("trailer line")?.as_slice(), b"" | b"\n" | b"\r\n") {}
            self.from = None;
        }
        Ok(self.piece)
    }
    fn read_pieces(&mut self, most: Option<u64>) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        let mut want = most;
        let mut go = |body: &mut Body, out: &mut Vec<u8>| -> Res<()> {
            while let Some(left) = body.next_piece()? {
                if let Some(count) = want.filter(|want| *want <= left) {
                    out.extend(body.exactly(count)?);
                    body.piece = Some(left - count);
                    return Ok(());
                }
                out.extend(body.exactly(left)?);
                want = want.map(|want| want - left);
                body.piece = Some(0);
            }
            Ok(())
        };
        match go(self, &mut out) {
            Ok(()) => Ok(out),
            Err(error) if error.is("http.client.IncompleteRead") => {
                if let (Some(Value::Bytes(all)), None, true) = (error.args().0.first(), self.piece, self.from.is_some()) {
                    out.extend_from_slice(all);
                    self.piece = Some(0);
                }
                Err(incomplete(out, None))
            }
            Err(error) => Err(error),
        }
    }
    /// Count off what was read, and let go of the connection after the last
    fn counted(&mut self, data: Vec<u8>, wanted: bool) -> Vec<u8> {
        if data.is_empty() && wanted {
            self.from = None;
        } else if let Some(length) = &mut self.length {
            *length -= data.len() as u64;
            if *length == 0 {
                self.from = None;
            }
        }
        data
    }
    fn read(&mut self, most: Option<i64>) -> Res<Vec<u8>> {
        if self.nothing {
            self.from = None;
        }
        let most = most.and_then(|n| u64::try_from(n).ok());
        if self.from.is_none() {
            return Ok(Vec::new());
        }
        if self.chunked {
            return self.read_pieces(most);
        }
        if let Some(most) = most {
            let most = self.length.map_or(most, |length| most.min(length));
            let Some(from) = &mut self.from else { return Ok(Vec::new()) };
            let data = from.read(Some(most as usize))?;
            return Ok(self.counted(data, most > 0));
        }
        let data = match (self.length, &mut self.from) {
            (Some(length), _) => {
                let data = self.exactly(length);
                if data.as_ref().is_err_and(|e| !e.is("http.client.IncompleteRead")) {
                    return data;
                }
                self.length = data.as_ref().map_or(Some(length), |_| Some(0));
                data
            }
            (None, Some(from)) => Ok(from.read(None)?),
            (None, None) => Ok(Vec::new()),
        };
        self.from = None;
        data
    }
    fn line(&mut self, most: Option<i64>) -> Res<Vec<u8>> {
        let most = most.and_then(|n| u64::try_from(n).ok());
        if self.nothing || self.from.is_none() {
            return Ok(Vec::new());
        }
        if self.chunked {
            let mut out = Vec::new();
            while most.is_none_or(|most| (out.len() as u64) < most) {
                // as far as the line goes in what has arrived, or one more byte;
                // a piece that is cut off only counts once it is read
                let left = match self.next_piece() {
                    Err(error) if !error.is("http.client.IncompleteRead") => return Err(error),
                    Err(error) if error.args().0.first().is_some_and(Py::truthy) => {
                        self.piece = Some(0);
                        return Err(error);
                    }
                    Ok(Some(left)) if i64::try_from(left).is_err() => return Err(wrong("OverflowError", "Python int too large to convert to C ssize_t")),
                    left => left.ok().flatten().unwrap_or(0),
                };
                let mut count = 1;
                if let Some(from) = self.from.as_mut().filter(|_| left > 0) {
                    from.more()?;
                    let have = &from.held[from.at..];
                    let have = &have[..have.len().min(left as usize)];
                    count = have.iter().position(|c| *c == b'\n').map_or(have.len(), |i| i + 1).max(1) as u64;
                }
                // each time as much as was asked for, as Python has it
                let count = most.map_or(count, |most| count.min(most));
                let some = self.read_pieces(Some(count))?;
                out.extend_from_slice(&some);
                if some.is_empty() || some.ends_with(b"\n") {
                    break;
                }
            }
            return Ok(out);
        }
        let most = match (most, self.length) {
            (Some(most), Some(length)) => Some(most.min(length)),
            (most, length) => most.or(length),
        };
        let Some(from) = &mut self.from else { return Ok(Vec::new()) };
        let data = from.line(most.map(|most| most as usize))?;
        Ok(self.counted(data, most != Some(0)))
    }
}

impl Response {
    fn begin(mut from: Reader, method: &str, url: &str) -> Res<Response> {
        let (version, status, reason) = loop {
            let first = from.status()?;
            if first.1 != 100 {
                break first;
            }
            from.header_lines()?;
        };
        let version = match version.as_str() {
            "HTTP/1.0" | "HTTP/0.9" => 10,
            other if other.starts_with("HTTP/1.") => 11,
            other => return Err(wrong("http.client.UnknownProtocol", other)),
        };
        let headers = Headers::parse(&from.header_lines()?);
        let chunked = headers.get("transfer-encoding").is_some_and(|how| &*how.lower() == "chunked");
        let mut length = None;
        if let Some(said) = headers.get("content-length").filter(|_| !chunked) {
            length = match int_from_str(&said, 10) {
                Ok(length) => u64::try_from(length).ok(),
                // longer than anything can be
                Err(error) if error.is("OverflowError") && !said.contains('-') => Some(u64::MAX),
                Err(_) => None,
            };
        }
        if matches!(status, 204 | 304 | 100..=199) || method == "HEAD" {
            length = Some(0);
        }
        let body = Body { from: Some(from), nothing: method == "HEAD", chunked, piece: None, broken: false, length, closed: false };
        let seen = std::cell::Cell::new(Seen { closed: false, gone: false, length });
        Ok(Response(Rc::new(Answer { body: RefCell::new(body), seen, status, reason: st(&reason), version, headers, url: st(url) })))
    }
    /// Use what the answer is read from, once no other thread does
    fn with<T>(&self, work: impl FnOnce(&mut Body) -> T) -> T {
        let mut body = loop {
            match self.0.body.try_borrow_mut() {
                Ok(body) => break body,
                Err(_) => thread::blocking(|| std::thread::sleep(Duration::from_millis(1))),
            }
        };
        let done = work(&mut body);
        self.0.seen.set(Seen { closed: body.closed, gone: body.from.is_none(), length: body.length });
        done
    }
    pub fn read(&self, most: Option<i64>) -> Res<Bytes> {
        Ok(Bytes::from(self.with(|body| body.read(most))?))
    }
    pub fn readline(&self, most: Option<i64>) -> Res<Bytes> {
        Ok(Bytes::from(self.with(|body| body.line(most))?))
    }
    pub fn readlines(&self) -> Res<List<Bytes>> {
        Ok(List::new(self.lines().rest()?))
    }
    /// The lines, each read when it is asked for
    pub fn lines(&self) -> Iter<Bytes> {
        let me = self.clone();
        Iter::from_fn(move || Ok(Some(me.readline(None)?).filter(|line| !line.is_empty())))
    }
    pub fn close(&self) {
        self.with(|body| (body.closed, body.from) = (true, None));
    }
    pub fn closed(&self) -> bool {
        self.0.seen.get().closed
    }
    pub fn isclosed(&self) -> bool {
        self.0.seen.get().gone
    }
    /// What `with` starts with
    pub fn entered(&self) -> Res<&Response> {
        if self.closed() { Err(wrong("ValueError", "I/O operation on closed file.")) } else { Ok(self) }
    }
    pub fn length(&self) -> Option<i64> {
        let length = self.0.seen.get().length;
        length.map(|n| i64::try_from(n).unwrap_or_else(|_| cannot("the length of a web answer that is not a 64-bit number")))
    }
    pub fn status(&self) -> i64 {
        self.0.status
    }
    pub fn version(&self) -> i64 {
        self.0.version
    }
    pub fn reason(&self) -> Str {
        self.0.reason.clone()
    }
    pub fn url(&self) -> Str {
        self.0.url.clone()
    }
    pub fn headers(&self) -> Headers {
        self.0.headers.clone()
    }
    pub fn getheader(&self, name: &str) -> Option<Str> {
        let all: Vec<Str> = self.0.headers.named(name).collect();
        (!all.is_empty()).then(|| st(", ").join(all.into_iter()))
    }
    pub fn getheader_or(&self, name: &str, other: Value) -> Res<Value> {
        match (self.getheader(name), &other) {
            (Some(found), _) => Ok(Value::Str(found)),
            (None, Value::List(_) | Value::Tuple(_) | Value::Set(_) | Value::Dict(_) | Value::Deque(_)) => {
                let all = other.iter()?.map(|one| Str::from_value(&one)).collect::<Res<Vec<_>>>()?;
                Ok(Value::Str(st(", ").join(all.into_iter())))
            }
            (None, Value::Obj(_) | Value::Iter(_) | Value::Bytes(_)) => cannot("this default for getheader()"),
            (None, _) => Ok(other),
        }
    }
}

impl Object for Response {
    fn class_name(&self) -> &'static str {
        "HTTPResponse"
    }
    fn qualified_name(&self) -> &'static str {
        "http.client.HTTPResponse"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["HTTPResponse"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<http.client.HTTPResponse object at 0x{:016X}>", self.address())
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "status" | "code" => self.status().to_value(),
            "reason" | "msg" => self.reason().to_value(),
            "url" => self.url().to_value(),
            "headers" => self.headers().to_value(),
            "version" => self.version().to_value(),
            "closed" => self.closed().to_value(),
            "length" => self.length().to_value(),
            _ => cannot(&format!("the attribute {name} of a web answer")),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let most = || args.first().map_or(Ok(None), Option::<i64>::from_value);
        Ok(match (name, args.len()) {
            ("read", 0 | 1) => self.read(most()?)?.to_value(),
            ("readline", 1) if args[0].is_none() => cannot("readline(None) of a web answer"),
            ("readline", 0 | 1) => self.readline(most()?)?.to_value(),
            ("readlines", 0) => self.readlines()?.into_value(),
            ("next line", _) => Some(self.readline(None)?).filter(|line| !line.is_empty()).to_value(),
            ("close", 0) => {
                self.close();
                Value::None
            }
            ("isclosed", 0) => self.isclosed().to_value(),
            ("getcode", 0) => self.status().to_value(),
            ("geturl", 0) => self.url().to_value(),
            ("info", 0) => self.headers().to_value(),
            ("getheaders", 0) => self.headers().items().into_value(),
            ("getheader", 1 | 2) => self.getheader_or(&Str::from_value(&args[0])?, args.get(1).cloned().unwrap_or(Value::None))?,
            _ => cannot(&format!("{name}() of a web answer")),
        })
    }
}

/// What an `HTTPError` holds: the answer that was not wanted
#[derive(Clone)]
struct Refusal(Rc<(Str, Str, Response)>);

impl Object for Refusal {
    fn class_name(&self) -> &'static str {
        "HTTPError"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["HTTPError"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<HTTPError {}: {}>", self.0 .2.status(), str_repr(&self.0 .1))
    }
    fn obj_str(&self) -> String {
        format!("HTTP Error {}: {}", self.0 .2.status(), &*self.0 .1)
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "code" | "status" => self.0 .2.status().to_value(),
            "msg" | "reason" => self.0 .1.to_value(),
            "url" | "filename" => self.0 .0.to_value(),
            "headers" | "hdrs" => self.0 .2.headers().to_value(),
            "fp" => self.0 .2.to_value(),
            _ => cannot(&format!("the attribute {name} of an HTTPError")),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        if (name, args.len()) == ("geturl", 0) {
            return Ok(self.0 .0.to_value());
        }
        self.0 .2.call(name, args)
    }
}

fn http_error(url: &str, words: &str, answer: Response) -> Exc {
    let held = Refusal(Rc::new((st(url), st(words), answer))).to_value();
    Exc::with_parts("urllib.error.HTTPError", Vec::new(), (held, Value::None))
}

// --------------------------------------------------------------- request ----

struct Asked {
    /// Without the part after `#`, which is kept apart
    address: String,
    fragment: Option<String>,
    scheme: String,
    host: Option<String>,
    selector: String,
    /// The server asked for, once `host` is a proxy
    tunnel: Option<String>,
    data: Value,
    method: Option<Str>,
    /// Sent once only, and not after a redirect
    once: Vec<(Str, Value)>,
    visited: Option<Rc<RefCell<Vec<(String, usize)>>>>,
}

/// `urllib.request.Request`
#[derive(Clone)]
pub struct Request(Rc<(RefCell<Asked>, Dict<Value, Value>)>);

impl Request {
    pub fn new(url: &Str, data: Value, headers: &Value, method: Option<Str>) -> Res<Request> {
        let mut url = url.strip(None).to_string();
        if url.starts_with('<') && url.ends_with('>') {
            url = st(if url.len() > 1 { &url[1..url.len() - 1] } else { "" }).strip(None).to_string();
        }
        if let Some(rest) = url.strip_prefix("URL:") {
            url = st(rest).strip(None).to_string();
        }
        let (address, fragment) = match url.rsplit_once('#') {
            Some((address, fragment)) => (address.to_string(), Some(fragment.to_string())),
            None => (url.clone(), None),
        };
        let Some((scheme, rest)) = urls::scheme_of(&address) else {
            let shown = match &fragment {
                Some(fragment) if !fragment.is_empty() => &url,
                _ => &address,
            };
            return Err(wrong("ValueError", &format!("unknown url type: {}", str_repr(shown))));
        };
        let (host, selector) = urls::host_of(rest);
        let host = match host {
            Some(host) if !host.is_empty() => Some(urls::unquote(&st(host), false)?.to_string()),
            other => other.map(str::to_string),
        };
        // this is where Python looks for the host without its port, for cookies
        urls::urlparse(&st(&Self::whole(&address, &fragment)), &st(""), true)?;
        let asked = Asked {
            address,
            fragment,
            scheme,
            host,
            selector,
            tunnel: None,
            data: Value::None,
            method: method.filter(|m| !m.is_empty()),
            once: Vec::new(),
            visited: None,
        };
        let made = Request(Rc::new((RefCell::new(asked), Dict::new(Vec::new()))));
        made.set_data(data);
        let pairs = match by_names(headers) {
            Value::Dict(headers) => headers,
            Value::Obj(_) => cannot("these headers for a Request"),
            other => return Err(no_attribute(&other.type_name(), "items")),
        };
        for (name, value) in pairs.items() {
            made.add_header(&Str::from_value(&name)?, value);
        }
        Ok(made)
    }
    fn whole(address: &str, fragment: &Option<String>) -> String {
        match fragment {
            Some(fragment) if !fragment.is_empty() => format!("{address}#{fragment}"),
            _ => address.to_string(),
        }
    }
    pub fn full_url(&self) -> Str {
        let asked = self.0 .0.borrow();
        st(&Self::whole(&asked.address, &asked.fragment))
    }
    pub fn scheme(&self) -> Str {
        st(&self.0 .0.borrow().scheme)
    }
    pub fn host(&self) -> Option<Str> {
        self.0 .0.borrow().host.as_deref().map(st)
    }
    pub fn selector(&self) -> Str {
        st(&self.0 .0.borrow().selector)
    }
    pub fn data(&self) -> Value {
        self.0 .0.borrow().data.clone()
    }
    pub fn set_data(&self, data: Value) {
        if !matches!(data, Value::None | Value::Bytes(_) | Value::Str(_)) {
            cannot("the data of a Request that is not bytes");
        }
        if !data.py_eq(&self.data()) {
            self.0 .0.borrow_mut().data = data;
            self.remove_header(&st("Content-length"));
        }
    }
    /// The dictionary itself, so that a program may change it
    pub fn headers(&self) -> Dict<Value, Value> {
        self.0 .1.clone()
    }
    fn named_headers(&self) -> Res<Vec<(Str, Value)>> {
        self.0 .1.items().map(|(name, value)| Ok((Str::from_value(&name)?, value))).collect()
    }
    pub fn get_method(&self) -> Str {
        let asked = self.0 .0.borrow();
        asked.method.clone().unwrap_or_else(|| st(if matches!(asked.data, Value::None) { "GET" } else { "POST" }))
    }
    /// The method the request was given, if it was
    pub fn method(&self) -> Res<Str> {
        self.0 .0.borrow().method.clone().ok_or_else(|| no_attribute("Request", "method"))
    }
    pub fn set_method(&self, method: &Str) {
        self.0 .0.borrow_mut().method = Some(method.clone());
    }
    pub fn add_header(&self, name: &Str, value: Value) {
        self.0 .1.put(Value::Str(name.capitalize()), value);
    }
    pub fn add_unredirected_header(&self, name: &Str, value: Value) {
        let name = name.capitalize();
        let once = &mut self.0 .0.borrow_mut().once;
        match once.iter_mut().find(|(have, _)| *have == name) {
            Some((_, old)) => *old = value,
            None => once.push((name, value)),
        }
    }
    pub fn has_header(&self, name: &Str) -> bool {
        self.get_header(name).is_some()
    }
    pub fn get_header(&self, name: &Str) -> Option<Value> {
        let once = |asked: &Asked| asked.once.iter().find(|(have, _)| have == name).map(|(_, value)| value.clone());
        self.0 .1.get(&Value::Str(name.clone())).or_else(|| once(&self.0 .0.borrow()))
    }
    pub fn remove_header(&self, name: &Str) {
        self.0 .1.pop_or(&Value::Str(name.clone()), Value::None);
        self.0 .0.borrow_mut().once.retain(|(have, _)| have != name);
    }
    pub fn header_items(&self) -> List<(Value, Value)> {
        let all = Dict::new(self.0 .0.borrow().once.iter().map(|(name, value)| (Value::Str(name.clone()), value.clone())).collect());
        all.update(self.0 .1.items());
        List::new(all.items().collect())
    }
}

impl Object for Request {
    fn class_name(&self) -> &'static str {
        "Request"
    }
    fn qualified_name(&self) -> &'static str {
        "urllib.request.Request"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Request"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<urllib.request.Request object at 0x{:016X}>", self.address())
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "full_url" => self.full_url().to_value(),
            "type" => self.scheme().to_value(),
            "host" => self.host().to_value(),
            "selector" => self.selector().to_value(),
            "data" => self.data(),
            "headers" => self.headers().to_value(),
            _ => cannot(&format!("the attribute {name} of a Request whose type is only known at run time")),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let text = |i: usize| Str::from_value(&args[i]);
        Ok(match (name, args.len()) {
            ("add_header", 2) => {
                self.add_header(&text(0)?, args[1].clone());
                Value::None
            }
            ("has_header", 1) => self.has_header(&text(0)?).to_value(),
            ("get_header", 1 | 2) => self.get_header(&text(0)?).unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::None)),
            ("get_method", 0) => self.get_method().to_value(),
            ("get_full_url", 0) => self.full_url().to_value(),
            _ => cannot(&format!("{name}() of a Request whose type is only known at run time")),
        })
    }
}

// --------------------------------------------------------------- proxies ----

/// `getproxies_environment`
fn proxies_of_environment() -> Vec<(String, String)> {
    let all: Vec<(String, String)> = files::environ().items().map(|(name, value)| (name.to_string(), value.to_string())).collect();
    let mut found: Vec<(String, String)> = Vec::new();
    let mut put = |name: String, value: Option<&str>| {
        let at = found.iter().position(|(have, _)| *have == name);
        match (at, value) {
            (Some(at), Some(value)) => found[at].1 = value.to_string(),
            (None, Some(value)) => found.push((name, value.to_string())),
            (Some(at), None) => drop(found.remove(at)),
            (None, None) => {}
        }
    };
    let ends = |name: &str| name.len() > 5 && name.is_char_boundary(name.len() - 6) && name[name.len() - 6..].eq_ignore_ascii_case("_proxy");
    let about: Vec<&(String, String)> = all.iter().filter(|(name, _)| name.len() > 6 && ends(name)).collect();
    for (name, value) in &about {
        if !value.is_empty() {
            put(name[..name.len() - 6].to_lowercase(), Some(value));
        }
    }
    if all.iter().any(|(name, _)| name == "REQUEST_METHOD") {
        put("http".to_string(), None);
    }
    for (name, value) in about.iter().filter(|(name, _)| name.ends_with("_proxy")) {
        put(name[..name.len() - 6].to_lowercase(), Some(value.as_str()).filter(|v| !v.is_empty()));
    }
    found
}

/// A setting of the system: whether there are proxies, which, and for whom not
#[cfg(windows)]
fn setting(name: &str) -> Option<Value> {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, name: *const u16, flags: u32, kind: usize, data: *mut u16, size: *mut u32) -> i32;
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let folder = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let name = wide(name);
    let (mut kind, mut data) = (0u32, vec![0u16; 16384]);
    let mut size = (data.len() * 2) as u32;
    // SAFETY: the names end in a zero, and `size` says how much room there is;
    // 0x80000001 is the current user, and 0xffff takes a value of any kind
    let failed = unsafe { RegGetValueW(0x8000_0001u32 as i32 as isize, folder.as_ptr(), name.as_ptr(), 0xffff, std::ptr::from_mut(&mut kind) as usize, data.as_mut_ptr(), &mut size) };
    match (failed, kind) {
        (0, 4) => Some(Value::Int(i64::from(data[0]) | i64::from(data[1]) << 16)),
        (0, 1 | 2) => {
            let text = String::from_utf16_lossy(&data[..(size as usize / 2).min(data.len())]);
            Some(Value::Str(st(text.trim_end_matches('\0'))))
        }
        _ => None,
    }
}
#[cfg(not(windows))]
fn setting(_name: &str) -> Option<Value> {
    None
}

fn proxies_of_system() -> Vec<(String, String)> {
    if cfg!(target_os = "macos") || !setting("ProxyEnable").is_some_and(|on| on.truthy()) {
        return Vec::new();
    }
    let Some(Value::Str(servers)) = setting("ProxyServer") else { return Vec::new() };
    let mut servers = servers.to_string();
    if !servers.contains(['=', ';']) {
        servers = format!("http={servers};https={servers};ftp={servers}");
    }
    let mut found: Vec<(String, String)> = Vec::new();
    for one in servers.split(';') {
        // what follows one that is not understood is left out, as in Python
        let Some((name, address)) = one.split_once('=') else { return found };
        let typed = address.split_once("://").is_some_and(|(kind, _)| !kind.is_empty() && !kind.contains(['/', ':']));
        let address = match name {
            _ if typed => address.to_string(),
            "http" | "https" | "ftp" => format!("http://{address}"),
            "socks" => format!("socks://{address}"),
            _ => address.to_string(),
        };
        found.retain(|(have, _)| have != name);
        found.push((name.to_string(), address));
    }
    if let Some((_, socks)) = found.iter().find(|(name, address)| name == "socks" && !address.is_empty()).cloned() {
        let socks = socks.strip_prefix("socks://").map_or(socks.clone(), |rest| format!("socks4://{rest}"));
        for name in ["http", "https"] {
            if !found.iter().any(|(have, address)| have == name && !address.is_empty()) {
                found.retain(|(have, _)| have != name);
                found.push((name.to_string(), socks.clone()));
            }
        }
    }
    found
}

/// The host without its port, as `_splitport` has it
fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    }
}

/// Whether the proxies are not for this host
fn goes_direct(host: &str) -> bool {
    let set = proxies_of_environment();
    if !set.is_empty() {
        let Some((_, apart)) = set.iter().find(|(name, _)| name == "no") else { return false };
        if apart == "*" {
            return true;
        }
        let host = host.to_lowercase();
        let name = without_port(&host);
        return apart.split(',').map(str::trim).filter(|one| !one.is_empty()).any(|one| {
            let one = one.trim_start_matches('.').to_lowercase();
            let below = format!(".{one}");
            name == one || host == one || name.ends_with(&below) || host.ends_with(&below)
        });
    }
    if !setting("ProxyEnable").is_some_and(|on| on.truthy()) {
        return false;
    }
    let Some(Value::Str(apart)) = setting("ProxyOverride") else { return false };
    let host = without_port(host).to_lowercase();
    !apart.is_empty() && (*apart).split(';').map(str::trim).any(|one| match one {
        "<local>" => !host.contains('.'),
        _ => matches(one.to_lowercase().as_bytes(), host.as_bytes()),
    })
}

/// A name against a pattern with `*` and `?`
fn matches(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.first(), name.first()) {
        (None, None) => true,
        (Some(b'*'), _) => matches(&pattern[1..], name) || !name.is_empty() && matches(pattern, &name[1..]),
        (Some(b'['), _) => cannot("a proxy exception with [ in it"),
        (Some(p), Some(n)) => (*p == b'?' || p == n) && matches(&pattern[1..], &name[1..]),
        _ => false,
    }
}

// --------------------------------------------------------------- opening ----

/// What `build_opener` makes
#[derive(Clone)]
pub struct Opener(Rc<(Vec<(String, String)>, RefCell<List<(Str, Str)>>)>);

impl Object for Opener {
    fn class_name(&self) -> &'static str {
        "OpenerDirector"
    }
    fn qualified_name(&self) -> &'static str {
        "urllib.request.OpenerDirector"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["OpenerDirector"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<urllib.request.OpenerDirector object at 0x{:016X}>", self.address())
    }
}

/// How one request is made: through which proxies, and what it says of itself
struct Way {
    proxies: Vec<(String, String)>,
    says: Vec<(Str, Str)>,
    /// Hand back any answer: follow no redirect and raise no `HTTPError`
    plainly: bool,
}

fn says_python() -> List<(Str, Str)> {
    List::new(vec![(st("User-agent"), st("Python-urllib/3.12"))])
}

/// `build_opener`, with the proxies given to a `ProxyHandler`
pub fn build_opener(proxies: Option<&Value>) -> Res<Opener> {
    let proxies = match proxies {
        None | Some(Value::None) => default_proxies(),
        Some(Value::Dict(given)) => {
            let one = |(name, url): (Value, Value)| Ok((Str::from_value(&name)?.lower().to_string(), Str::from_value(&url)?.to_string()));
            let mut all: Vec<(String, String)> = Vec::new();
            for pair in given.items() {
                let pair = one(pair)?;
                all.retain(|(have, _)| *have != pair.0);
                all.push(pair);
            }
            all
        }
        Some(_) => return Err(wrong("AssertionError", "proxies must be a mapping")),
    };
    Ok(Opener(Rc::new((proxies, RefCell::new(says_python())))))
}

impl Opener {
    pub fn addheaders(&self) -> List<(Str, Str)> {
        self.0 .1.borrow().clone()
    }
    pub fn set_addheaders(&self, headers: List<(Str, Str)>) {
        *self.0 .1.borrow_mut() = headers;
    }
    pub fn open(&self, request: &Request, data: Value, limit: Option<f64>) -> Res<Response> {
        open(&Way { proxies: self.0 .0.clone(), says: self.addheaders().iter().collect(), plainly: false }, request, data, limit)
    }
}

fn default_proxies() -> Vec<(String, String)> {
    let set = proxies_of_environment();
    if cfg!(target_os = "macos") && set.is_empty() {
        return Vec::new();
    }
    if set.is_empty() { proxies_of_system() } else { set }
}

/// Python looks for proxies when `urlopen` is first called
static USUAL: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();

/// `urlopen`
pub fn urlopen(request: &Request, data: Value, limit: Option<f64>) -> Res<Response> {
    let proxies = USUAL.get_or_init(default_proxies).clone();
    open(&Way { proxies, says: says_python().iter().collect(), plainly: false }, request, data, limit)
}

/// One request and its answer, whatever that is: what the stand-ins for other libraries are built on
pub fn ask_plainly(request: &Request, limit: Option<f64>) -> Res<Response> {
    let proxies = USUAL.get_or_init(default_proxies).clone();
    open(&Way { proxies, says: Vec::new(), plainly: true }, request, Value::None, limit)
}

/// What `urlopen` is given when its type is only known at run time
/// (`first` is the attribute of a `Request` that Python touches first)
pub fn request_of(asked: &Value, first: &str) -> Res<Request> {
    match asked {
        Value::Str(url) => Request::new(url, Value::None, &Value::Dict(Dict::new(Vec::new())), None),
        Value::Obj(_) => Request::from_value(asked),
        other => Err(no_attribute(&other.type_name(), first)),
    }
}

fn open(way: &Way, request: &Request, data: Value, limit: Option<f64>) -> Res<Response> {
    if !matches!(data, Value::None) {
        request.set_data(data);
    }
    let scheme = request.scheme();
    match &*scheme {
        "http" | "https" => {}
        "file" | "ftp" | "data" => cannot(&format!("opening a {scheme}: address", scheme = &*scheme)),
        _ => {}
    }
    let web = matches!(&*scheme, "http" | "https");
    if web {
        prepare(way, request)?;
    }
    if let Some((_, proxy)) = way.proxies.iter().find(|(name, _)| *name == *scheme) {
        if through_proxy(request, proxy, &scheme)? {
            return open(way, request, Value::None, limit);
        }
    }
    if !web {
        return Err(url_error(Value::Str(st(&format!("unknown url type: {}", &*scheme)))));
    }
    let answer = send(request, &scheme, limit)?;
    if way.plainly || (200..300).contains(&answer.status()) {
        return Ok(answer);
    }
    redirected(way, request, answer, limit)
}

/// The headers every request gets
fn prepare(way: &Way, request: &Request) -> Res<()> {
    let host = request.host().filter(|host| !host.is_empty()).ok_or_else(|| url_error(Value::Str(st("no host given"))))?;
    let once = |name: &str, value: &str| request.add_unredirected_header(&st(name), Value::Str(st(value)));
    match request.data() {
        Value::None => {}
        Value::Bytes(data) => {
            if !way.plainly && !request.has_header(&st("Content-type")) {
                once("Content-type", "application/x-www-form-urlencoded");
            }
            if !request.has_header(&st("Content-length")) && !request.has_header(&st("Transfer-encoding")) {
                once("Content-length", &data.len().to_string());
            }
        }
        _ => {
            let text = "POST data should be bytes, an iterable of bytes, or a file object. It cannot be of type str.";
            return Err(wrong("TypeError", text));
        }
    }
    if !request.has_header(&st("Host")) {
        let selector = request.selector();
        let asked = if selector == request.full_url() { urls::scheme_of(&selector).and_then(|(_, rest)| urls::host_of(rest).0) } else { Some(&*host) };
        once("Host", asked.unwrap_or_default());
    }
    for (name, value) in &way.says {
        let name = name.capitalize();
        if !request.has_header(&name) {
            request.add_unredirected_header(&name, Value::Str(value.clone()));
        }
    }
    Ok(())
}

/// Point the request at the proxy. True where it has to be opened anew, as the
/// proxy is asked in another way
fn through_proxy(request: &Request, proxy: &str, scheme: &str) -> Res<bool> {
    let (mut kind, mut authority) = (None, proxy);
    let Some((name, rest)) = urls::scheme_of(proxy) else {
        cannot("a proxy given without a port or a type");
    };
    if rest.starts_with('/') {
        let Some(after) = rest.strip_prefix("//") else {
            return Err(wrong("ValueError", &format!("proxy URL with no authority: {}", str_repr(proxy))));
        };
        let from = after.find('@').unwrap_or(0);
        authority = after[from..].find('/').map_or(after, |end| &after[..from + end]);
        kind = Some(name);
    }
    let (user, place) = authority.rsplit_once('@').map_or((None, authority), |(user, place)| (Some(user), place));
    let kind = kind.unwrap_or_else(|| scheme.to_string());
    if request.host().is_some_and(|host| !host.is_empty() && goes_direct(&host)) {
        return Ok(false);
    }
    if let Some((user, word)) = user.and_then(|user| user.split_once(':')).filter(|(user, word)| !user.is_empty() && !word.is_empty()) {
        let both = format!("{}:{}", &*urls::unquote(&st(user), false)?, &*urls::unquote(&st(word), false)?);
        let coded = latin(&codecs::b64encode(&Bytes::from(both.into_bytes()), None)?);
        request.add_header(&st("Proxy-authorization"), Value::Str(st(&format!("Basic {coded}"))));
    }
    let place = urls::unquote(&st(place), false)?.to_string();
    let whole = request.full_url().to_string();
    let mut asked = request.0 .0.borrow_mut();
    if asked.scheme == "https" && asked.tunnel.is_none() {
        asked.tunnel = asked.host.take();
    } else {
        asked.scheme = kind.clone();
        asked.selector = whole;
    }
    asked.host = Some(place);
    Ok(kind != scheme && scheme != "https")
}

/// The host and port of `host:port`
fn host_and_port(host: &str, usual: i64) -> Res<(String, i64)> {
    let (colon, bracket) = (host.rfind(':'), host.rfind(']'));
    let (mut name, mut port) = (host, usual);
    if let Some(at) = colon.filter(|at| bracket.is_none_or(|end| *at > end)) {
        name = &host[..at];
        if !host[at + 1..].is_empty() {
            let bad = |error: Exc| if error.is("OverflowError") { cannot("a port with that many digits") } else { wrong("http.client.InvalidURL", &format!("nonnumeric port: '{}'", &host[at + 1..])) };
            port = int_from_str(&st(&host[at + 1..]), 10).map_err(bad)?;
        }
    }
    let name = name.strip_prefix('[').and_then(|name| name.strip_suffix(']')).unwrap_or(name);
    Ok((name.to_string(), port))
}

fn check_plain(text: &str) -> Res<()> {
    match text.chars().find(|c| *c <= ' ' || *c == '\x7f') {
        Some(c) => {
            let text = format!("URL can't contain control characters. {} (found at least {})", str_repr(text), str_repr(&c.to_string()));
            Err(wrong("http.client.InvalidURL", &text))
        }
        None => Ok(()),
    }
}

fn header_line(name: &Str, value: &Value) -> Res<Vec<u8>> {
    let mut line = name.encode("ascii", "strict")?.to_vec();
    let first = line.first().is_some_and(|c| !matches!(c, b':' | b' ' | b'\t'..=b'\r'));
    if !first || line.iter().any(|c| matches!(c, b':' | b'\r' | b'\n')) {
        return Err(wrong("ValueError", &format!("Invalid header name {}", bytes_repr(&line))));
    }
    let value = match value {
        Value::Str(text) => text.encode("latin-1", "strict")?.to_vec(),
        Value::Bytes(data) => data.to_vec(),
        Value::Int(_) | Value::Bool(_) => value.py_str().into_bytes(),
        other => return Err(wrong("TypeError", &format!("expected string or bytes-like object, got '{}'", other.type_name()))),
    };
    let after = |i: usize| value.get(i + 1).copied();
    let breaks = |(i, c): (usize, &u8)| match c {
        b'\n' => !matches!(after(i), Some(b' ' | b'\t')),
        b'\r' => !matches!(after(i), Some(b' ' | b'\t' | b'\n')),
        _ => false,
    };
    if value.iter().enumerate().any(breaks) {
        return Err(wrong("ValueError", &format!("Invalid header value {}", bytes_repr(&value))));
    }
    line.extend_from_slice(b": ");
    line.extend_from_slice(&value);
    line.extend_from_slice(b"\r\n");
    Ok(line)
}

/// Everything before the body of a request
fn head_of(request: &Request, method: &Str, headers: &Dict<Str, Value>) -> Res<Vec<u8>> {
    if let Some(c) = method.chars().find(|c| *c < ' ') {
        let text = format!("method can't contain control characters. {} (found at least {})", str_repr(method), str_repr(&c.to_string()));
        return Err(wrong("ValueError", &text));
    }
    let selector = request.selector();
    let selector = if selector.is_empty() { "/" } else { &*selector };
    check_plain(selector)?;
    let mut out = st(&format!("{} {selector} HTTP/1.1", &**method)).encode("ascii", "strict")?.to_vec();
    out.extend_from_slice(b"\r\n");
    let given = |name: &str| headers.iter().any(|have| &*have.lower() == name);
    if !given("accept-encoding") {
        out.extend_from_slice(b"Accept-Encoding: identity\r\n");
    }
    let bodied = matches!(&*method.upper(), "PATCH" | "POST" | "PUT");
    if matches!(request.data(), Value::None) && bodied && !given("content-length") && !given("transfer-encoding") {
        out.extend_from_slice(b"Content-Length: 0\r\n");
    }
    for (name, value) in headers.items() {
        out.extend(header_line(&name, &value)?);
    }
    out.extend_from_slice(b"\r\n");
    Ok(out)
}

/// Ask a proxy for a connection to the server itself
fn tunnel(stream: TcpStream, host: &str, port: i64, login: Option<(Str, Value)>) -> Res<TcpStream> {
    check_host(host)?;
    let place = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
    let mut out = format!("CONNECT {place}:{port} HTTP/1.1\r\n").into_bytes();
    if host.contains(['\r', '\n']) {
        cannot("a host name with a line break in it");
    }
    if let Some((name, value)) = login {
        let line = st(&format!("{}: {}", &*name, value.py_str()));
        if line.contains(['\r', '\n']) {
            // Python sends it, and with it whatever lines it is made of
            cannot("a login for a proxy with a line break in it");
        }
        out.extend_from_slice(&line.encode("latin-1", "strict")?);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("Host: {host}:{port}\r\n\r\n").as_bytes());
    let mut reader = Reader::new(Stream::Plain(stream));
    reader.stream.send(&out)?;
    let (_, status, words) = reader.status()?;
    reader.header_lines()?;
    if status != 200 {
        return Err(wrong("OSError", &format!("Tunnel connection failed: {status} {words}")));
    }
    match reader.stream {
        Stream::Plain(stream) if reader.at == reader.held.len() => Ok(stream),
        _ => cannot("a proxy that says more than it was asked"),
    }
}

/// `do_open`: send the request and read the head of the answer
fn send(request: &Request, scheme: &str, limit: Option<f64>) -> Res<Response> {
    let host = request.host().filter(|host| !host.is_empty()).ok_or_else(|| url_error(Value::Str(st("no host given"))))?;
    let secure = scheme == "https";
    let (host, port) = host_and_port(&host, if secure { 443 } else { 80 })?;
    check_plain(&host)?;
    let all = Dict::new(request.0 .0.borrow().once.clone());
    for (name, value) in request.named_headers()? {
        if !all.has(&name) {
            all.put(name, value);
        }
    }
    all.put(st("Connection"), Value::Str(st("close")));
    let headers = Dict::collect(all.items().map(|(name, value)| (name.title(), value)));
    let mut through = None;
    if let Some(wanted) = request.0 .0.borrow().tunnel.as_deref().filter(|wanted| !wanted.is_empty()) {
        let login = st("Proxy-Authorization");
        let value = headers.get(&login);
        if value.is_some() {
            headers.delete(&login)?;
        }
        through = Some((host_and_port(wanted, 443)?, value.map(|value| (login, value))));
    }
    let method = request.get_method();
    let head = head_of(request, &method, &headers)?;
    let mut go = || -> Res<Stream> {
        let mut stream = connect(&host, port, limit)?;
        let mut name = host.clone();
        if let Some(((to, at), login)) = through.take() {
            stream = tunnel(stream, &to, at, login)?;
            name = to;
        }
        let mut stream = if secure { Stream::Secure(tls::Secure::new(stream, &name)?) } else { Stream::Plain(stream) };
        stream.send(&head)?;
        if let Value::Bytes(data) = request.data() {
            if request.has_header(&st("Transfer-encoding")) && !headers.iter().any(|have| &*have.lower() == "content-length") {
                let mut pieces = Vec::new();
                if !data.is_empty() {
                    pieces.extend(format!("{:X}\r\n", data.len()).into_bytes());
                    pieces.extend_from_slice(&data);
                    pieces.extend_from_slice(b"\r\n");
                }
                pieces.extend_from_slice(b"0\r\n\r\n");
                stream.send(&pieces)?;
            } else {
                stream.send(&data)?;
            }
        }
        Ok(stream)
    };
    let stream = go().map_err(wrapped)?;
    Response::begin(Reader::new(stream), &method, &request.full_url())
}

/// Go where an answer points, or raise it as the error it is
fn redirected(way: &Way, request: &Request, answer: Response, limit: Option<f64>) -> Res<Response> {
    const PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
    let (code, words, url) = (answer.status(), answer.reason(), request.full_url());
    let place = answer.0.headers.get("location").or_else(|| answer.0.headers.get("uri"));
    let Some(place) = place.filter(|_| matches!(code, 301..=303 | 307 | 308)) else { return Err(http_error(&url, &words, answer)) };
    let parts = urls::urlparse(&place, &st(""), true)?;
    if !matches!(&*parts.scheme(), "http" | "https" | "ftp" | "") {
        let text = format!("{} - Redirection to url '{}' is not allowed", &*words, &*place);
        return Err(http_error(&place, &text, answer));
    }
    let parts = if parts.path().is_empty() && !parts.netloc().is_empty() { parts.replace(vec![("path", st("/"))])? } else { parts };
    let place = parts.geturl().encode("latin-1", "strict")?;
    let place = urls::urljoin(&url, &st(&urls::quote_bytes(&place, PUNCTUATION)), true)?;
    let method = request.get_method();
    if !(matches!(&*method, "GET" | "HEAD") || code <= 303 && &*method == "POST") {
        return Err(http_error(&url, &words, answer));
    }
    let kept = request.named_headers()?.into_iter().filter(|(name, _)| !matches!(&*name.lower(), "content-length" | "content-type"));
    let kept = Dict::collect(kept.map(|(name, value)| (Value::Str(name), value)));
    let next = Request::new(&st(&place.replace(' ', "%20")), Value::None, &Value::Dict(kept), None)?;
    let known = request.0 .0.borrow().visited.clone();
    let fresh = known.is_none();
    let visited = known.unwrap_or_default();
    let times = visited.borrow().iter().find(|(have, _)| *have == *place).map_or(0, |(_, times)| *times);
    if !fresh && (times >= 4 || visited.borrow().len() >= 10) {
        let text = "The HTTP server returned a redirect error that would lead to an infinite loop.\nThe last 30x error message was:\n";
        return Err(http_error(&url, &format!("{text}{}", &*words), answer));
    }
    visited.borrow_mut().retain(|(have, _)| *have != *place);
    visited.borrow_mut().push((place.to_string(), times + 1));
    request.0 .0.borrow_mut().visited = Some(visited.clone());
    next.0 .0.borrow_mut().visited = Some(visited);
    answer.read(None)?;
    answer.close();
    open(way, &next, Value::None, limit)
}
