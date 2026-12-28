// ---------------------------------------------------------------- bytes ----

/// Python's `bytes`. It never changes once made, so copies share the storage
#[derive(Clone)]
pub enum Bytes {
    Lit(&'static [u8]),
    Heap(Rc<Vec<u8>>),
}

/// A bytes literal
pub const fn b(data: &'static [u8]) -> Bytes {
    Bytes::Lit(data)
}

impl From<Vec<u8>> for Bytes {
    fn from(data: Vec<u8>) -> Bytes {
        Bytes::Heap(Rc::new(data))
    }
}

impl From<&[u8]> for Bytes {
    fn from(data: &[u8]) -> Bytes {
        Bytes::from(data.to_vec())
    }
}

impl std::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Bytes::Lit(data) => data,
            Bytes::Heap(data) => data,
        }
    }
}

/// Stop where Python would do something the converted program cannot
pub fn cannot(what: &str) -> ! {
    flush();
    eprintln!("The converted program does not support {what}.");
    std::process::exit(101)
}

/// What Python counts as white space in bytes
fn byte_space(c: u8) -> bool {
    c == b' ' || (9..=13).contains(&c)
}

fn find_in(data: &[u8], part: &[u8]) -> Option<usize> {
    if part.is_empty() { Some(0) } else { data.windows(part.len()).position(|w| w == part) }
}

fn rfind_in(data: &[u8], part: &[u8]) -> Option<usize> {
    if part.is_empty() { Some(data.len()) } else { data.windows(part.len()).rposition(|w| w == part) }
}

/// What `find` and `in` look for when given a number: that one byte
pub fn byte_needle(value: i64) -> Res<Bytes> {
    let byte = u8::try_from(value).map_err(|_| Exc::new("ValueError", "byte must be in range(0, 256)"))?;
    Ok(Bytes::from(vec![byte]))
}

/// The same when the type is only known at run time
pub fn needle(value: &Value) -> Res<Bytes> {
    match (value, value.whole()) {
        (Value::Bytes(part), _) => Ok(part.clone()),
        (_, Some(n)) => byte_needle(n),
        _ => {
            let text = format!("argument should be integer or bytes-like object, not '{}'", value.type_name());
            Err(Exc::new("TypeError", &text))
        }
    }
}

/// What `startswith` and `endswith` accept: one prefix or a tuple of them
pub fn affixes(value: &Value, name: &str) -> Res<Vec<Bytes>> {
    match value {
        Value::Bytes(part) => Ok(vec![part.clone()]),
        Value::Tuple(parts) => parts.0.iter().map(Bytes::from_value).collect(),
        other => {
            let text = format!("{name} first arg must be bytes or a tuple of bytes, not {}", other.type_name());
            Err(Exc::new("TypeError", &text))
        }
    }
}

impl Bytes {
    pub fn length(&self) -> i64 {
        self.len() as i64
    }
    pub fn at(&self, i: i64) -> Res<i64> {
        let i = index_in(i, self.len()).ok_or_else(|| Exc::new("IndexError", "index out of range"))?;
        Ok(self[i] as i64)
    }
    pub fn slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Res<Bytes> {
        if step.unwrap_or(1) == 1 {
            let (a, b) = slice_range(start, stop, self.len());
            return Ok(Bytes::from(&self[a..b.max(a)]));
        }
        let picked = slice_indexes(start, stop, step, self.len())?;
        Ok(Bytes::from(picked.into_iter().map(|i| self[i]).collect::<Vec<u8>>()))
    }
    pub fn iter(&self) -> std::vec::IntoIter<i64> {
        self[..].iter().map(|c| *c as i64).collect::<Vec<i64>>().into_iter()
    }
    pub fn add(&self, other: &Bytes) -> Bytes {
        Bytes::from([&self[..], &other[..]].concat())
    }
    /// `self += other`, reusing the buffer when nobody else holds it
    pub fn push(&mut self, other: &Bytes) {
        if let Bytes::Heap(data) = self {
            if let Some(data) = Rc::get_mut(data) {
                data.extend_from_slice(other);
                return;
            }
        }
        *self = self.add(other);
    }
    pub fn times(&self, n: i64) -> Bytes {
        Bytes::from(self.repeat(n.max(0) as usize))
    }
    pub fn has(&self, part: &Bytes) -> bool {
        find_in(self, part).is_some()
    }

