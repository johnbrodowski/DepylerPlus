// `json`
use super::*;

fn quote(text: &str, ascii: bool, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            c if (c as u32) < 32 || (ascii && !matches!(c, ' '..='~')) => {
                let mut units = [0u16; 2];
                c.encode_utf16(&mut units).iter().for_each(|u| out.push_str(&format!("\\u{u:04x}")));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `default=`: what is written in place of a value JSON has no form for
type Default<'a> = Option<&'a mut dyn FnMut(Value) -> Res<Value>>;

struct Writer<'a> {
    default: RefCell<Default<'a>>,
    indent: Option<String>,
    sort: bool,
    ascii: bool,
    /// Whether `NaN` and the infinities may be written, which JSON itself has no form for
    nan: bool,
    item_sep: String,
    key_sep: String,
}

impl Writer<'_> {
    fn out_of_range(&self, f: f64) -> Exc {
        Exc::new("ValueError", &format!("Out of range float values are not JSON compliant: {}", float_repr(f)))
    }
    fn line(&self, depth: usize, out: &mut String) {
        if let Some(indent) = &self.indent {
            out.push('\n');
            out.push_str(&indent.repeat(depth));
        }
    }
    fn block(&self, marks: [char; 2], depth: usize, count: usize, out: &mut String, mut each: impl FnMut(usize, &mut String) -> Res<()>) -> Res<()> {
        out.push(marks[0]);
        for i in 0..count {
            if i > 0 {
                out.push_str(&self.item_sep);
            }
            self.line(depth + 1, out);
            each(i, out)?;
        }
        if count > 0 {
            self.line(depth, out);
        }
        out.push(marks[1]);
        Ok(())
    }
    fn value(&self, value: &Value, depth: usize, out: &mut String) -> Res<()> {
        if let Some(plain) = value.plain().or_else(|| value.named_tuple()) {
            return self.value(&plain, depth, out);
        }
        match value {
            Value::None => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(i) => out.push_str(&i.to_string()),
            Value::Float(f) if !self.nan && !f.is_finite() => return Err(self.out_of_range(*f)),
            Value::Float(f) if f.is_nan() => out.push_str("NaN"),
            Value::Float(f) if f.is_infinite() => out.push_str(if *f > 0.0 { "Infinity" } else { "-Infinity" }),
            Value::Float(f) => out.push_str(&float_repr(*f)),
            Value::Str(text) => quote(text, self.ascii, out),
            Value::List(_) | Value::Tuple(_) => {
                let items: Vec<Value> = value.iter()?.collect();
                self.block(['[', ']'], depth, items.len(), out, |i, out| self.value(&items[i], depth + 1, out))?;
            }
            Value::Dict(dict) => {
                let mut items: Vec<(Value, Value)> = dict.items().collect();
                if self.sort {
                    items = sorted_by(items.into_iter(), |(k, _)| Ok(k), false)?.to_vec();
                }
                self.block(['{', '}'], depth, items.len(), out, |i, out| {
                    let plain = items[i].0.plain();
                    let key = match plain.as_ref().unwrap_or(&items[i].0) {
                        Value::Str(text) => text.to_string(),
                        Value::Bool(_) | Value::None | Value::Int(_) | Value::Float(_) => {
                            let mut text = String::new();
                            self.value(&items[i].0, 0, &mut text)?;
                            text
                        }
                        other => {
                            let text = format!("keys must be str, int, float, bool or None, not {}", other.type_name());
                            return Err(Exc::new("TypeError", &text));
                        }
                    };
                    quote(&key, self.ascii, out);
                    out.push_str(&self.key_sep);
                    self.value(&items[i].1, depth + 1, out)
                })?;
            }
            other => {
                let made = self.default.borrow_mut().as_mut().map(|make| make(other.clone())).transpose()?;
                if let Some(made) = made {
                    if made.same(other) {
                        return Err(Exc::new("ValueError", "Circular reference detected"));
                    }
                    return self.value(&made, depth, out);
                }
                let name = other.type_name();
                let text = format!("Object of type {} is not JSON serializable", name.trim_start_matches("collections.").trim_start_matches("sqlite3."));
                return Err(Exc::new("TypeError", &text));
            }
        }
        Ok(())
    }
}