    /// The part a method looks at, and where it starts; None when Python finds nothing there
    fn window(&self, start: Option<i64>, stop: Option<i64>) -> Option<(usize, &[u8])> {
        let n = self.len();
        let asked = start.map_or(0, |i| if i < 0 { (i + n as i64).max(0) } else { i });
        let (a, b) = slice_range(start, stop, n);
        (asked <= b as i64).then(|| (a, &self[a..b]))
    }
    /// `find` and `rfind`
    pub fn position(&self, part: &Bytes, start: Option<i64>, stop: Option<i64>, last: bool) -> i64 {
        let Some((a, view)) = self.window(start, stop) else { return -1 };
        let hit = if last { rfind_in(view, part) } else { find_in(view, part) };
        hit.map_or(-1, |i| (a + i) as i64)
    }
    /// `index` and `rindex`
    pub fn index_of(&self, part: &Bytes, start: Option<i64>, stop: Option<i64>, last: bool) -> Res<i64> {
        match self.position(part, start, stop, last) {
            -1 => Err(Exc::new("ValueError", "subsection not found")),
            i => Ok(i),
        }
    }
    pub fn count_of(&self, part: &Bytes, start: Option<i64>, stop: Option<i64>) -> i64 {
        let Some((_, mut view)) = self.window(start, stop) else { return 0 };
        if part.is_empty() {
            return view.len() as i64 + 1;
        }
        let mut count = 0;
        while let Some(i) = find_in(view, part) {
            count += 1;
            view = &view[i + part.len()..];
        }
        count
    }
    /// `startswith` and `endswith`
    pub fn affixed(&self, parts: &[Bytes], start: Option<i64>, stop: Option<i64>, end: bool) -> bool {
        let Some((_, view)) = self.window(start, stop) else { return false };
        parts.iter().any(|p| if end { view.ends_with(p) } else { view.starts_with(p) })
    }

    pub fn lower(&self) -> Bytes {
        Bytes::from(self.to_ascii_lowercase())
    }
    pub fn upper(&self) -> Bytes {
        Bytes::from(self.to_ascii_uppercase())
    }
    pub fn swapcase(&self) -> Bytes {
        let flip = |c: &u8| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() };
        Bytes::from(self[..].iter().map(flip).collect::<Vec<u8>>())
    }
    pub fn capitalize(&self) -> Bytes {
        let mut out = self.to_ascii_lowercase();
        if let Some(first) = out.first_mut() {
            *first = first.to_ascii_uppercase();
        }
        Bytes::from(out)
    }
    pub fn title(&self) -> Bytes {
        let (mut out, mut inside) = (Vec::with_capacity(self.len()), false);
        for c in self[..].iter() {
            out.push(if inside { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() });
            inside = c.is_ascii_alphabetic();
        }
        Bytes::from(out)
    }

    pub fn strip(&self, chars: Option<&Bytes>) -> Bytes {
        self.lstrip(chars).rstrip(chars)
    }
    pub fn lstrip(&self, chars: Option<&Bytes>) -> Bytes {
        let cut = |c: &u8| chars.map_or_else(|| byte_space(*c), |set| set[..].contains(c));
        let start = self[..].iter().position(|c| !cut(c)).unwrap_or(self.len());
        Bytes::from(&self[start..])
    }
    pub fn rstrip(&self, chars: Option<&Bytes>) -> Bytes {
        let cut = |c: &u8| chars.map_or_else(|| byte_space(*c), |set| set[..].contains(c));
        let end = self[..].iter().rposition(|c| !cut(c)).map_or(0, |i| i + 1);
        Bytes::from(&self[..end])
    }
    pub fn removeprefix(&self, part: &Bytes) -> Bytes {
        self.strip_prefix(&part[..]).map_or(self.clone(), Bytes::from)
    }
    pub fn removesuffix(&self, part: &Bytes) -> Bytes {
        self.strip_suffix(&part[..]).map_or(self.clone(), Bytes::from)
    }

    pub fn split(&self, sep: Option<&Bytes>, limit: i64) -> Res<List<Bytes>> {
        let limit = if limit < 0 { usize::MAX } else { limit as usize };
        let (mut out, mut rest) = (Vec::new(), &self[..]);
        let Some(sep) = sep else {
            let skip = |data: &[u8]| data.iter().position(|c| !byte_space(*c)).unwrap_or(data.len());
            rest = &rest[skip(rest)..];
            while !rest.is_empty() {
                if out.len() == limit {
                    out.push(Bytes::from(rest));
                    break;
                }
                let end = rest.iter().position(|c| byte_space(*c)).unwrap_or(rest.len());
                out.push(Bytes::from(&rest[..end]));
                rest = &rest[end..];
                rest = &rest[skip(rest)..];
            }
            return Ok(List::new(out));
        };
        if sep.is_empty() {
            return Err(Exc::new("ValueError", "empty separator"));
        }
        while out.len() < limit {
            let Some(i) = find_in(rest, sep) else { break };
            out.push(Bytes::from(&rest[..i]));
            rest = &rest[i + sep.len()..];
        }
        out.push(Bytes::from(rest));
        Ok(List::new(out))
    }
    pub fn rsplit(&self, sep: Option<&Bytes>, limit: i64) -> Res<List<Bytes>> {
        if limit < 0 {
            return self.split(sep, -1);
        }
        let limit = limit as usize;
        let (mut out, mut rest) = (Vec::new(), &self[..]);
        if let Some(sep) = sep {
            if sep.is_empty() {
                return Err(Exc::new("ValueError", "empty separator"));
            }
            while out.len() < limit {
                let Some(i) = rfind_in(rest, sep) else { break };
                out.push(Bytes::from(&rest[i + sep.len()..]));
                rest = &rest[..i];
            }
            out.push(Bytes::from(rest));
        } else {
            let trimmed = |data: &[u8]| data.iter().rposition(|c| !byte_space(*c)).map_or(0, |i| i + 1);
            rest = &rest[..trimmed(rest)];
            while !rest.is_empty() {
                if out.len() == limit {
                    out.push(Bytes::from(rest));
                    break;
                }
                let start = rest.iter().rposition(|c| byte_space(*c)).map_or(0, |i| i + 1);
                out.push(Bytes::from(&rest[start..]));
                rest = &rest[..start];
                rest = &rest[..trimmed(rest)];
            }
        }
        out.reverse();
        Ok(List::new(out))
    }
    pub fn splitlines(&self, keep: bool) -> List<Bytes> {
        let (mut out, mut rest) = (Vec::new(), &self[..]);
        while !rest.is_empty() {
            let (end, skip) = match rest.iter().position(|c| matches!(c, b'\n' | b'\r')) {
                None => (rest.len(), 0),
                Some(i) if rest[i..].starts_with(b"\r\n") => (i, 2),
                Some(i) => (i, 1),
            };
            out.push(Bytes::from(&rest[..if keep { end + skip } else { end }]));
            rest = &rest[end + skip..];
        }
        List::new(out)
    }
    pub fn partition(&self, sep: &Bytes, last: bool) -> Res<(Bytes, Bytes, Bytes)> {
        if sep.is_empty() {
            return Err(Exc::new("ValueError", "empty separator"));
        }
        let hit = if last { rfind_in(self, sep) } else { find_in(self, sep) };
        Ok(match hit {
            Some(i) => (Bytes::from(&self[..i]), sep.clone(), Bytes::from(&self[i + sep.len()..])),
            None if last => (b(b""), b(b""), self.clone()),
            None => (self.clone(), b(b""), b(b"")),
        })
    }
    pub fn join(&self, parts: impl Iterator<Item = Bytes>) -> Bytes {
        let mut out = Vec::new();
        for (i, part) in parts.enumerate() {
            if i > 0 {
                out.extend_from_slice(self);
            }
            out.extend_from_slice(&part);
        }
        Bytes::from(out)
    }
    /// `replace`
    pub fn swap(&self, old: &Bytes, new: &Bytes, limit: i64) -> Bytes {
        let limit = if limit < 0 { usize::MAX } else { limit as usize };
        let (mut out, mut rest, mut done) = (Vec::new(), &self[..], 0);
        while done < limit {
            // an empty `old` sits before every byte and once at the end
            let Some(i) = (if old.is_empty() { Some(usize::from(done > 0)) } else { find_in(rest, old) }) else { break };
            if i > rest.len() {
                break;
            }
            out.extend_from_slice(&rest[..i]);
            out.extend_from_slice(new);
            rest = &rest[i + old.len()..];
            done += 1;
        }
        out.extend_from_slice(rest);
        Bytes::from(out)
    }

    fn all_bytes(&self, test: impl Fn(&u8) -> bool) -> bool {
        !self.is_empty() && self[..].iter().all(test)
    }
    pub fn isdigit(&self) -> bool {
        self.all_bytes(u8::is_ascii_digit)
    }
    pub fn isalpha(&self) -> bool {
        self.all_bytes(u8::is_ascii_alphabetic)
    }
    pub fn isalnum(&self) -> bool {
        self.all_bytes(u8::is_ascii_alphanumeric)
    }
    pub fn isspace(&self) -> bool {
        self.all_bytes(|c| byte_space(*c))
    }
    pub fn isascii(&self) -> bool {
        self[..].is_ascii()
    }
    pub fn isupper(&self) -> bool {
        self[..].iter().any(u8::is_ascii_uppercase) && !self[..].iter().any(u8::is_ascii_lowercase)
    }
    pub fn islower(&self) -> bool {
        self[..].iter().any(u8::is_ascii_lowercase) && !self[..].iter().any(u8::is_ascii_uppercase)
    }
    pub fn istitle(&self) -> bool {
        let (mut inside, mut cased) = (false, false);
        for c in self[..].iter() {
            if (c.is_ascii_uppercase() && inside) || (c.is_ascii_lowercase() && !inside) {
                return false;
            }
            inside = c.is_ascii_alphabetic();
            cased = cased || inside;
        }
        cased
    }

    /// `ljust` (`<`), `rjust` (`>`) and `center` (`^`)
    pub fn padded(&self, width: i64, fill: &Bytes, align: char) -> Res<Bytes> {
        let name = match align {
            '<' => "ljust",
            '>' => "rjust",
            _ => "center",
        };
        let &[fill] = &fill[..] else {
            return Err(Exc::new("TypeError", &format!("{name}() argument 2 must be a byte string of length 1, not bytes")));
        };
        let (n, width) = (self.len(), width.max(0) as usize);
        let gap = width.saturating_sub(n);
        let left = match align {
            '<' => 0,
            '>' => gap,
            _ => gap / 2 + (gap & width & 1),
        };
        let mut out = vec![fill; left];
        out.extend_from_slice(self);
        out.resize(n + gap, fill);
        Ok(Bytes::from(out))
    }
    pub fn zfill(&self, width: i64) -> Bytes {
        let zeros = (width.max(0) as usize).saturating_sub(self.len());
        let sign = usize::from(matches!(self.first(), Some(b'+' | b'-')));
        Bytes::from([&self[..sign], &vec![b'0'; zeros][..], &self[sign..]].concat())
    }
    pub fn expandtabs(&self, size: i64) -> Bytes {
        let (mut out, mut col) = (Vec::new(), 0i64);
        for &c in self[..].iter() {
            match c {
                b'\t' => {
                    if size > 0 {
                        let gap = size - col % size;
                        out.resize(out.len() + gap as usize, b' ');
                        col += gap;
                    }
                }
                b'\n' | b'\r' => {
                    out.push(c);
                    col = 0;
                }
                _ => {
                    out.push(c);
                    col += 1;
                }
            }
        }
        Bytes::from(out)
    }
    pub fn hex(&self, sep: Option<&Str>) -> Res<Str> {
        let sep = match sep {
            Some(sep) if sep.count_chars() != 1 => return Err(Exc::new("ValueError", "sep must be length 1.")),
            Some(sep) => &**sep,
            None => "",
        };
        Ok(Str::from(self[..].iter().map(|c| format!("{c:02x}")).collect::<Vec<String>>().join(sep)))
    }

    pub fn decode(&self, encoding: &str, errors: &str) -> Res<Str> {
        let mut out = String::with_capacity(self.len());
        match codec(encoding)? {
            Codec::Latin1 => out.extend(self[..].iter().map(|c| *c as char)),
            Codec::Ascii => {
                for (i, &c) in self[..].iter().enumerate() {
                    if c.is_ascii() {
                        out.push(c as char);
                    } else {
                        self.bad_byte(&mut out, errors, "ascii", (i, i + 1), "ordinal not in range(128)")?;
                    }
                }
            }
            Codec::Utf8 => {
                let mut at = 0;
                loop {
                    let rest = &self[at..];
                    let Err(e) = std::str::from_utf8(rest) else {
                        out.push_str(&String::from_utf8_lossy(rest));
                        break;
                    };
                    let good = e.valid_up_to();
                    out.push_str(&String::from_utf8_lossy(&rest[..good]));
                    let end = e.error_len().map_or(rest.len(), |n| good + n);
                    let reason = match e.error_len() {
                        None => "unexpected end of data",
                        Some(_) if (0xc2..=0xf4).contains(&rest[good]) => "invalid continuation byte",
                        Some(_) => "invalid start byte",
                    };
                    self.bad_byte(&mut out, errors, "utf-8", (at + good, at + end), reason)?;
                    at += end;
                }
            }
        }
        Ok(Str::from(out))
    }
    fn bad_byte(&self, out: &mut String, errors: &str, encoding: &str, span: (usize, usize), reason: &str) -> Res<()> {
        match errors {
            "strict" => return Err(unicode_error("UnicodeDecodeError", encoding, Value::Bytes(self.clone()), span, reason)),
            "replace" => out.push('\u{fffd}'),
            "ignore" => {}
            other => other_handler(other)?,
        }
        Ok(())
    }
}