pub fn dumps(value: &Value, indent: Option<i64>, sort: bool, ascii: bool, nan: bool, separators: Option<(Str, Str)>, default: Default) -> Res<Str> {
    let usual = if indent.is_some() { "," } else { ", " };
    let (item_sep, key_sep) = separators.map_or((usual.to_string(), ": ".to_string()), |(item, key)| (item.to_string(), key.to_string()));
    let indent = indent.map(|n| " ".repeat(n.max(0) as usize));
    let mut out = String::new();
    Writer { default: RefCell::new(default), indent, sort, ascii, nan, item_sep, key_sep }.value(value, 0, &mut out)?;
    Ok(Str::from(out))
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn fail<T>(&self, what: &str, at: usize) -> Res<T> {
        let before = &self.text[..at];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        let pos = before.chars().count();
        Err(Exc::new("JSONDecodeError", &format!("{what}: line {line} column {col} (char {pos})")))
    }
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }
    fn word(&mut self, word: &str, value: Value) -> Option<Value> {
        self.text[self.at..].starts_with(word).then(|| {
            self.at += word.len();
            value
        })
    }
    fn value(&mut self) -> Res<Value> {
        self.space();
        match self.peek() {
            Some(b'"') => self.string().map(Value::Str),
            Some(b'[') => self.list(),
            Some(b'{') => self.dict(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => {
                let found = self
                    .word("null", Value::None)
                    .or_else(|| self.word("true", Value::Bool(true)))
                    .or_else(|| self.word("false", Value::Bool(false)))
                    .or_else(|| self.word("NaN", Value::Float(f64::NAN)))
                    .or_else(|| self.word("Infinity", Value::Float(f64::INFINITY)));
                found.map_or_else(|| self.fail("Expecting value", self.at), Ok)
            }
        }
    }
    fn number(&mut self) -> Res<Value> {
        let start = self.at;
        if let Some(v) = self.word("-Infinity", Value::Float(f64::NEG_INFINITY)) {
            return Ok(v);
        }
        let bytes = self.text.as_bytes();
        let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
        let first = start + usize::from(self.peek() == Some(b'-'));
        let whole = digits(first);
        if whole == 0 {
            return self.fail("Expecting value", start);
        }
        // nothing may follow a 0 at the start; what does is not of this number
        let mut end = if bytes[first] == b'0' { first + 1 } else { first + whole };
        let mut exact = true;
        if bytes.get(end) == Some(&b'.') && digits(end + 1) > 0 {
            (end, exact) = (end + 1 + digits(end + 1), false);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let power = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            if digits(power) > 0 {
                (end, exact) = (power + digits(power), false);
            }
        }
        self.at = end;
        let text = &self.text[start..end];
        if !exact {
            return text.parse().map(Value::Float).or_else(|_| self.fail("Expecting value", start));
        }
        text.parse().map(Value::Int).map_err(|_| Exc::new("OverflowError", "whole number too large for the converted program"))
    }
    fn unit(&mut self) -> Res<u32> {
        // something must follow the four digits, and a sign is not one
        let digits = self.text.get(self.at..self.at + 4).filter(|d| self.at + 4 < self.text.len() && d.bytes().all(|b| b.is_ascii_hexdigit()));
        let unit = digits.and_then(|d| u32::from_str_radix(d, 16).ok());
        self.at += 4;
        unit.map_or_else(|| self.fail("Invalid \\uXXXX escape", self.at - 5), Ok)
    }
    fn string(&mut self) -> Res<Str> {
        let start = self.at;
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.at..].chars().next() else {
                return self.fail("Unterminated string starting at", start);
            };
            self.at += c.len_utf8();
            match c {
                '"' => return Ok(Str::from(out)),
                '\\' => {
                    let Some(esc) = self.peek() else { return self.fail("Unterminated string starting at", start) };
                    self.at += 1;
                    match esc {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'u' => {
                            let mut code = self.unit()?;
                            if (0xD800..0xDC00).contains(&code) && self.text[self.at..].starts_with("\\u") {
                                let single = self.at;
                                self.at += 2;
                                match self.unit()? {
                                    low @ 0xDC00..=0xDFFF => code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00),
                                    // not its other half: read on its own next
                                    _ => self.at = single,
                                }
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                        b'"' | b'\\' | b'/' => out.push(esc as char),
                        _ => return self.fail("Invalid \\escape", self.at - 2),
                    }
                }
                c if (c as u32) < 32 => return self.fail("Invalid control character at", self.at - 1),
                c => out.push(c),
            }
        }
    }
    fn list(&mut self) -> Res<Value> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Value::List(List::new(items)));
        }
        loop {
            items.push(self.value()?);
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Value::List(List::new(items)));
                }
                _ => return self.fail("Expecting ',' delimiter", self.at),
            }
        }
    }
    fn dict(&mut self) -> Res<Value> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Value::Dict(Dict::new(items)));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return self.fail("Expecting property name enclosed in double quotes", self.at);
            }
            let key = self.string()?;
            self.space();
            if self.peek() != Some(b':') {
                return self.fail("Expecting ':' delimiter", self.at);
            }
            self.at += 1;
            items.push((Value::Str(key), self.value()?));
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Value::Dict(Dict::new(items)));
                }
                _ => return self.fail("Expecting ',' delimiter", self.at),
            }
        }
    }
}