/// `bytes.fromhex(text)`
pub fn fromhex(text: &Str) -> Res<Bytes> {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    let digit = |i: usize| {
        let found = chars.get(i).and_then(|c| c.to_digit(16));
        found.ok_or_else(|| Exc::new("ValueError", &format!("non-hexadecimal number found in fromhex() arg at position {i}")))
    };
    while i < chars.len() {
        if chars[i].is_ascii() && byte_space(chars[i] as u8) {
            i += 1;
            continue;
        }
        out.push((digit(i)? * 16 + digit(i + 1)?) as u8);
        i += 2;
    }
    Ok(Bytes::from(out))
}

enum Codec {
    Utf8,
    Ascii,
    Latin1,
}

/// A codec name the way Python looks it up: lower case, and each run of other
/// signs than letters, digits and dots made one underscore
fn codec_key(name: &str) -> String {
    let mut key = String::new();
    let mut gap = false;
    for c in name.chars() {
        if c.is_alphanumeric() || c == '.' {
            if gap && !key.is_empty() {
                key.push('_');
            }
            if c.is_ascii() {
                key.push(c.to_ascii_lowercase());
            }
            gap = false;
        } else {
            gap = true;
        }
    }
    key
}

fn codec(name: &str) -> Res<Codec> {
    let key = codec_key(name);
    Ok(match key.as_str() {
        "utf_8" | "utf8" | "u8" | "utf" | "cp65001" => Codec::Utf8,
        "ascii" | "us_ascii" | "646" => Codec::Ascii,
        "latin_1" | "latin1" | "latin" | "l1" | "iso_8859_1" | "iso8859_1" | "iso8859" | "8859" | "cp819" => Codec::Latin1,
        _ => {
            let other = key.replace('.', "_");
            if PYTHON_CODECS.split_whitespace().any(|known| known == key || known == other) {
                cannot(&format!("the encoding {name:?}"));
            }
            return Err(Exc::new("LookupError", &format!("unknown encoding: {name}")));
        }
    })
}

/// An error handler other than the three here. Python looks one up only when
/// there is something for it to handle
fn other_handler(name: &str) -> Res<()> {
    if matches!(name, "xmlcharrefreplace" | "backslashreplace" | "namereplace" | "surrogateescape" | "surrogatepass") {
        cannot(&format!("the error handler {name:?}"));
    }
    Err(Exc::new("LookupError", &format!("unknown error handler name '{name}'")))
}

/// A Unicode error with the five values Python keeps in it
fn unicode_error(class: &'static str, encoding: &str, object: Value, span: (usize, usize), reason: &str) -> Exc {
    let text = |t: &str| Value::Str(Str::from(t));
    let args = vec![text(encoding), object, Value::Int(span.0 as i64), Value::Int(span.1 as i64), text(reason)];
    Exc::with_args(class, args)
}

/// `str()` of a Unicode error
fn unicode_text(args: &[Value]) -> Option<String> {
    let [Value::Str(encoding), object, Value::Int(start), Value::Int(end), Value::Str(reason)] = args else { return None };
    let one = *end - *start == 1;
    let what = match object {
        Value::Bytes(data) if one => format!("decode byte 0x{:02x} in position {start}", data.get(*start as usize)?),
        Value::Bytes(_) => format!("decode bytes in position {start}-{}", end - 1),
        Value::Str(text) if one => {
            let code = text.chars().nth(*start as usize)? as u32;
            let shown = match code {
                0..=0xff => format!("\\x{code:02x}"),
                0x100..=0xffff => format!("\\u{code:04x}"),
                _ => format!("\\U{code:08x}"),
            };
            format!("encode character '{shown}' in position {start}")
        }
        Value::Str(_) => format!("encode characters in position {start}-{}", end - 1),
        _ => return None,
    };
    Some(format!("'{encoding}' codec can't {what}: {reason}"))
}

impl Str {
    pub fn encode(&self, encoding: &str, errors: &str) -> Res<Bytes> {
        let (name, limit) = match codec(encoding)? {
            Codec::Utf8 => return Ok(Bytes::from(self.as_bytes())),
            Codec::Ascii => ("ascii", 128),
            Codec::Latin1 => ("latin-1", 256),
        };
        let chars: Vec<u32> = self.chars().map(|c| c as u32).collect();
        let (mut out, mut i) = (Vec::with_capacity(chars.len()), 0);
        while i < chars.len() {
            if chars[i] < limit {
                out.push(chars[i] as u8);
                i += 1;
                continue;
            }
            // Python reports a run of characters that do not fit as one error
            let end = chars[i..].iter().position(|c| *c < limit).map_or(chars.len(), |n| i + n);
            match errors {
                "strict" => {
                    let reason = format!("ordinal not in range({limit})");
                    return Err(unicode_error("UnicodeEncodeError", name, Value::Str(self.clone()), (i, end), &reason));
                }
                "replace" => out.resize(out.len() + end - i, b'?'),
                "ignore" => {}
                other => other_handler(other)?,
            }
            i = end;
        }
        Ok(Bytes::from(out))
    }
}