pub fn dump(value: &Value, file: &super::files::File, indent: Option<i64>, sort: bool, ascii: bool, nan: bool, separators: Option<(Str, Str)>, default: Default) -> Res<()> {
    file.write(&dumps(value, indent, sort, ascii, nan, separators, default)?).map(|_| ())
}

pub fn load(file: &super::files::File) -> Res<Value> {
    if !file.is_binary() {
        return loads(&file.read(None)?);
    }
    loads_bytes(&file.read_data(None)?)
}

/// JSON in bytes, which says by its first bytes how the text is written, as
/// `json.detect_encoding` reads them
pub fn loads_bytes(data: &Bytes) -> Res<Value> {
    let b = &data[..];
    let zero = |i: usize| b[i] == 0;
    let (skip, unit, big) = if b.starts_with(&[0, 0, 0xfe, 0xff]) {
        (4, 4, true)
    } else if b.starts_with(&[0xff, 0xfe, 0, 0]) {
        (4, 4, false)
    } else if b.starts_with(&[0xfe, 0xff]) {
        (2, 2, true)
    } else if b.starts_with(&[0xff, 0xfe]) {
        (2, 2, false)
    } else if b.starts_with(&[0xef, 0xbb, 0xbf]) {
        (3, 1, false)
    } else if b.len() >= 4 && zero(0) {
        (0, if zero(1) { 4 } else { 2 }, true)
    } else if b.len() >= 4 && zero(1) {
        (0, if zero(2) && zero(3) { 4 } else { 2 }, false)
    } else if b.len() == 2 && (zero(0) || zero(1)) {
        (0, 2, zero(0))
    } else {
        (0, 1, false)
    };
    if unit == 1 {
        return loads(&Bytes::from(&b[skip..]).decode("utf-8", "strict")?);
    }
    let number = |part: &[u8]| {
        let add = |n: u32, byte: &u8| n << 8 | u32::from(*byte);
        if big { part.iter().fold(0, add) } else { part.iter().rev().fold(0, add) }
    };
    let rest = &b[skip..];
    let units: Vec<u32> = rest.chunks_exact(unit).map(number).collect();
    let text: Option<String> = if unit == 4 {
        units.iter().map(|n| char::from_u32(*n)).collect()
    } else {
        char::decode_utf16(units.iter().map(|n| *n as u16)).map(|c| c.ok()).collect()
    };
    match text {
        Some(text) if rest.len() % unit == 0 => loads(&Str::from(text)),
        _ => cannot("JSON in damaged utf-16 or utf-32"),
    }
}

/// `json.loads` of a value whose type is only known at run time
pub fn loads_value(value: &Value) -> Res<Value> {
    match value {
        Value::Str(text) => loads(text),
        Value::Bytes(data) => loads_bytes(data),
        other => match ByteArray::from_value(other) {
            Ok(data) => loads_bytes(&data.bytes()),
            Err(_) => {
                let text = format!("the JSON object must be str, bytes or bytearray, not {}", other.type_name());
                Err(Exc::new("TypeError", &text))
            }
        },
    }
}

pub fn loads(text: &Str) -> Res<Value> {
    let mut reader = Reader { text, at: 0 };
    if text.starts_with('\u{feff}') {
        return reader.fail("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0);
    }
    let value = reader.value()?;
    reader.space();
    if reader.at < text.len() {
        return reader.fail("Extra data", reader.at);
    }
    Ok(value)
}