/// The quoted form Python's `repr` gives
pub fn bytes_repr(data: &[u8]) -> String {
    let quote = if data.contains(&b'\'') && !data.contains(&b'"') { b'"' } else { b'\'' };
    let mut out = format!("b{}", quote as char);
    for &c in data {
        match c {
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c as char);
            }
            32..=126 => out.push(c as char),
            c => out.push_str(&format!("\\x{c:02x}")),
        }
    }
    out.push(quote as char);
    out
}

impl Py for Bytes {
    fn repr(&self) -> String {
        bytes_repr(self)
    }
    fn truthy(&self) -> bool {
        !self.is_empty()
    }
    fn py_eq(&self, other: &Bytes) -> bool {
        self[..] == other[..]
    }
    fn py_hash(&self) -> u64 {
        self.chunks(8).fold(mix(2, self.len() as u64), |h, chunk| {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            mix(h, u64::from_le_bytes(word))
        })
    }
    fn py_cmp(&self, other: &Bytes) -> Res<Ordering> {
        Ok(self[..].cmp(&other[..]))
    }
    fn to_value(&self) -> Value {
        Value::Bytes(self.clone())
    }
    fn from_value(value: &Value) -> Res<Bytes> {
        if let Value::Bytes(data) = value { Ok(data.clone()) } else { wrong_type("bytes", value) }
    }
    fn type_name(&self) -> String {
        "bytes".to_string()
    }
}

/// `bytearray`: bytes that can be changed, shared the way Python shares objects
#[derive(Clone)]
pub struct ByteArray(Rc<RefCell<Vec<u8>>>);

fn byte_value(n: i64) -> Res<u8> {
    u8::try_from(n).map_err(|_| Exc::new("ValueError", "byte must be in range(0, 256)"))
}

impl ByteArray {
    pub fn new(data: &Bytes) -> ByteArray {
        ByteArray(Rc::new(RefCell::new(data.to_vec())))
    }
    pub fn bytes(&self) -> Bytes {
        Bytes::from(&self.0.borrow()[..])
    }
    pub fn length(&self) -> i64 {
        self.0.borrow().len() as i64
    }
    pub fn append(&self, byte: i64) -> Res<()> {
        let byte = byte_value(byte)?;
        self.0.borrow_mut().push(byte);
        Ok(())
    }
    pub fn extend(&self, data: &Bytes) {
        self.0.borrow_mut().extend_from_slice(data);
    }
    fn index(&self, i: i64) -> Res<usize> {
        let len = self.length();
        let at = if i < 0 { i + len } else { i };
        if at < 0 || at >= len {
            return Err(Exc::new("IndexError", "bytearray index out of range"));
        }
        Ok(at as usize)
    }
    pub fn at(&self, i: i64) -> Res<i64> {
        let at = self.index(i)?;
        Ok(i64::from(self.0.borrow()[at]))
    }
    pub fn put(&self, i: i64, byte: i64) -> Res<()> {
        let byte = byte_value(byte)?;
        let at = self.index(i)?;
        self.0.borrow_mut()[at] = byte;
        Ok(())
    }
    /// `x[a:b] = data`, which may make it longer or shorter
    pub fn put_slice(&self, start: Option<i64>, stop: Option<i64>, data: &Bytes) {
        let (a, b) = slice_range(start, stop, self.0.borrow().len());
        self.0.borrow_mut().splice(a..b.max(a), data.to_vec());
    }
}

impl Object for ByteArray {
    fn class_name(&self) -> &'static str {
        "bytearray"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["bytearray"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        let text = bytes_repr(&self.bytes());
        // unlike bytes, it marks a ' between double quotes too
        format!("bytearray({})", if text.starts_with("b\"") { text.replace('\'', "\\'") } else { text })
    }
    fn obj_truthy(&self) -> bool {
        self.length() > 0
    }
    fn obj_eq(&self, other: &Self) -> bool {
        *self.0.borrow() == *other.0.borrow()
    }
    fn obj_hash(&self) -> u64 {
        panic!("TypeError: unhashable type: 'bytearray'")
    }
    fn obj_cmp(&self, other: &Self) -> Res<Ordering> {
        Ok(self.0.borrow().cmp(&other.0.borrow()))
    }
}

/// `bytes(n)`
pub fn zero_bytes(count: i64) -> Res<Bytes> {
    if count < 0 {
        return Err(Exc::new("ValueError", "negative count"));
    }
    if count > 1 << 31 {
        cannot("bytes this large");
    }
    Ok(Bytes::from(vec![0; count as usize]))
}

/// `bytes(numbers)`
pub fn bytes_from_ints(items: impl Iterator<Item = i64>) -> Res<Bytes> {
    let byte = |n: i64| u8::try_from(n).map_err(|_| Exc::new("ValueError", "bytes must be in range(0, 256)"));
    Ok(Bytes::from(items.map(byte).collect::<Res<Vec<u8>>>()?))
}

/// `bytes(x)` when the type of `x` is only known at run time
pub fn bytes_of(value: &Value) -> Res<Bytes> {
    let refused = |text: String| Err(Exc::new("TypeError", &text));
    match value {
        Value::Bytes(data) => Ok(data.clone()),
        Value::Str(_) => refused("string argument without an encoding".to_string()),
        Value::List(_) | Value::Tuple(_) | Value::Set(_) | Value::Dict(_) => {
            let number = |item: Value| {
                let text = || format!("'{}' object cannot be interpreted as an integer", item.type_name());
                item.whole().ok_or_else(|| Exc::new("TypeError", &text()))
            };
            let items = value.iter()?.map(number).collect::<Res<Vec<i64>>>()?;
            bytes_from_ints(items.into_iter())
        }
        _ => match value.whole() {
            Some(count) => zero_bytes(count),
            None => refused(format!("cannot convert '{}' object to bytes", value.type_name())),
        },
    }
}

/// `str(data, encoding)` when the type of `data` is only known at run time
pub fn decode_value(value: &Value, encoding: &str, errors: &str) -> Res<Str> {
    let text = match value {
        Value::Bytes(data) => return data.decode(encoding, errors),
        Value::Str(_) => "decoding str is not supported".to_string(),
        other => format!("decoding to str: need a bytes-like object, {} found", other.type_name()),
    };
    Err(Exc::new("TypeError", &text))
}

/// The text of a number written in bytes, for `int()` and `float()`
fn number_text(data: &Bytes) -> Option<Str> {
    let plain = data.is_ascii() && !data[..].iter().any(|c| (0x1c..=0x1f).contains(c));
    plain.then(|| Str::from(String::from_utf8_lossy(data).into_owned()))
}

pub fn int_from_bytes(data: &Bytes, base: i64) -> Res<i64> {
    let bad = || Exc::new("ValueError", &format!("invalid literal for int() with base {base}: {}", bytes_repr(data)));
    if base != 0 && !(2..=36).contains(&base) {
        return int_from_str(&s(""), base);
    }
    let text = number_text(data).ok_or_else(bad)?;
    int_from_str(&text, base).map_err(|e| if e.is("ValueError") { bad() } else { e })
}

pub fn float_from_bytes(data: &Bytes) -> Res<f64> {
    let bad = || Exc::new("ValueError", &format!("could not convert string to float: {}", bytes_repr(data)));
    let text = number_text(data).ok_or_else(bad)?;
    float_from_str(&text).map_err(|_| bad())
}

/// The parameters of the methods that take them by name, with their defaults
fn named_parameters(method: &str) -> Vec<(&'static str, Value)> {
    match method {
        "decode" | "encode" => vec![("encoding", Value::Str(s("utf-8"))), ("errors", Value::Str(s("strict")))],
        "split" | "rsplit" => vec![("sep", Value::None), ("maxsplit", Value::Int(-1))],
        "splitlines" => vec![("keepends", Value::Bool(false))],
        "expandtabs" => vec![("tabsize", Value::Int(8))],
        "hex" => vec![("sep", Value::None)],
        _ => Vec::new(),
    }
}

/// Put arguments given by name in their places
pub fn by_position(method: &str, mut args: Vec<Value>, kwargs: Vec<(&str, Value)>) -> Res<Vec<Value>> {
    let params = named_parameters(method);
    let given = args.len();
    for (name, value) in kwargs {
        let Some(i) = params.iter().position(|(p, _)| *p == name) else {
            return Err(Exc::new("TypeError", &format!("{method}() got an unexpected keyword argument '{name}'")));
        };
        if i < given {
            return Err(Exc::new("TypeError", &format!("argument for {method}() given by name ('{name}') and position")));
        }
        while args.len() <= i {
            args.push(params[args.len()].1.clone());
        }
        args[i] = value;
    }
    Ok(args)
}

fn takes_at_most(method: &str, args: &[Value], most: usize) -> Res<()> {
    if args.len() <= most {
        return Ok(());
    }
    Err(Exc::new("TypeError", &format!("{method}() takes at most {most} arguments ({} given)", args.len())))
}

/// The text argument at `i`, or what Python uses when it is left out
fn text_or(args: &[Value], i: usize, default: &'static str) -> Res<Str> {
    args.get(i).map_or(Ok(s(default)), Str::from_value)
}

/// `encode` on a string of a type only known at run time
pub fn str_encode(text: &Str, args: &[Value]) -> Res<Value> {
    takes_at_most("encode", args, 2)?;
    Ok(Value::Bytes(text.encode(&text_or(args, 0, "utf-8")?, &text_or(args, 1, "strict")?)?))
}

/// Call a method on bytes of a type only known at run time
pub fn bytes_call(data: &Bytes, name: &str, args: &[Value]) -> Res<Value> {
    let most = match name {
        "lower" | "upper" | "swapcase" | "capitalize" | "title" => 0,
        "isdigit" | "isalpha" | "isalnum" | "isspace" | "isascii" | "isupper" | "islower" | "istitle" => 0,
        "strip" | "lstrip" | "rstrip" | "removeprefix" | "removesuffix" | "partition" | "rpartition" => 1,
        "join" | "splitlines" | "zfill" | "expandtabs" | "hex" => 1,
        "decode" | "split" | "rsplit" | "ljust" | "rjust" | "center" => 2,
        "replace" | "startswith" | "endswith" | "find" | "rfind" | "index" | "rindex" | "count" => 3,
        _ => return Err(no_attribute("bytes", name)),
    };
    takes_at_most(name, args, most)?;
    let arg = |i: usize| -> Res<&Value> {
        args.get(i).ok_or_else(|| Exc::new("TypeError", &format!("{name}() is missing an argument")))
    };
    let part = |i: usize| arg(i).and_then(Bytes::from_value);
    let maybe = |i: usize| -> Res<Option<Bytes>> { args.get(i).map_or(Ok(None), Option::<Bytes>::from_value) };
    let int = |i: usize, default: i64| args.get(i).map_or(Ok(default), i64::from_value);
    let bound = |i: usize| -> Res<Option<i64>> { args.get(i).map_or(Ok(None), Option::<i64>::from_value) };
    let three = |(a, b, c): (Bytes, Bytes, Bytes)| (a, b, c).to_value();
    Ok(match name {
        "lower" => data.lower().to_value(),
        "upper" => data.upper().to_value(),
        "swapcase" => data.swapcase().to_value(),
        "capitalize" => data.capitalize().to_value(),
        "title" => data.title().to_value(),
        "isdigit" => data.isdigit().to_value(),
        "isalpha" => data.isalpha().to_value(),
        "isalnum" => data.isalnum().to_value(),
        "isspace" => data.isspace().to_value(),
        "isascii" => data.isascii().to_value(),
        "isupper" => data.isupper().to_value(),
        "islower" => data.islower().to_value(),
        "istitle" => data.istitle().to_value(),
        "strip" => data.strip(maybe(0)?.as_ref()).to_value(),
        "lstrip" => data.lstrip(maybe(0)?.as_ref()).to_value(),
        "rstrip" => data.rstrip(maybe(0)?.as_ref()).to_value(),
        "removeprefix" => data.removeprefix(&part(0)?).to_value(),
        "removesuffix" => data.removesuffix(&part(0)?).to_value(),
        "partition" => three(data.partition(&part(0)?, false)?),
        "rpartition" => three(data.partition(&part(0)?, true)?),
        "join" => data.join(arg(0)?.iter()?.map(|x| Bytes::from_value(&x)).collect::<Res<Vec<Bytes>>>()?.into_iter()).to_value(),
        "splitlines" => data.splitlines(args.first().is_some_and(Value::truthy)).into_value(),
        "zfill" => data.zfill(int(0, 0)?).to_value(),
        "expandtabs" => data.expandtabs(int(0, 8)?).to_value(),
        "hex" => data.hex(args.first().map(Str::from_value).transpose()?.as_ref())?.to_value(),
        "decode" => data.decode(&text_or(args, 0, "utf-8")?, &text_or(args, 1, "strict")?)?.to_value(),
        "split" => data.split(maybe(0)?.as_ref(), int(1, -1)?)?.into_value(),
        "rsplit" => data.rsplit(maybe(0)?.as_ref(), int(1, -1)?)?.into_value(),
        "ljust" | "rjust" | "center" => {
            let fill = maybe(1)?.unwrap_or_else(|| b(b" "));
            let align = match name {
                "ljust" => '<',
                "rjust" => '>',
                _ => '^',
            };
            data.padded(i64::from_value(arg(0)?)?, &fill, align)?.to_value()
        }
        "replace" => data.swap(&part(0)?, &part(1)?, int(2, -1)?).to_value(),
        "startswith" | "endswith" => {
            data.affixed(&affixes(arg(0)?, name)?, bound(1)?, bound(2)?, name == "endswith").to_value()
        }
        "find" | "rfind" => data.position(&needle(arg(0)?)?, bound(1)?, bound(2)?, name == "rfind").to_value(),
        "index" | "rindex" => data.index_of(&needle(arg(0)?)?, bound(1)?, bound(2)?, name == "rindex")?.to_value(),
        "count" => data.count_of(&needle(arg(0)?)?, bound(1)?, bound(2)?).to_value(),
        _ => return Err(no_attribute("bytes", name)),
    })
}
