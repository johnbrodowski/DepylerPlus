// Support code for converted Python programs.
//
// Lists, dictionaries, sets and objects are shared handles: cloning one gives
// a second name for the same value, exactly as assignment does in Python.
use std::cell::{Cell as StdCell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

pub type Res<T> = Result<T, Exc>;

// ---------------------------------------------------------------- text ----

/// A Python string: cheap to copy, indexed by character
#[derive(Clone)]
pub enum Str {
    Lit(&'static str),
    Heap(Rc<StrObj>),
}

#[derive(Clone)]
pub struct StrObj {
    text: String,
    ascii: bool,
    offsets: OnceCell<Vec<u32>>,
}

/// A string literal
pub const fn s(text: &'static str) -> Str {
    Str::Lit(text)
}

impl From<String> for Str {
    fn from(text: String) -> Str {
        let ascii = text.is_ascii();
        Str::Heap(Rc::new(StrObj { text, ascii, offsets: OnceCell::new() }))
    }
}

impl From<&str> for Str {
    fn from(text: &str) -> Str {
        Str::from(text.to_string())
    }
}

impl std::ops::Deref for Str {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Str::Lit(text) => text,
            Str::Heap(obj) => &obj.text,
        }
    }
}

impl AsRef<std::path::Path> for Str {
    fn as_ref(&self) -> &std::path::Path {
        std::path::Path::new(&**self)
    }
}

impl std::fmt::Display for Str {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self)
    }
}

impl std::fmt::Debug for Str {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&str_repr(self))
    }
}

impl PartialEq for Str {
    fn eq(&self, other: &Str) -> bool {
        **self == **other
    }
}

impl PartialEq<&str> for Str {
    fn eq(&self, other: &&str) -> bool {
        **self == **other
    }
}

impl PartialOrd for Str {
    fn partial_cmp(&self, other: &Str) -> Option<Ordering> {
        Some((**self).cmp(&**other))
    }
}

/// Every single ASCII character, so indexing does not allocate
static ASCII: &str = "\0\x01\x02\x03\x04\x05\x06\x07\x08\t\n\x0b\x0c\r\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\x7f";

fn char_str(c: char) -> Str {
    let code = c as usize;
    if code < 128 {
        Str::Lit(&ASCII[code..=code])
    } else {
        Str::from(c.to_string())
    }
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

impl Str {
    fn ascii(&self) -> bool {
        match self {
            Str::Lit(text) => text.is_ascii(),
            Str::Heap(obj) => obj.ascii,
        }
    }

    pub fn count_chars(&self) -> usize {
        if self.ascii() {
            str::len(self)
        } else {
            self.chars().count()
        }
    }

    pub fn length(&self) -> i64 {
        self.count_chars() as i64
    }

    /// Byte position of character `i`
    fn byte_at(&self, i: usize) -> usize {
        if self.ascii() {
            return i.min(str::len(self));
        }
        let find = || self.char_indices().map(|(b, _)| b as u32).collect::<Vec<u32>>();
        let at = |table: &Vec<u32>| table.get(i).map_or(str::len(self), |b| *b as usize);
        match self {
            Str::Lit(_) => at(&find()),
            Str::Heap(obj) => at(obj.offsets.get_or_init(find)),
        }
    }

    pub fn at(&self, i: i64) -> Res<Str> {
        let n = self.count_chars();
        let i = index_in(i, n).ok_or_else(|| Exc::new("IndexError", "string index out of range"))?;
        let c = self[self.byte_at(i)..].chars().next().unwrap_or('\0');
        Ok(char_str(c))
    }

    pub fn slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Res<Str> {
        let n = self.count_chars();
        if step.unwrap_or(1) == 1 {
            let (a, b) = slice_range(start, stop, n);
            return Ok(if a >= b { s("") } else { Str::from(&self[self.byte_at(a)..self.byte_at(b)]) });
        }
        let chars: Vec<char> = self.chars().collect();
        let picked = slice_indexes(start, stop, step, n)?;
        Ok(Str::from(picked.into_iter().map(|i| chars[i]).collect::<String>()))
    }

    pub fn iter(&self) -> std::vec::IntoIter<Str> {
        self.chars().map(char_str).collect::<Vec<Str>>().into_iter()
    }

    pub fn add(&self, other: &Str) -> Str {
        let mut text = String::with_capacity(str::len(self) + str::len(other));
        text.push_str(self);
        text.push_str(other);
        Str::from(text)
    }

    /// `self += other`, reusing the buffer when nobody else holds it
    pub fn push(&mut self, other: &Str) {
        if let Str::Heap(obj) = self {
            if let Some(obj) = Rc::get_mut(obj) {
                obj.text.push_str(other);
                obj.ascii = obj.ascii && other.ascii();
                obj.offsets = OnceCell::new();
                return;
            }
        }
        *self = self.add(other);
    }

    pub fn times(&self, n: i64) -> Str {
        Str::from(self.repeat(n.max(0) as usize))
    }

    pub fn has(&self, part: &Str) -> bool {
        self.contains(&**part)
    }

    pub fn lower(&self) -> Str {
        Str::from(self.to_lowercase())
    }
    pub fn upper(&self) -> Str {
        Str::from(self.to_uppercase())
    }
    pub fn capitalize(&self) -> Str {
        let mut chars = self.chars();
        let first: String = chars.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        Str::from(first + &chars.as_str().to_lowercase())
    }
    pub fn swapcase(&self) -> Str {
        let flip = |c: char| -> String {
            if c.is_uppercase() { c.to_lowercase().collect() } else { c.to_uppercase().collect() }
        };
        Str::from(self.chars().map(flip).collect::<String>())
    }
    pub fn title(&self) -> Str {
        let (mut out, mut inside) = (String::new(), false);
        for c in self.chars() {
            if inside { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) }
            inside = c.is_alphabetic();
        }
        Str::from(out)
    }

    pub fn strip(&self, chars: Option<&Str>) -> Str {
        self.lstrip(chars).rstrip(chars)
    }
    pub fn lstrip(&self, chars: Option<&Str>) -> Str {
        Str::from(match chars {
            Some(set) => self.trim_start_matches(|c| set.contains(c)),
            None => self.trim_start_matches(is_space),
        })
    }
    pub fn rstrip(&self, chars: Option<&Str>) -> Str {
        Str::from(match chars {
            Some(set) => self.trim_end_matches(|c| set.contains(c)),
            None => self.trim_end_matches(is_space),
        })
    }
    pub fn removeprefix(&self, part: &Str) -> Str {
        self.strip_prefix(&**part).map_or(self.clone(), Str::from)
    }
    pub fn removesuffix(&self, part: &Str) -> Str {
        self.strip_suffix(&**part).map_or(self.clone(), Str::from)
    }

    pub fn split(&self, sep: Option<&Str>, limit: i64) -> Res<List<Str>> {
        let limit = if limit < 0 { usize::MAX } else { limit as usize };
        let Some(sep) = sep else {
            let (mut out, mut rest) = (Vec::new(), self.trim_start_matches(is_space));
            while !rest.is_empty() {
                if out.len() == limit {
                    out.push(Str::from(rest));
                    break;
                }
                let end = rest.find(is_space).unwrap_or(rest.len());
                out.push(Str::from(&rest[..end]));
                rest = rest[end..].trim_start_matches(is_space);
            }
            return Ok(List::new(out));
        };
        if sep.is_empty() {
            return Err(Exc::new("ValueError", "empty separator"));
        }
        Ok(List::new(self.splitn(limit.saturating_add(1), &**sep).map(Str::from).collect()))
    }
    pub fn rsplit(&self, sep: Option<&Str>, limit: i64) -> Res<List<Str>> {
        if limit < 0 {
            return self.split(sep, -1);
        }
        let limit = limit as usize;
        let mut out: Vec<Str> = Vec::new();
        if let Some(sep) = sep {
            if sep.is_empty() {
                return Err(Exc::new("ValueError", "empty separator"));
            }
            out = self.rsplitn(limit + 1, &**sep).map(Str::from).collect();
        } else {
            let mut rest = self.trim_end_matches(is_space);
            while !rest.is_empty() {
                if out.len() == limit {
                    out.push(Str::from(rest));
                    break;
                }
                let start = rest.char_indices().rev().find(|(_, c)| is_space(*c)).map_or(0, |(i, c)| i + c.len_utf8());
                out.push(Str::from(&rest[start..]));
                rest = rest[..start].trim_end_matches(is_space);
            }
        }
        out.reverse();
        Ok(List::new(out))
    }
    pub fn splitlines(&self, keep: bool) -> List<Str> {
        let (mut out, mut rest): (Vec<Str>, &str) = (Vec::new(), self);
        while !rest.is_empty() {
            let breaks = |c: char| matches!(c, '\n'..='\r' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}');
            let at = rest.find(breaks);
            let (end, skip) = match at {
                None => (rest.len(), 0),
                Some(i) if rest[i..].starts_with("\r\n") => (i, 2),
                Some(i) => (i, rest[i..].chars().next().map_or(1, char::len_utf8)),
            };
            out.push(Str::from(&rest[..if keep { end + skip } else { end }]));
            rest = &rest[end + skip..];
        }
        List::new(out)
    }
    pub fn partition(&self, sep: &Str) -> (Str, Str, Str) {
        match self.split_once(&**sep) {
            Some((a, b)) => (Str::from(a), sep.clone(), Str::from(b)),
            None => (self.clone(), s(""), s("")),
        }
    }
    pub fn rpartition(&self, sep: &Str) -> (Str, Str, Str) {
        match self.rsplit_once(&**sep) {
            Some((a, b)) => (Str::from(a), sep.clone(), Str::from(b)),
            None => (s(""), s(""), self.clone()),
        }
    }
    pub fn join(&self, parts: impl Iterator<Item = Str>) -> Str {
        let mut out = String::new();
        for (i, part) in parts.enumerate() {
            if i > 0 {
                out.push_str(self);
            }
            out.push_str(&part);
        }
        Str::from(out)
    }
    pub fn swap(&self, old: &Str, new: &Str, limit: i64) -> Str {
        Str::from(if limit < 0 { self.replace(&**old, new) } else { self.replacen(&**old, new, limit as usize) })
    }
    pub fn starts(&self, part: &Str) -> bool {
        self.starts_with(&**part)
    }
    pub fn ends(&self, part: &Str) -> bool {
        self.ends_with(&**part)
    }
    /// The bytes that hold characters `start..stop`, or None when `start` is
    /// past `stop`: then not even an empty string is found there
    fn window(&self, start: Option<i64>, stop: Option<i64>) -> Option<(usize, usize)> {
        let n = self.count_chars();
        let a = start.map_or(0, |i| if i < 0 { (i + n as i64).max(0) } else { i });
        let b = stop.map_or(n, |i| clamp_index(i, n));
        if a > b as i64 {
            return None;
        }
        Some((self.byte_at(a as usize), self.byte_at(b)))
    }
    /// `find`, or -1; positions count characters
    pub fn position(&self, part: &Str, start: Option<i64>, stop: Option<i64>, last: bool) -> i64 {
        let Some((a, b)) = self.window(start, stop) else { return -1 };
        let view = &self[a..b];
        let hit = if last { view.rfind(&**part) } else { view.find(&**part) };
        hit.map_or(-1, |i| self[..a + i].chars().count() as i64)
    }
    pub fn index_of(&self, part: &Str, start: Option<i64>, stop: Option<i64>, last: bool) -> Res<i64> {
        match self.position(part, start, stop, last) {
            -1 => Err(Exc::new("ValueError", "substring not found")),
            i => Ok(i),
        }
    }
    pub fn count_of(&self, part: &Str, start: Option<i64>, stop: Option<i64>) -> i64 {
        let Some((a, b)) = self.window(start, stop) else { return 0 };
        let view = &self[a..b];
        if part.is_empty() { view.chars().count() as i64 + 1 } else { view.matches(&**part).count() as i64 }
    }
    /// `startswith` and `endswith` within `start..stop`
    pub fn affixed(&self, part: &Str, start: Option<i64>, stop: Option<i64>, end: bool) -> bool {
        let Some((a, b)) = self.window(start, stop) else { return false };
        if end { self[a..b].ends_with(&**part) } else { self[a..b].starts_with(&**part) }
    }
    fn all_chars(&self, test: impl Fn(char) -> bool) -> bool {
        !self.is_empty() && self.chars().all(test)
    }
    pub fn isdigit(&self) -> bool {
        self.all_chars(|c| c.is_ascii_digit() || (!c.is_ascii() && c.is_numeric() && !c.is_alphabetic()))
    }
    pub fn isalpha(&self) -> bool {
        self.all_chars(char::is_alphabetic)
    }
    pub fn isalnum(&self) -> bool {
        self.all_chars(char::is_alphanumeric)
    }
    pub fn isspace(&self) -> bool {
        self.all_chars(is_space)
    }
    pub fn isupper(&self) -> bool {
        self.chars().any(char::is_uppercase) && !self.chars().any(char::is_lowercase)
    }
    pub fn islower(&self) -> bool {
        self.chars().any(char::is_lowercase) && !self.chars().any(char::is_uppercase)
    }
    pub fn isascii(&self) -> bool {
        self.is_ascii()
    }
    pub fn isprintable(&self) -> bool {
        self.chars().all(printable)
    }
    pub fn isidentifier(&self) -> bool {
        let first = self.chars().next().is_some_and(|c| c == '_' || c.is_alphabetic());
        first && self.chars().all(|c| c == '_' || c.is_alphanumeric())
    }
    pub fn ljust(&self, width: i64, fill: &Str) -> Str {
        Str::from(pad(self, width.max(0) as usize, '<', fill.chars().next().unwrap_or(' ')))
    }
    pub fn rjust(&self, width: i64, fill: &Str) -> Str {
        Str::from(pad(self, width.max(0) as usize, '>', fill.chars().next().unwrap_or(' ')))
    }
    pub fn center(&self, width: i64, fill: &Str) -> Str {
        // Python puts the odd space on the left only when the width is odd
        let (n, width) = (self.count_chars(), width.max(0) as usize);
        let gap = width.saturating_sub(n);
        let left = gap / 2 + (gap & width & 1);
        let fill = fill.chars().next().unwrap_or(' ');
        let side = |k: usize| std::iter::repeat(fill).take(k).collect::<String>();
        Str::from(side(left) + self + &side(gap - left))
    }
    pub fn zfill(&self, width: i64) -> Str {
        let zeros = (width.max(0) as usize).saturating_sub(self.count_chars());
        let (sign, rest) = match self.strip_prefix(['+', '-']) {
            Some(rest) => (&self[..1], rest),
            None => ("", &**self),
        };
        Str::from(format!("{sign}{}{rest}", "0".repeat(zeros)))
    }
    pub fn expandtabs(&self, size: i64) -> Str {
        let (mut out, mut col) = (String::new(), 0i64);
        for c in self.chars() {
            match c {
                '\t' if size > 0 => {
                    let gap = size - col % size;
                    out.push_str(&" ".repeat(gap as usize));
                    col += gap;
                }
                '\n' | '\r' => {
                    out.push(c);
                    col = 0;
                }
                _ => {
                    out.push(c);
                    col += 1;
                }
            }
        }
        Str::from(out)
    }
}

/// The quoted form Python's `repr` gives
pub fn str_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if printable(c) => out.push(c),
            c => match c as u32 {
                code @ 0..=0xff => out.push_str(&format!("\\x{code:02x}")),
                code @ 0x100..=0xffff => out.push_str(&format!("\\u{code:04x}")),
                code => out.push_str(&format!("\\U{code:08x}")),
            },
        }
    }
    out.push(quote);
    out
}

// -------------------------------------------------------------- indexes ----

fn index_in(i: i64, n: usize) -> Option<usize> {
    let i = if i < 0 { i + n as i64 } else { i };
    (0..n as i64).contains(&i).then_some(i as usize)
}

fn clamp_index(i: i64, n: usize) -> usize {
    (if i < 0 { i + n as i64 } else { i }).clamp(0, n as i64) as usize
}

fn slice_range(start: Option<i64>, stop: Option<i64>, n: usize) -> (usize, usize) {
    (start.map_or(0, |i| clamp_index(i, n)), stop.map_or(n, |i| clamp_index(i, n)))
}

fn slice_indexes(start: Option<i64>, stop: Option<i64>, step: Option<i64>, n: usize) -> Res<Vec<usize>> {
    let step = step.unwrap_or(1);
    if step == 0 {
        return Err(Exc::new("ValueError", "slice step cannot be zero"));
    }
    if step > 0 {
        let (a, b) = slice_range(start, stop, n);
        return Ok((a..b.max(a)).step_by(step as usize).collect());
    }
    let n = n as i64;
    let fix = |i: i64| (if i < 0 { i + n } else { i }).clamp(-1, n - 1);
    let (mut i, end) = (start.map_or(n - 1, fix), stop.map_or(-1, fix));
    let mut out = Vec::new();
    while i > end {
        out.push(i as usize);
        i += step;
    }
    Ok(out)
}

// ----------------------------------------------------- the common trait ----

/// What every Python value can do
pub trait Py: Clone + 'static {
    fn repr(&self) -> String;
    fn py_str(&self) -> String {
        self.repr()
    }
    fn truthy(&self) -> bool {
        true
    }
    fn py_eq(&self, other: &Self) -> bool;
    /// `<`, `<=`, `>` and `>=`; an object may answer each in its own way
    fn py_rich(&self, op: Cmp, other: &Self) -> Res<bool> {
        Ok(match op {
            Cmp::Lt => self.py_cmp(other)? == Ordering::Less,
            Cmp::Le => self.py_cmp(other).map_err(|e| op.say(e))? != Ordering::Greater,
            Cmp::Gt => other.py_cmp(self).map_err(|e| op.say(e))? == Ordering::Less,
            Cmp::Ge => other.py_cmp(self).map_err(|e| op.say(e))? != Ordering::Greater,
        })
    }
    /// `is`
    fn same(&self, other: &Self) -> bool {
        self.py_eq(other)
    }
    fn py_hash(&self) -> u64 {
        panic!("TypeError: unhashable type: '{}'", self.type_name())
    }
    /// The type in it that Python has no hash for, as a list; asked before
    /// `py_hash` wherever a key may be of such a type
    fn unhashed(&self) -> Option<String> {
        None
    }
    fn py_cmp(&self, _other: &Self) -> Res<Ordering> {
        let name = self.type_name();
        Err(Exc::new("TypeError", &format!("'<' not supported between instances of '{name}' and '{name}'")))
    }
    /// This value as one of unknown type: the same object, not a copy of it
    fn to_value(&self) -> Value;
    fn from_value(value: &Value) -> Res<Self>;
    /// `to_value` for a value that is handed over: one that nothing else holds
    /// may be rebuilt with items of unknown type
    fn into_value(self) -> Value {
        self.to_value()
    }
    /// A copy for a receiver that only reads it while it is being passed
    fn look(&self) -> Value {
        self.to_value()
    }
    fn type_name(&self) -> String;
    /// What `print(type(x))` shows, which may name a module
    fn type_repr(&self) -> String {
        self.type_name()
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        if spec.is_empty() {
            return Ok(self.py_str());
        }
        Err(Exc::new("TypeError", &format!("unsupported format string passed to {}.__format__", self.type_name())))
    }
}

pub fn str<T: Py>(value: &T) -> Str {
    Str::from(value.py_str())
}
pub fn repr<T: Py>(value: &T) -> Str {
    Str::from(value.repr())
}
pub fn truthy<T: Py>(value: &T) -> bool {
    value.truthy()
}
pub fn eq<T: Py>(a: &T, b: &T) -> bool {
    a.py_eq(b)
}
pub fn same<T: Py>(a: &T, b: &T) -> bool {
    a.same(b)
}
pub fn lt<T: Py>(a: &T, b: &T) -> Res<bool> {
    a.py_rich(Cmp::Lt, b)
}
pub fn le<T: Py>(a: &T, b: &T) -> Res<bool> {
    a.py_rich(Cmp::Le, b)
}
pub fn gt<T: Py>(a: &T, b: &T) -> Res<bool> {
    a.py_rich(Cmp::Gt, b)
}
pub fn ge<T: Py>(a: &T, b: &T) -> Res<bool> {
    a.py_rich(Cmp::Ge, b)
}

#[derive(Clone, Copy)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    /// The same question asked of the other side
    fn mirrored(self) -> Cmp {
        match self {
            Cmp::Lt => Cmp::Gt,
            Cmp::Le => Cmp::Ge,
            Cmp::Gt => Cmp::Lt,
            Cmp::Ge => Cmp::Le,
        }
    }
    fn holds(self, order: Ordering) -> bool {
        match self {
            Cmp::Lt => order == Ordering::Less,
            Cmp::Le => order != Ordering::Greater,
            Cmp::Gt => order == Ordering::Greater,
            Cmp::Ge => order != Ordering::Less,
        }
    }
    /// What went wrong in answering by `<`, as this comparison says it
    fn say(self, exc: Exc) -> Exc {
        let text = exc.py_str();
        let names = text.strip_prefix("'<' not supported between instances of '").and_then(|rest| rest.strip_suffix('\'')?.split_once("' and '"));
        match (names, self) {
            (Some((a, b)), Cmp::Lt | Cmp::Le) => self.refused(a, b),
            (Some((a, b)), _) => self.refused(b, a),
            _ => exc,
        }
    }
    fn refused(self, a: &str, b: &str) -> Exc {
        let sign = match self {
            Cmp::Lt => "<",
            Cmp::Le => "<=",
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
        };
        Exc::new("TypeError", &format!("'{sign}' not supported between instances of '{a}' and '{b}'"))
    }
}

/// `a < b` and the like between objects: the left one is asked, then the right
/// one the other way round. A subclass on the right is asked first
pub fn rich<T: Object>(a: &T, op: Cmp, b: &T) -> Res<bool> {
    let right_first = a.class_name() != b.class_name() && b.classes().contains(&a.classes()[0]);
    if right_first {
        if let Some(answer) = b.obj_rich(op.mirrored(), a) {
            return answer;
        }
    }
    if let Some(answer) = a.obj_rich(op, b) {
        return answer;
    }
    if !right_first {
        if let Some(answer) = b.obj_rich(op.mirrored(), a) {
            return answer;
        }
    }
    Err(op.refused(a.class_name(), b.class_name()))
}

fn no_place(index: usize) -> Exc {
    Exc::new("IndexError", &format!("Replacement index {index} out of range for positional args tuple"))
}

/// Where an object goes among others, as sorting asks: with `<` only
pub fn rich_order<T: Object>(a: &T, b: &T) -> Res<Ordering> {
    Ok(if rich(a, Cmp::Lt, b)? {
        Ordering::Less
    } else if rich(b, Cmp::Lt, a)? {
        Ordering::Greater
    } else {
        Ordering::Equal
    })
}
pub fn format<T: Py>(value: &T, spec: &str) -> Res<Str> {
    value.py_format(spec).map(Str::from)
}
pub fn str_format(template: &Str, args: &[Value], kwargs: &[(&str, Value)]) -> Res<Str> {
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len());
    let mut i = 0;
    let mut auto_idx: usize = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    out.push('{');
                    i += 2;
                    continue;
                }
                let start = i + 1;
                let mut end = start;
                let mut depth = 1usize;
                while end < bytes.len() && depth > 0 {
                    match bytes[end] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        end += 1;
                    }
                }
                if depth != 0 {
                    return Err(Exc::new("ValueError", "Single '{' encountered in format string"));
                }
                let inner = &template[start..end];
                let (field_conv, spec) = match inner.find(':') {
                    Some(pos) => (&inner[..pos], &inner[pos + 1..]),
                    None => (inner, ""),
                };
                let (field, conv) = match field_conv.find('!') {
                    Some(pos) => (&field_conv[..pos], &field_conv[pos + 1..]),
                    None => (field_conv, ""),
                };
                let val: Value = if field.is_empty() {
                    let v = args.get(auto_idx).ok_or_else(|| no_place(auto_idx))?;
                    auto_idx += 1;
                    v.clone()
                } else if let Ok(idx) = field.parse::<usize>() {
                    args.get(idx).ok_or_else(|| no_place(idx))?.clone()
                } else {
                    kwargs
                        .iter()
                        .rev()
                        .find(|(k, _)| *k == field)
                        .map(|(_, v)| v.clone())
                        .ok_or_else(|| Exc::new("KeyError", &format!("'{field}'")))?
                };
                let val = match conv {
                    "r" => Value::Str(Str::from(val.repr())),
                    "s" => Value::Str(Str::from(val.py_str())),
                    _ => val,
                };
                out.push_str(&val.py_format(spec)?);
                i = end + 1;
            }
            b'}' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'}' {
                    out.push('}');
                    i += 2;
                } else {
                    return Err(Exc::new("ValueError", "Single '}' encountered in format string"));
                }
            }
            _ => {
                let ch = template[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    Ok(Str::from(out))
}
pub fn cast<T: Py>(value: &Value) -> Res<T> {
    T::from_value(value)
}
pub fn value<T: Py>(value: &T) -> Value {
    value.to_value()
}
pub fn give<T: Py>(value: T) -> Value {
    value.into_value()
}
pub fn look<T: Py>(value: &T) -> Value {
    value.look()
}
/// Two names for one list, dict or set have to stay one object. Where that
/// cannot be done the program stops; going on with a copy would lose changes
fn copied(what: &str) -> ! {
    cannot(&format!("sharing this {what}: it would have to be copied to get where it is going, and a change to one would not show in the other"))
}
/// What nothing else holds, so that rebuilding it cannot be noticed
fn sole<T>(shared: Rc<T>, what: &str) -> T {
    Rc::try_unwrap(shared).unwrap_or_else(|_| copied(what))
}
pub fn type_name<T: Py>(value: &T) -> Str {
    Str::from(value.type_name())
}
/// `type(value).__name__`, where a defaultdict or Counter is not called a dict
pub fn class_name<T: Py>(value: &T) -> Str {
    match value.type_repr().as_str() {
        "collections.defaultdict" => Str::from("defaultdict"),
        "collections.Counter" => Str::from("Counter"),
        name if name.starts_with("sqlite3.") || name.starts_with("urllib.") || name.starts_with("http.client.") => Str::from(name.rsplit('.').next().unwrap_or(name)),
        _ => type_name(value),
    }
}
pub fn type_repr<T: Py>(value: &T) -> Str {
    Str::from(value.type_repr())
}
/// A key on its way into a dict or set, or Python's error if it has no hash
pub fn key<T: Py>(value: T) -> Res<T> {
    key_ref(&value)?;
    Ok(value)
}
pub fn key_ref<T: Py>(value: &T) -> Res<&T> {
    match value.unhashed() {
        Some(name) => Err(Exc::new("TypeError", &format!("unhashable type: '{name}'"))),
        None => Ok(value),
    }
}
pub fn hash<T: Py>(value: &T) -> i64 {
    const PRIME: i64 = (1 << 61) - 1;
    let seen = value.look();
    let made = match seen.plain().unwrap_or(seen) {
        Value::Int(i) => i % PRIME,
        Value::Bool(b) => i64::from(b),
        // equal numbers have equal hashes
        Value::Float(f) if f.fract() == 0.0 && f.abs() < 9e18 => f as i64 % PRIME,
        _ => (value.py_hash() >> 1) as i64,
    };
    own_hash(made)
}
/// What `hash()` makes of the answer of a `__hash__`
pub fn own_hash(made: i64) -> i64 {
    if made == -1 { -2 } else { made }
}
/// `hash()` of a value of unknown type, which may have a `__hash__`
pub fn hash_any(value: &Value) -> Res<i64> {
    if let Value::Obj(v) = value {
        match v.call("__hash__", Vec::new()) {
            Ok(made) => return Ok(own_hash(i64::from_value(&made)?)),
            Err(e) if e.is("AttributeError") => {}
            Err(e) => return Err(e),
        }
    }
    Ok(hash(value))
}

fn wrong_type<T>(want: &str, got: &Value) -> Res<T> {
    if got.is_a("sqlite3.Row") {
        cannot(&format!("a sqlite3.Row where the program says {want}"));
    }
    Err(Exc::new("TypeError", &format!("expected {want}, got {}", got.type_name())))
}

fn mix(h: u64, x: u64) -> u64 {
    (h.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95)
}

impl Py for () {
    fn repr(&self) -> String {
        "None".to_string()
    }
    fn truthy(&self) -> bool {
        false
    }
    fn py_eq(&self, _: &()) -> bool {
        true
    }
    fn py_hash(&self) -> u64 {
        7
    }
    fn to_value(&self) -> Value {
        Value::None
    }
    fn from_value(value: &Value) -> Res<()> {
        if value.is_none() { Ok(()) } else { wrong_type("None", value) }
    }
    fn type_name(&self) -> String {
        "NoneType".to_string()
    }
}

impl Py for bool {
    fn repr(&self) -> String {
        (if *self { "True" } else { "False" }).to_string()
    }
    fn truthy(&self) -> bool {
        *self
    }
    fn py_eq(&self, other: &bool) -> bool {
        self == other
    }
    fn py_hash(&self) -> u64 {
        (*self as i64).py_hash()
    }
    fn py_cmp(&self, other: &bool) -> Res<Ordering> {
        Ok(self.cmp(other))
    }
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_value(value: &Value) -> Res<bool> {
        if let Value::Bool(b) = value { Ok(*b) } else { wrong_type("bool", value) }
    }
    fn type_name(&self) -> String {
        "bool".to_string()
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        if spec.is_empty() { Ok(self.repr()) } else { (*self as i64).py_format(spec) }
    }
}

impl Py for i64 {
    fn repr(&self) -> String {
        self.to_string()
    }
    fn truthy(&self) -> bool {
        *self != 0
    }
    fn py_eq(&self, other: &i64) -> bool {
        self == other
    }
    fn py_hash(&self) -> u64 {
        mix(0, *self as u64)
    }
    fn py_cmp(&self, other: &i64) -> Res<Ordering> {
        Ok(self.cmp(other))
    }
    fn to_value(&self) -> Value {
        Value::Int(*self)
    }
    fn from_value(value: &Value) -> Res<i64> {
        match value {
            Value::Int(i) => Ok(*i),
            Value::Bool(b) => Ok(*b as i64),
            _ => value.plain().map_or_else(|| wrong_type("int", value), |plain| i64::from_value(&plain)),
        }
    }
    fn type_name(&self) -> String {
        "int".to_string()
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        format_int(*self, spec)
    }
}

impl Py for f64 {
    fn repr(&self) -> String {
        float_repr(*self)
    }
    fn truthy(&self) -> bool {
        *self != 0.0
    }
    fn py_eq(&self, other: &f64) -> bool {
        self == other
    }
    fn py_hash(&self) -> u64 {
        if self.fract() == 0.0 && self.abs() < 9e18 { (*self as i64).py_hash() } else { mix(1, self.to_bits()) }
    }
    fn py_cmp(&self, other: &f64) -> Res<Ordering> {
        Ok(self.partial_cmp(other).unwrap_or(Ordering::Equal))
    }
    fn to_value(&self) -> Value {
        Value::Float(*self)
    }
    fn from_value(value: &Value) -> Res<f64> {
        match value {
            Value::Float(f) => Ok(*f),
            Value::Int(i) => Ok(*i as f64),
            Value::Bool(b) => Ok(*b as i64 as f64),
            _ => value.plain().map_or_else(|| wrong_type("float", value), |plain| f64::from_value(&plain)),
        }
    }
    fn type_name(&self) -> String {
        "float".to_string()
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        format_float(*self, spec)
    }
}

impl Py for Str {
    fn repr(&self) -> String {
        str_repr(self)
    }
    fn py_str(&self) -> String {
        self.to_string()
    }
    fn truthy(&self) -> bool {
        !self.is_empty()
    }
    fn py_eq(&self, other: &Str) -> bool {
        self == other
    }
    fn py_hash(&self) -> u64 {
        self.as_bytes().chunks(8).fold(str::len(self) as u64, |h, chunk| {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            mix(h, u64::from_le_bytes(word))
        })
    }
    fn py_cmp(&self, other: &Str) -> Res<Ordering> {
        Ok((**self).cmp(&**other))
    }
    fn to_value(&self) -> Value {
        Value::Str(self.clone())
    }
    fn from_value(value: &Value) -> Res<Str> {
        match value {
            Value::Str(text) => Ok(text.clone()),
            _ => value.plain().map_or_else(|| wrong_type("str", value), |plain| Str::from_value(&plain)),
        }
    }
    fn type_name(&self) -> String {
        "str".to_string()
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        format_str(self, spec)
    }
}

impl<T: Py> Py for Option<T> {
    fn repr(&self) -> String {
        self.as_ref().map_or("None".to_string(), T::repr)
    }
    fn py_str(&self) -> String {
        self.as_ref().map_or("None".to_string(), T::py_str)
    }
    fn truthy(&self) -> bool {
        self.as_ref().is_some_and(T::truthy)
    }
    fn py_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.py_eq(b),
            (None, None) => true,
            _ => false,
        }
    }
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        }
    }
    fn py_hash(&self) -> u64 {
        self.as_ref().map_or(7, T::py_hash)
    }
    fn unhashed(&self) -> Option<String> {
        self.as_ref().and_then(T::unhashed)
    }
    fn py_rich(&self, op: Cmp, other: &Self) -> Res<bool> {
        match (self, other) {
            (Some(a), Some(b)) => a.py_rich(op, b),
            _ => Err(op.refused(&self.type_name(), &other.type_name())),
        }
    }
    fn py_cmp(&self, other: &Self) -> Res<Ordering> {
        match (self, other) {
            (Some(a), Some(b)) => a.py_cmp(b),
            _ => {
                let (a, b) = (self.type_name(), other.type_name());
                Err(Exc::new("TypeError", &format!("'<' not supported between instances of '{a}' and '{b}'")))
            }
        }
    }
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::None, T::to_value)
    }
    fn into_value(self) -> Value {
        self.map_or(Value::None, T::into_value)
    }
    fn look(&self) -> Value {
        self.as_ref().map_or(Value::None, T::look)
    }
    fn from_value(value: &Value) -> Res<Self> {
        if value.is_none() { Ok(None) } else { T::from_value(value).map(Some) }
    }
    fn type_name(&self) -> String {
        self.as_ref().map_or("NoneType".to_string(), T::type_name)
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        match self {
            Some(v) => v.py_format(spec),
            None => ().py_format(spec),
        }
    }
}

/// The value inside an optional one, or Python's error for using None
pub fn some<T>(value: Option<T>) -> Res<T> {
    value.ok_or_else(|| Exc::new("TypeError", "'NoneType' object cannot be used here"))
}

/// The value whose attribute is being read, or Python's error for None
/// What `with` is given, which may be `None`
pub fn managed<T>(value: Option<T>) -> Res<T> {
    value.ok_or_else(|| Exc::new("TypeError", "'NoneType' object does not support the context manager protocol"))
}
pub fn of_none<T>(value: Option<T>, name: &str) -> Res<T> {
    value.ok_or_else(|| no_attribute("NoneType", name))
}

macro_rules! tuple_py {
    ($n:literal; $($t:ident $i:tt),+) => {
        impl<$($t: Py),+> Py for ($($t,)+) {
            fn repr(&self) -> String {
                let parts = [$(self.$i.repr()),+];
                if parts.len() == 1 { format!("({},)", parts[0]) } else { format!("({})", parts.join(", ")) }
            }
            fn py_eq(&self, other: &Self) -> bool {
                $(self.$i.py_eq(&other.$i))&&+
            }
            fn py_hash(&self) -> u64 {
                let mut h = $n;
                $(h = mix(h, self.$i.py_hash());)+
                h
            }
            fn unhashed(&self) -> Option<String> {
                None$(.or_else(|| self.$i.unhashed()))+
            }
            fn py_cmp(&self, other: &Self) -> Res<Ordering> {
                $(if !self.$i.py_eq(&other.$i) { return self.$i.py_cmp(&other.$i); })+
                Ok(Ordering::Equal)
            }
            fn to_value(&self) -> Value {
                Value::Tuple(Tup::new(vec![$(self.$i.to_value()),+]))
            }
            fn into_value(self) -> Value {
                Value::Tuple(Tup::new(vec![$(self.$i.into_value()),+]))
            }
            fn look(&self) -> Value {
                Value::Tuple(Tup::new(vec![$(self.$i.look()),+]))
            }
            fn from_value(value: &Value) -> Res<Self> {
                match value {
                    Value::Tuple(t) if t.0.len() == $n => Ok(($($t::from_value(&t.0[$i])?,)+)),
                    _ => wrong_type(concat!("tuple of ", $n), value),
                }
            }
            fn type_name(&self) -> String {
                "tuple".to_string()
            }
        }
    };
}
tuple_py!(1; A 0);
tuple_py!(2; A 0, B 1);
tuple_py!(3; A 0, B 1, C 2);
tuple_py!(4; A 0, B 1, C 2, D 3);
tuple_py!(5; A 0, B 1, C 2, D 3, E 4);
tuple_py!(6; A 0, B 1, C 2, D 3, E 4, F 5);
tuple_py!(7; A 0, B 1, C 2, D 3, E 4, F 5, G 6);
tuple_py!(8; A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);
tuple_py!(9; A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8);
tuple_py!(10; A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9);
tuple_py!(11; A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10);
tuple_py!(12; A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11);

macro_rules! func_py {
    ($($a:ident),*) => {
        impl<R: 'static, $($a: 'static),*> Py for Rc<dyn Fn($($a),*) -> Res<R>> {
            fn repr(&self) -> String {
                "<function>".to_string()
            }
            fn py_eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(self, other)
            }
            fn py_hash(&self) -> u64 {
                Rc::as_ptr(self) as *const u8 as u64
            }
            fn to_value(&self) -> Value {
                Value::Func(Rc::new(self.clone()))
            }
            fn from_value(value: &Value) -> Res<Self> {
                if let Value::Func(f) = value {
                    if let Some(f) = f.downcast_ref::<Self>() {
                        return Ok(f.clone());
                    }
                }
                wrong_type("function", value)
            }
            fn type_name(&self) -> String {
                "function".to_string()
            }
        }
    };
}
func_py!();
func_py!(A);
func_py!(A, B);
func_py!(A, B, C);
func_py!(A, B, C, D);
func_py!(A, B, C, D, E);

// -------------------------------------------------- lists and tuples ----

thread_local! {
    /// The lists and dicts being shown, outermost first
    static SHOWING: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// One that holds itself is shown as `again` where it comes up inside itself
fn show_once<T>(shared: &Rc<T>, again: &str, show: impl FnOnce() -> String) -> String {
    let at = Rc::as_ptr(shared) as *const () as usize;
    if SHOWING.with(|s| s.borrow().contains(&at)) {
        return again.to_string();
    }
    SHOWING.with(|s| s.borrow_mut().push(at));
    let text = show();
    SHOWING.with(|s| s.borrow_mut().pop());
    text
}

fn seq_repr<'a, T: Py>(open: &str, items: impl Iterator<Item = &'a T>, close: &str) -> String {
    let parts: Vec<String> = items.map(T::repr).collect();
    format!("{open}{}{close}", parts.join(", "))
}

fn seq_cmp<T: Py>(a: &[T], b: &[T]) -> Res<Ordering> {
    for (x, y) in a.iter().zip(b) {
        if !x.py_eq(y) {
            return x.py_cmp(y);
        }
    }
    Ok(a.len().cmp(&b.len()))
}

fn seq_eq<T: Py>(a: &[T], b: &[T]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.py_eq(y))
}

/// `tuple[T, ...]`
pub struct Tup<T>(pub Rc<Vec<T>>);

impl<T> Clone for Tup<T> {
    fn clone(&self) -> Self {
        Tup(self.0.clone())
    }
}

impl<T: Py> Tup<T> {
    pub fn new(items: Vec<T>) -> Self {
        Tup(Rc::new(items))
    }
    pub fn length(&self) -> i64 {
        self.0.len() as i64
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn at(&self, i: i64) -> Res<T> {
        let i = index_in(i, self.0.len()).ok_or_else(|| Exc::new("IndexError", "tuple index out of range"))?;
        Ok(self.0[i].clone())
    }
    pub fn slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Res<Self> {
        let picked = slice_indexes(start, stop, step, self.0.len())?;
        Ok(Tup::new(picked.into_iter().map(|i| self.0[i].clone()).collect()))
    }
    pub fn has(&self, item: &T) -> bool {
        self.0.iter().any(|x| x.py_eq(item))
    }
    pub fn iter(&self) -> std::vec::IntoIter<T> {
        self.0.to_vec().into_iter()
    }
    pub fn index(&self, item: &T) -> Res<i64> {
        self.index_between(item, None, None)
    }
    pub fn index_between(&self, item: &T, start: Option<i64>, stop: Option<i64>) -> Res<i64> {
        let (a, b) = slice_range(start, stop, self.0.len());
        let at = self.0.get(a..b.max(a)).and_then(|part| part.iter().position(|x| x.py_eq(item)));
        at.map(|i| (a + i) as i64).ok_or_else(|| Exc::new("ValueError", "tuple.index(x): x not in tuple"))
    }
    pub fn count(&self, item: &T) -> i64 {
        self.0.iter().filter(|x| x.py_eq(item)).count() as i64
    }
    pub fn plus(&self, other: &Self) -> Self {
        Tup::new(self.0.iter().chain(other.0.iter()).cloned().collect())
    }
    pub fn times(&self, n: i64) -> Self {
        let mut out = Vec::new();
        for _ in 0..n.max(0) {
            out.extend(self.0.iter().cloned());
        }
        Tup::new(out)
    }
}

impl<T: Py> Py for Tup<T> {
    fn repr(&self) -> String {
        seq_repr("(", self.0.iter(), if self.0.len() == 1 { ",)" } else { ")" })
    }
    fn truthy(&self) -> bool {
        !self.0.is_empty()
    }
    fn py_eq(&self, other: &Self) -> bool {
        seq_eq(&self.0, &other.0)
    }
    fn py_hash(&self) -> u64 {
        self.0.iter().fold(self.0.len() as u64, |h, x| mix(h, x.py_hash()))
    }
    fn py_cmp(&self, other: &Self) -> Res<Ordering> {
        seq_cmp(&self.0, &other.0)
    }
    fn unhashed(&self) -> Option<String> {
        self.0.iter().find_map(T::unhashed)
    }
    fn to_value(&self) -> Value {
        Value::Tuple(Tup::new(self.0.iter().map(T::to_value).collect()))
    }
    fn into_value(self) -> Value {
        match Rc::try_unwrap(self.0) {
            Ok(items) => Value::Tuple(Tup::new(items.into_iter().map(T::into_value).collect())),
            Err(items) => Value::Tuple(Tup::new(items.iter().map(T::to_value).collect())),
        }
    }
    fn look(&self) -> Value {
        Value::Tuple(Tup::new(self.0.iter().map(T::look).collect()))
    }
    fn from_value(value: &Value) -> Res<Self> {
        match value {
            Value::Tuple(t) => Ok(Tup::new(t.0.iter().map(T::from_value).collect::<Res<Vec<T>>>()?)),
            _ => wrong_type("tuple", value),
        }
    }
    fn type_name(&self) -> String {
        "tuple".to_string()
    }
}

/// A Python list
pub struct List<T>(pub Rc<RefCell<Vec<T>>>);

impl<T> Clone for List<T> {
    fn clone(&self) -> Self {
        List(self.0.clone())
    }
}

/// Walks a list by position, so changes made during the loop are seen
pub struct ListIter<T> {
    list: List<T>,
    next: usize,
}

impl<T: Clone> Iterator for ListIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        let item = self.list.0.borrow().get(self.next).cloned();
        // once at the end it stays there, whatever is added later
        self.next = if item.is_some() { self.next + 1 } else { usize::MAX };
        item
    }
}

impl<T: Py> List<T> {
    pub fn new(items: Vec<T>) -> Self {
        List(Rc::new(RefCell::new(items)))
    }
    pub fn collect(items: impl Iterator<Item = T>) -> Self {
        List::new(items.collect())
    }
    pub fn to_vec(&self) -> Vec<T> {
        self.0.borrow().clone()
    }
    pub fn length(&self) -> i64 {
        self.0.borrow().len() as i64
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
    pub fn iter(&self) -> ListIter<T> {
        ListIter { list: self.clone(), next: 0 }
    }
    fn spot(&self, i: i64, what: &str) -> Res<usize> {
        index_in(i, self.0.borrow().len()).ok_or_else(|| Exc::new("IndexError", what))
    }
    pub fn at(&self, i: i64) -> Res<T> {
        let i = self.spot(i, "list index out of range")?;
        Ok(self.0.borrow()[i].clone())
    }
    pub fn put(&self, i: i64, value: T) -> Res<()> {
        let i = self.spot(i, "list assignment index out of range")?;
        self.0.borrow_mut()[i] = value;
        Ok(())
    }
    pub fn delete(&self, i: i64) -> Res<()> {
        let i = self.spot(i, "list assignment index out of range")?;
        self.0.borrow_mut().remove(i);
        Ok(())
    }
    pub fn delete_slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Res<()> {
        let mut items = self.0.borrow_mut();
        let mut picked = slice_indexes(start, stop, step, items.len())?;
        picked.sort_unstable();
        picked.into_iter().rev().for_each(|i| drop(items.remove(i)));
        Ok(())
    }
    pub fn slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Res<Self> {
        let items = self.0.borrow();
        let picked = slice_indexes(start, stop, step, items.len())?;
        Ok(List::new(picked.into_iter().map(|i| items[i].clone()).collect()))
    }
    pub fn put_slice(&self, start: Option<i64>, stop: Option<i64>, new: Vec<T>) {
        let (a, b) = slice_range(start, stop, self.0.borrow().len());
        self.0.borrow_mut().splice(a..b.max(a), new);
    }
    pub fn append(&self, item: T) {
        self.0.borrow_mut().push(item);
    }
    pub fn extend(&self, items: impl Iterator<Item = T>) {
        let items: Vec<T> = items.collect();
        self.0.borrow_mut().extend(items);
    }
    pub fn insert(&self, i: i64, item: T) {
        let i = clamp_index(i, self.0.borrow().len());
        self.0.borrow_mut().insert(i, item);
    }
    pub fn pop(&self) -> Res<T> {
        self.0.borrow_mut().pop().ok_or_else(|| Exc::new("IndexError", "pop from empty list"))
    }
    pub fn pop_at(&self, i: i64) -> Res<T> {
        let what = if self.is_empty() { "pop from empty list" } else { "pop index out of range" };
        let i = self.spot(i, what)?;
        Ok(self.0.borrow_mut().remove(i))
    }
    pub fn has(&self, item: &T) -> bool {
        self.0.borrow().iter().any(|x| x.py_eq(item))
    }
    pub fn index(&self, item: &T) -> Res<i64> {
        self.index_between(item, None, None)
    }
    pub fn index_between(&self, item: &T, start: Option<i64>, stop: Option<i64>) -> Res<i64> {
        let items = self.0.borrow();
        let (a, b) = slice_range(start, stop, items.len());
        let at = items.get(a..b.max(a)).and_then(|part| part.iter().position(|x| x.py_eq(item)));
        at.map(|i| (a + i) as i64).ok_or_else(|| Exc::new("ValueError", &format!("{} is not in list", item.repr())))
    }
    pub fn remove(&self, item: &T) -> Res<()> {
        let at = self.0.borrow().iter().position(|x| x.py_eq(item));
        let at = at.ok_or_else(|| Exc::new("ValueError", "list.remove(x): x not in list"))?;
        self.0.borrow_mut().remove(at);
        Ok(())
    }
    pub fn count(&self, item: &T) -> i64 {
        self.0.borrow().iter().filter(|x| x.py_eq(item)).count() as i64
    }
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    pub fn reverse(&self) {
        self.0.borrow_mut().reverse();
    }
    pub fn copy(&self) -> Self {
        List::new(self.to_vec())
    }
    pub fn plus(&self, other: &Self) -> Self {
        let mut items = self.to_vec();
        items.extend(other.0.borrow().iter().cloned());
        List::new(items)
    }
    pub fn times(&self, n: i64) -> Self {
        let items = self.to_vec();
        List::new((0..n.max(0)).flat_map(|_| items.iter().cloned()).collect())
    }
    pub fn sort(&self, reverse: bool) -> Res<()> {
        let sorted = sorted(self.to_vec().into_iter(), reverse)?;
        *self.0.borrow_mut() = sorted.to_vec();
        Ok(())
    }
    pub fn sort_by<K: Py>(&self, key: impl FnMut(T) -> Res<K>, reverse: bool) -> Res<()> {
        let sorted = sorted_by(self.to_vec().into_iter(), key, reverse)?;
        *self.0.borrow_mut() = sorted.to_vec();
        Ok(())
    }
    /// The same list with items of another type, for a list nothing else holds
    pub fn convert<U: Py>(self, change: impl FnMut(T) -> Res<U>) -> Res<List<U>> {
        let items = sole(self.0, "list").into_inner();
        Ok(List::new(items.into_iter().map(change).collect::<Res<Vec<U>>>()?))
    }
    /// The list itself, when its items are already of unknown type
    fn unknown(&self) -> Option<List<Value>> {
        (self as &dyn std::any::Any).downcast_ref::<List<Value>>().cloned()
    }
    pub fn repeat(&self, n: i64) {
        let items = self.times(n).to_vec();
        *self.0.borrow_mut() = items;
    }
}

impl<T: Py> Py for List<T> {
    fn repr(&self) -> String {
        show_once(&self.0, "[...]", || seq_repr("[", self.0.borrow().iter(), "]"))
    }
    fn truthy(&self) -> bool {
        !self.is_empty()
    }
    fn py_eq(&self, other: &Self) -> bool {
        self.same(other) || seq_eq(&self.0.borrow(), &other.0.borrow())
    }
    fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    fn py_cmp(&self, other: &Self) -> Res<Ordering> {
        seq_cmp(&self.0.borrow(), &other.0.borrow())
    }
    fn unhashed(&self) -> Option<String> {
        Some("list".to_string())
    }
    fn to_value(&self) -> Value {
        Value::List(self.unknown().unwrap_or_else(|| copied("list")))
    }
    fn into_value(self) -> Value {
        match self.unknown() {
            Some(list) => Value::List(list),
            None => Value::List(List::new(sole(self.0, "list").into_inner().into_iter().map(T::into_value).collect())),
        }
    }
    fn look(&self) -> Value {
        Value::List(self.unknown().unwrap_or_else(|| List::new(self.0.borrow().iter().map(T::look).collect())))
    }
    fn from_value(value: &Value) -> Res<Self> {
        let Value::List(list) = value else { return wrong_type("list", value) };
        match (list as &dyn std::any::Any).downcast_ref::<Self>() {
            Some(list) => Ok(list.clone()),
            None => copied("list"),
        }
    }
    fn type_name(&self) -> String {
        "list".to_string()
    }
}

/// `collections.deque`
pub struct Deque<T>(pub Rc<RefCell<VecDeque<T>>>, Rc<StdCell<usize>>);

impl<T> Clone for Deque<T> {
    fn clone(&self) -> Self {
        Deque(self.0.clone(), self.1.clone())
    }
}

impl<T: Py> Deque<T> {
    pub fn new(items: impl Iterator<Item = T>, limit: Option<i64>) -> Self {
        let limit = limit.map_or(usize::MAX, |n| n.max(0) as usize);
        let out = Deque(Rc::new(RefCell::new(VecDeque::new())), Rc::new(StdCell::new(limit)));
        out.extend(items);
        out
    }
    fn trim(&self, front: bool) {
        let mut items = self.0.borrow_mut();
        while items.len() > self.1.get() {
            if front { items.pop_front() } else { items.pop_back() };
        }
    }
    pub fn to_vec(&self) -> Vec<T> {
        self.0.borrow().iter().cloned().collect()
    }
    pub fn length(&self) -> i64 {
        self.0.borrow().len() as i64
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
    pub fn iter(&self) -> std::vec::IntoIter<T> {
        self.to_vec().into_iter()
    }
    pub fn at(&self, i: i64) -> Res<T> {
        let items = self.0.borrow();
        let i = index_in(i, items.len()).ok_or_else(|| Exc::new("IndexError", "deque index out of range"))?;
        Ok(items[i].clone())
    }
    pub fn put(&self, i: i64, value: T) -> Res<()> {
        let mut items = self.0.borrow_mut();
        let i = index_in(i, items.len()).ok_or_else(|| Exc::new("IndexError", "deque index out of range"))?;
        items[i] = value;
        Ok(())
    }
    pub fn append(&self, item: T) {
        self.0.borrow_mut().push_back(item);
        self.trim(true);
    }
    pub fn appendleft(&self, item: T) {
        self.0.borrow_mut().push_front(item);
        self.trim(false);
    }
    pub fn extend(&self, items: impl Iterator<Item = T>) {
        items.collect::<Vec<T>>().into_iter().for_each(|item| self.append(item));
    }
    pub fn pop(&self) -> Res<T> {
        self.0.borrow_mut().pop_back().ok_or_else(|| Exc::new("IndexError", "pop from an empty deque"))
    }
    pub fn popleft(&self) -> Res<T> {
        self.0.borrow_mut().pop_front().ok_or_else(|| Exc::new("IndexError", "pop from an empty deque"))
    }
    pub fn has(&self, item: &T) -> bool {
        self.0.borrow().iter().any(|x| x.py_eq(item))
    }
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    pub fn copy(&self) -> Self {
        Deque(Rc::new(RefCell::new(self.0.borrow().clone())), Rc::new(StdCell::new(self.1.get())))
    }
    pub fn unshared(self) -> Self {
        if Rc::strong_count(&self.0) > 1 {
            copied("deque");
        }
        self
    }
    fn unknown(&self) -> Option<Deque<Value>> {
        (self as &dyn std::any::Any).downcast_ref::<Deque<Value>>().cloned()
    }
    fn remade(&self, items: impl Iterator<Item = Value>) -> Value {
        let out = Deque(Rc::new(RefCell::new(items.collect())), Rc::new(StdCell::new(self.1.get())));
        Value::Deque(out)
    }
    pub fn reverse(&self) {
        self.0.borrow_mut().make_contiguous().reverse();
    }
    pub fn rotate(&self, n: i64) {
        let mut items = self.0.borrow_mut();
        let len = items.len() as i64;
        if len > 0 {
            items.rotate_right(n.rem_euclid(len) as usize);
        }
    }
}

impl<T: Py> Py for Deque<T> {
    fn repr(&self) -> String {
        let close = match self.1.get() {
            usize::MAX => "])".to_string(),
            limit => format!("], maxlen={limit})"),
        };
        show_once(&self.0, "[...]", || seq_repr("deque([", self.0.borrow().iter(), &close))
    }
    fn truthy(&self) -> bool {
        !self.is_empty()
    }
    fn py_eq(&self, other: &Self) -> bool {
        seq_eq(&self.to_vec(), &other.to_vec())
    }
    fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    fn unhashed(&self) -> Option<String> {
        Some("collections.deque".to_string())
    }
    fn to_value(&self) -> Value {
        Value::Deque(self.unknown().unwrap_or_else(|| copied("deque")))
    }
    fn into_value(self) -> Value {
        if let Some(deque) = self.unknown() {
            return Value::Deque(deque);
        }
        let limit = self.1.get();
        let items = sole(self.0, "deque").into_inner().into_iter().map(T::into_value).collect();
        Value::Deque(Deque(Rc::new(RefCell::new(items)), Rc::new(StdCell::new(limit))))
    }
    fn look(&self) -> Value {
        match self.unknown() {
            Some(deque) => Value::Deque(deque),
            None => self.remade(self.0.borrow().iter().map(T::look)),
        }
    }
    fn from_value(value: &Value) -> Res<Self> {
        let Value::Deque(deque) = value else { return wrong_type("deque", value) };
        match (deque as &dyn std::any::Any).downcast_ref::<Self>() {
            Some(deque) => Ok(deque.clone()),
            None => copied("deque"),
        }
    }
    fn type_name(&self) -> String {
        "collections.deque".to_string()
    }
}

thread_local! {
    /// The exceptions being handled now, each with the generator that handles it
    /// (0 for none), the newest last
    static HANDLED: RefCell<Vec<(u64, u64, Exc)>> = const { RefCell::new(Vec::new()) };
    /// The generators that are running now, the innermost last
    static ACTIVE: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// One count for all threads, as a generator can pass from one to another
static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn serial() -> u64 {
    SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Let go of what this thread still records as being handled: a generator left
/// inside an `except` block keeps its record, which refers to shared values
pub fn forget_handled() {
    let old = HANDLED.with(|h| std::mem::take(&mut *h.borrow_mut()));
    drop(old);
}

/// Held while an `except` block or a `finally` runs for an exception
pub struct Handling(u64);

impl Handling {
    pub fn new(exc: &Exc) -> Handling {
        let id = serial();
        let generator = ACTIVE.with(|a| a.borrow().last().copied()).unwrap_or(0);
        HANDLED.with(|h| h.borrow_mut().push((id, generator, exc.clone())));
        Handling(id)
    }
}

impl Drop for Handling {
    fn drop(&mut self) {
        let _ = HANDLED.try_with(|h| h.borrow_mut().retain(|(id, _, _)| *id != self.0));
    }
}

/// What a `raise` with nothing named raises in a function an `except` block called
pub fn reraised() -> Exc {
    // what a suspended generator handles is not seen outside it, and what a
    // running one handles comes before what its caller does
    let current = ACTIVE.with(|active| {
        let active = active.borrow();
        let depth = |generator: u64| match generator {
            0 => Some(0),
            g => active.iter().position(|a| *a == g).map(|i| i + 1),
        };
        HANDLED.with(|h| {
            let handled = h.borrow();
            let seen = handled.iter().filter_map(|(id, generator, exc)| Some(((depth(*generator)?, *id), exc)));
            seen.max_by_key(|(at, _)| *at).map(|(_, exc)| exc.clone())
        })
    });
    current.unwrap_or_else(|| Exc::new("RuntimeError", "No active exception to reraise"))
}

/// The result of `iter(...)` or of calling a generator function
pub struct Iter<T>(Rc<RefCell<Source<T>>>);

enum Source<T> {
    Ready(std::vec::IntoIter<T>),
    /// A generator function: runs as far as its next `yield` when asked
    Running(Box<dyn FnMut() -> Res<Option<T>>>),
}

/// Where a generator function leaves each value it yields
pub struct Yield<T>(Rc<StdCell<Option<T>>>, Rc<StdCell<bool>>);

impl<T> Yield<T> {
    pub fn give(&self, value: T) -> Pause {
        self.0.set(Some(value));
        Pause(false, self.1.clone())
    }
}

/// Stops the generator once, so the value can be taken
pub struct Pause(bool, Rc<StdCell<bool>>);

impl std::future::Future for Pause {
    type Output = Res<()>;
    fn poll(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Res<()>> {
        if self.0 {
            // `yield` raises GeneratorExit when nothing will ask for more
            std::task::Poll::Ready(if self.1.get() { Err(Exc::with_args("GeneratorExit", Vec::new())) } else { Ok(()) })
        } else {
            self.0 = true;
            std::task::Poll::Pending
        }
    }
}

thread_local! {
    /// An exception raised by a generator inside a `for` loop, until the loop ends
    static PENDING: RefCell<Option<Exc>> = const { RefCell::new(None) };
}

/// Raise what stopped a generator inside the loop that has just ended
pub fn pending() -> Res<()> {
    PENDING.with(|p| p.borrow_mut().take()).map_or(Ok(()), Err)
}

impl<T> Clone for Iter<T> {
    fn clone(&self) -> Self {
        Iter(self.0.clone())
    }
}

/// A generator that has started is closed when it is dropped, as Python does,
/// so that its `finally` and `with` blocks run
struct Running<F: std::future::Future<Output = Res<()>>> {
    future: Option<std::pin::Pin<Box<F>>>,
    closing: Rc<StdCell<bool>>,
    started: bool,
    frame: u64,
}

impl<F: std::future::Future<Output = Res<()>>> Running<F> {
    fn resume(&mut self) -> Option<std::task::Poll<Res<()>>> {
        let future = self.future.as_mut()?;
        self.started = true;
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let entered = ACTIVE.try_with(|a| a.borrow_mut().push(self.frame)).is_ok();
        let polled = future.as_mut().poll(&mut context);
        if entered {
            let _ = ACTIVE.try_with(|a| a.borrow_mut().pop());
        }
        if polled.is_ready() {
            self.future = None;
        }
        Some(polled)
    }
}

impl<F: std::future::Future<Output = Res<()>>> Drop for Running<F> {
    fn drop(&mut self) {
        if !self.started || self.future.is_none() || std::thread::panicking() {
            return;
        }
        let Ok(waiting) = PENDING.try_with(|p| p.borrow_mut().take()) else { return };
        self.closing.set(true);
        if let Some(std::task::Poll::Ready(Err(exc))) = self.resume() {
            if !exc.is("GeneratorExit") {
                eprintln!("Exception ignored in a closed generator: {}", exc.class());
            }
        }
        let _ = PENDING.try_with(|p| *p.borrow_mut() = waiting);
    }
}

impl<T: 'static> Iter<T> {
    pub fn generator<F>(body: impl FnOnce(Yield<T>) -> F) -> Self
    where
        F: std::future::Future<Output = Res<()>> + 'static,
    {
        let slot = Rc::new(StdCell::new(None));
        let closing = Rc::new(StdCell::new(false));
        let future = Some(Box::pin(body(Yield(slot.clone(), closing.clone()))));
        let mut running = Running { future, closing, started: false, frame: serial() };
        let step = move || match running.resume() {
            None => Ok(None),
            Some(std::task::Poll::Pending) => Ok(slot.take()),
            Some(std::task::Poll::Ready(end)) => end.map(|()| None),
        };
        Iter(Rc::new(RefCell::new(Source::Running(Box::new(step)))))
    }
}

impl<T: 'static> Iter<T> {
    /// Walks something as it is asked, so that changes to it are seen
    pub fn over<I: Iterator<Item = T> + 'static>(mut items: I) -> Self {
        // one that is an iterator already stays itself, errors and all
        if let Some(same) = (&items as &dyn std::any::Any).downcast_ref::<Iter<T>>() {
            return same.clone();
        }
        Iter::from_fn(move || Ok(items.next()))
    }
    /// What `map`, `zip` and the like give: unlike a generator, it can still be
    /// asked again after it has raised
    pub fn from_fn(step: impl FnMut() -> Res<Option<T>> + 'static) -> Self {
        Iter(Rc::new(RefCell::new(Source::Running(Box::new(step)))))
    }
}

impl<T> Iter<T> {
    /// The next value, or `None` at the end
    pub fn step(&self) -> Res<Option<T>> {
        let Ok(mut source) = self.0.try_borrow_mut() else { return Err(Exc::new("ValueError", "generator already executing")) };
        match &mut *source {
            Source::Ready(items) => Ok(items.next()),
            Source::Running(step) => step(),
        }
    }
    pub fn unshared(self) -> Self {
        if Rc::strong_count(&self.0) > 1 {
            copied("generator");
        }
        self
    }
    /// Everything that is left
    pub fn rest(&self) -> Res<Vec<T>> {
        let mut out = Vec::new();
        while let Some(value) = self.step()? {
            out.push(value);
        }
        Ok(out)
    }
}

impl<T: 'static> Iter<T> {
    /// The same iterator seen as one of another type
    pub fn convert<U: 'static>(&self, each: impl Fn(T) -> Res<U> + 'static) -> Iter<U> {
        let from = self.clone();
        Iter::from_fn(move || from.step()?.map(&each).transpose())
    }
}

impl<T: Py> Iter<T> {
    pub fn new(items: impl Iterator<Item = T>) -> Self {
        Iter(Rc::new(RefCell::new(Source::Ready(items.collect::<Vec<T>>().into_iter()))))
    }
}

impl<T> Iterator for Iter<T> {
    type Item = T;
    /// For loops only: an exception ends the loop and `pending()` raises it
    fn next(&mut self) -> Option<T> {
        match self.step() {
            Ok(value) => value,
            Err(exc) => {
                PENDING.with(|p| *p.borrow_mut() = Some(exc));
                None
            }
        }
    }
}

/// `itertools.islice`: takes no more from the source than is asked for
pub fn islice<I: Iterator>(items: I, start: i64, stop: Option<i64>, step: i64) -> Res<std::iter::StepBy<std::iter::Take<std::iter::Skip<I>>>> {
    if start < 0 || stop.is_some_and(|s| s < 0) || step < 1 {
        return Err(Exc::new("ValueError", "Indices for islice() must be None or an integer: 0 <= x <= sys.maxsize."));
    }
    let count = stop.map_or(usize::MAX, |s| (s - start).max(0) as usize);
    Ok(items.skip(start as usize).take(count).step_by(step as usize))
}

/// `next(iterator)`
pub fn next<T>(item: Option<T>) -> Res<T> {
    item.ok_or_else(|| Exc::with_args("StopIteration", Vec::new()))
}

impl<T: Py> Py for Iter<T> {
    fn repr(&self) -> String {
        "<iterator>".to_string()
    }
    fn py_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    fn to_value(&self) -> Value {
        // the same source: what one takes, the other no longer gets
        match (self as &dyn std::any::Any).downcast_ref::<Iter<Value>>() {
            Some(iter) => Value::Iter(iter.clone()),
            None => Value::Iter(self.convert(|x| Ok(x.into_value()))),
        }
    }
    fn from_value(value: &Value) -> Res<Self> {
        // an item of the wrong type ends the program: a loop over this may not
        // look for what was raised
        if let Value::Iter(iter) = value {
            return Ok(match (iter as &dyn std::any::Any).downcast_ref::<Self>() {
                Some(iter) => iter.clone(),
                None => iter.convert(|x| Ok(must(T::from_value(&x)))),
            });
        }
        let items = value.iter()?;
        Ok(Iter::over(items.map(|x| must(T::from_value(&x)))))
    }
    fn type_name(&self) -> String {
        "generator".to_string()
    }
}

// ------------------------------------------- dictionaries and sets ----

struct Key<K>(K, u64);

impl<K> std::hash::Hash for Key<K> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.1);
    }
}
impl<K: Py> PartialEq for Key<K> {
    fn eq(&self, other: &Self) -> bool {
        self.1 == other.1 && self.0.py_eq(&other.0)
    }
}
impl<K: Py> Eq for Key<K> {}

/// Keys arrive already hashed
#[derive(Default, Clone)]
struct PassHash(u64);
impl std::hash::Hasher for PassHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {}
    fn write_u64(&mut self, h: u64) {
        self.0 = h ^ (h >> 32);
    }
}

/// What a `defaultdict` makes for a key it lacks, after how that maker prints
type Maker<V> = (&'static str, Option<Rc<dyn Fn() -> Res<V>>>);

/// Stands where a maker's print does in a `Counter`, whose maker makes the 0
const COUNTER: &str = "Counter";

/// Keeps keys in the order they were added
pub struct Table<K, V> {
    missing: Option<Maker<V>>,
    spots: HashMap<Key<K>, usize, std::hash::BuildHasherDefault<PassHash>>,
    entries: Vec<Option<(K, V)>>,
    /// Counts the times entries have moved, which a walk over them cannot follow
    moves: usize,
}

impl<K: Py, V: Clone> Table<K, V> {
    fn new() -> Self {
        Table { missing: None, spots: HashMap::default(), entries: Vec::new(), moves: 0 }
    }
    fn key(key: &K) -> Key<K> {
        Key(key.clone(), key.py_hash())
    }
    fn get(&self, key: &K) -> Option<&V> {
        let spot = *self.spots.get(&Self::key(key))?;
        self.entries[spot].as_ref().map(|(_, v)| v)
    }
    fn insert(&mut self, key: K, value: V) {
        let hashed = Self::key(&key);
        if let Some(spot) = self.spots.get(&hashed) {
            if let Some(entry) = &mut self.entries[*spot] {
                entry.1 = value;
            }
            return;
        }
        self.spots.insert(hashed, self.entries.len());
        self.entries.push(Some((key, value)));
    }
    fn remove(&mut self, key: &K) -> Option<(K, V)> {
        let spot = self.spots.remove(&Self::key(key))?;
        let gone = self.entries[spot].take();
        if self.entries.len() > 16 && self.spots.len() * 2 < self.entries.len() {
            self.entries.retain(Option::is_some);
            self.moves += 1;
            for (i, entry) in self.entries.iter().enumerate() {
                if let Some((k, _)) = entry {
                    self.spots.insert(Self::key(k), i);
                }
            }
        }
        gone
    }
    fn len(&self) -> usize {
        self.spots.len()
    }
    fn iter(&self) -> impl DoubleEndedIterator<Item = &(K, V)> {
        self.entries.iter().flatten()
    }
}

/// A Python dictionary
pub struct Dict<K, V>(pub Rc<RefCell<Table<K, V>>>);

impl<K, V> Clone for Dict<K, V> {
    fn clone(&self) -> Self {
        Dict(self.0.clone())
    }
}

impl<K: Py, V: Py> Dict<K, V> {
    fn unknown(&self) -> Option<Dict<Value, Value>> {
        (self as &dyn std::any::Any).downcast_ref::<Dict<Value, Value>>().cloned()
    }
    pub fn new(items: Vec<(K, V)>) -> Self {
        Dict::collect(items.into_iter())
    }
    pub fn collect(items: impl Iterator<Item = (K, V)>) -> Self {
        let mut table = Table::new();
        items.for_each(|(k, v)| table.insert(k, v));
        Dict(Rc::new(RefCell::new(table)))
    }
    /// `collect` where a key may have no hash
    pub fn gather(items: impl Iterator<Item = (K, V)>) -> Res<Self> {
        let dict = Dict::new(Vec::new());
        for (k, v) in items {
            dict.put(key(k)?, v);
        }
        Ok(dict)
    }
    pub fn length(&self) -> i64 {
        self.0.borrow().len() as i64
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().len() == 0
    }
    /// `d[key]`, which a `defaultdict` fills in when it has nothing there
    pub fn at(&self, key: &K) -> Res<V> {
        key_ref(key)?;
        if let Some(found) = self.get(key) {
            return Ok(found);
        }
        let Some((shown, Some(make))) = self.0.borrow().missing.clone() else {
            return Err(Exc::with_args("KeyError", vec![key.to_value()]));
        };
        let value = make()?;
        if shown != COUNTER {
            self.put(key.clone(), value.clone());
        }
        Ok(value)
    }
    /// `defaultdict(make)`
    pub fn defaulting(shown: &'static str, make: impl Fn() -> Res<V> + 'static) -> Self {
        let dict = Dict::new(Vec::new());
        dict.0.borrow_mut().missing = Some((shown, Some(Rc::new(make))));
        dict
    }
    /// `defaultdict()`: nothing to make, so a missing key stays missing
    pub fn defaulting_nothing() -> Self {
        let dict = Dict::new(Vec::new());
        dict.0.borrow_mut().missing = Some(("None", None));
        dict
    }
    pub fn is_defaulting(&self) -> bool {
        self.0.borrow().missing.is_some() && !self.is_counter()
    }
    /// `a | b`: a defaultdict when either side is one
    pub fn merged(&self, other: &Self) -> Self {
        let dict = Dict::collect(self.items().chain(other.items()));
        // a Counter makes a Counter only with another one
        let maker = |d: &Self| if d.is_counter() { None } else { d.0.borrow().missing.clone() };
        let missing = maker(self).or_else(|| maker(other));
        dict.0.borrow_mut().missing = missing;
        dict
    }
    pub fn get(&self, key: &K) -> Option<V> {
        self.0.borrow().get(key).cloned()
    }
    pub fn get_or(&self, key: &K, other: V) -> V {
        self.get(key).unwrap_or(other)
    }
    pub fn put(&self, key: K, value: V) {
        self.0.borrow_mut().insert(key, value);
    }
    pub fn has(&self, key: &K) -> bool {
        self.0.borrow().get(key).is_some()
    }
    pub fn delete(&self, key: &K) -> Res<()> {
        let gone = self.pop(key).map(|_| ());
        if self.is_counter() { Ok(()) } else { gone }
    }
    pub fn pop(&self, key: &K) -> Res<V> {
        key_ref(key)?;
        let gone = self.0.borrow_mut().remove(key);
        gone.map(|(_, v)| v).ok_or_else(|| Exc::with_args("KeyError", vec![key.to_value()]))
    }
    pub fn pop_or(&self, key: &K, other: V) -> V {
        self.0.borrow_mut().remove(key).map_or(other, |(_, v)| v)
    }
    pub fn popitem(&self) -> Res<(K, V)> {
        let last = self.0.borrow().iter().next_back().map(|(k, _)| k.clone());
        let last = last.ok_or_else(|| Exc::new("KeyError", "popitem(): dictionary is empty"))?;
        self.0.borrow_mut().remove(&last).ok_or_else(|| Exc::new("KeyError", "popitem()"))
    }
    pub fn setdefault(&self, key: K, value: V) -> V {
        if let Some(found) = self.get(&key) {
            return found;
        }
        self.put(key, value.clone());
        value
    }
    pub fn iter(&self) -> std::vec::IntoIter<K> {
        self.0.borrow().iter().map(|(k, _)| k.clone()).collect::<Vec<K>>().into_iter()
    }
    pub fn values(&self) -> std::vec::IntoIter<V> {
        self.0.borrow().iter().map(|(_, v)| v.clone()).collect::<Vec<V>>().into_iter()
    }
    pub fn items(&self) -> std::vec::IntoIter<(K, V)> {
        self.0.borrow().iter().cloned().collect::<Vec<(K, V)>>().into_iter()
    }
    /// `d.update(mapping)`, which adds the numbers up in a `Counter`
    pub fn update(&self, items: impl Iterator<Item = (K, V)>) {
        let items: Vec<(K, V)> = items.collect();
        if self.is_counter() {
            return self.count_all("+", items.into_iter()).unwrap_or_else(|_| cannot("adding these counts to a Counter"));
        }
        items.into_iter().for_each(|(k, v)| self.put(k, v));
    }
    /// `d.update(pairs)`, each of which a `Counter` would count as one key
    pub fn update_pairs(&self, items: impl Iterator<Item = (K, V)>) {
        if self.is_counter() {
            cannot("counting pairs in a Counter that came here as a dict");
        }
        self.update(items);
    }
    pub fn clear(&self) {
        let mut table = self.0.borrow_mut();
        let (moves, missing) = (table.moves + 1, table.missing.take());
        *table = Table { moves, missing, ..Table::new() };
    }
    pub fn copy(&self) -> Self {
        let copy = Dict::collect(self.items());
        copy.0.borrow_mut().missing = self.0.borrow().missing.clone();
        copy
    }
    pub fn walk(&self) -> Iter<K> {
        self.walking(|k, _| k.clone())
    }
    pub fn walk_values(&self) -> Iter<V> {
        self.walking(|_, v| v.clone())
    }
    pub fn walk_items(&self) -> Iter<(K, V)> {
        self.walking(|k, v| (k.clone(), v.clone()))
    }
    /// What a `for` loop walks: it sees values as they are when it gets there,
    /// and raises as Python does when keys have come or gone
    fn walking<T: 'static>(&self, take: impl Fn(&K, &V) -> T + 'static) -> Iter<T> {
        let dict = self.clone();
        let (size, moves) = (self.0.borrow().len(), self.0.borrow().moves);
        let (mut at, mut left, mut done) = (0, size, false);
        Iter::from_fn(move || {
            if done {
                return Ok(None);
            }
            let table = dict.0.borrow();
            if table.len() != size {
                return Err(Exc::new("RuntimeError", "dictionary changed size during iteration"));
            }
            if table.moves != moves {
                cannot("replacing keys of a dict while looping over it");
            }
            while let Some(entry) = table.entries.get(at) {
                at += 1;
                if let Some((k, v)) = entry {
                    if left == 0 {
                        return Err(Exc::new("RuntimeError", "dictionary keys changed during iteration"));
                    }
                    left -= 1;
                    return Ok(Some(take(k, v)));
                }
            }
            done = true;
            Ok(None)
        })
    }
    pub fn convert<A: Py, B: Py>(&self, change: impl FnMut((K, V)) -> Res<(A, B)>) -> Res<Dict<A, B>> {
        if self.0.borrow().missing.is_some() {
            cannot("using a defaultdict or Counter as a dict of another type");
        }
        Ok(Dict::new(self.items().map(change).collect::<Res<Vec<(A, B)>>>()?))
    }

    // `Counter`: a dict whose counts of what it lacks are 0

    pub fn counting(zero: V) -> Self {
        let dict = Dict::new(Vec::new());
        dict.0.borrow_mut().missing = Some((COUNTER, Some(Rc::new(move || Ok(zero.clone())))));
        dict
    }
    pub fn is_counter(&self) -> bool {
        self.0.borrow().missing.as_ref().is_some_and(|(shown, _)| *shown == COUNTER)
    }
    /// A plain dict may come where a `Counter` is used as one
    fn only_counter(&self, method: &str) -> Res<()> {
        let class = if self.is_defaulting() { "collections.defaultdict" } else { "dict" };
        if self.is_counter() { Ok(()) } else { Err(no_attribute(class, method)) }
    }
    fn arithmetic(op: &str, a: &V, b: &V) -> Res<V> {
        V::from_value(&binary(op, &a.to_value(), &b.to_value())?)
    }
    fn is_positive(count: &V) -> Res<bool> {
        gt(&count.to_value(), &Value::Int(0))
    }
    /// Add or take away the counts of a mapping
    pub fn count_all(&self, op: &str, items: impl Iterator<Item = (K, V)>) -> Res<()> {
        if !self.is_counter() {
            // a plain dict where a Counter may come: `update` replaces
            if op == "-" {
                self.only_counter("subtract")?;
            }
            items.collect::<Vec<(K, V)>>().into_iter().for_each(|(k, v)| self.put(k, v));
            return Ok(());
        }
        let fresh = op == "+" && self.is_empty();
        for (key, count) in items.collect::<Vec<(K, V)>>() {
            let count = match op {
                _ if fresh => count,
                "+" => Self::arithmetic(op, &count, &self.at(&key)?)?,
                _ => Self::arithmetic(op, &self.at(&key)?, &count)?,
            };
            self.put(key, count);
        }
        Ok(())
    }
    /// Add or take away one for each key
    pub fn count_each(&self, op: &str, keys: impl Iterator<Item = K>) -> Res<()> {
        if !self.is_counter() {
            if op == "-" {
                self.only_counter("subtract")?;
            }
            cannot("counting into a dict that is not a Counter");
        }
        keys.into_iter().try_for_each(|key| self.count_one(op, key))
    }
    pub fn count_one(&self, op: &str, key: K) -> Res<()> {
        if !self.is_counter() {
            cannot("counting into a dict that is not a Counter");
        }
        let count = Self::arithmetic(op, &self.at(&key)?, &V::from_value(&Value::Int(1))?)?;
        self.put(key, count);
        Ok(())
    }
    /// The same from a value only known at run time: a mapping or keys
    pub fn count_value(&self, op: &str, from: &Value, mut key: impl FnMut(Value) -> Res<K>) -> Res<()> {
        match from {
            Value::None if self.is_counter() => Ok(()),
            Value::Dict(dict) => {
                let items = dict.items().map(|(k, v)| Ok((key(k)?, V::from_value(&v)?))).collect::<Res<Vec<(K, V)>>>()?;
                self.count_all(op, items.into_iter())
            }
            _ => {
                self.count_each(op, std::iter::empty())?;
                let keys = from.walker()?;
                while let Some(next) = keys.step()? {
                    self.count_one(op, key(next)?)?;
                }
                Ok(())
            }
        }
    }
    /// Highest count first; equal ones stay in the order they were added
    pub fn most_common(&self, most: Option<i64>) -> Res<List<(K, V)>> {
        self.only_counter("most_common")?;
        let all = sorted_by(self.items(), |(_, count)| Ok(count), true)?;
        let most = most.map_or(usize::MAX, |n| n.max(0) as usize);
        Ok(List::collect(all.iter().take(most)))
    }
    pub fn elements(&self) -> Res<Iter<K>> {
        self.only_counter("elements")?;
        let (items, mut key, mut left) = (self.walk_items(), None, 0);
        Ok(Iter::from_fn(move || {
            while left <= 0 {
                let Some((next, count)) = items.step()? else { return Ok(None) };
                let whole = i64::from_value(&count.to_value());
                let refused = |_| Exc::new("TypeError", &format!("'{}' object cannot be interpreted as an integer", type_name(&count)));
                (key, left) = (Some(next), whole.map_err(refused)?);
            }
            left -= 1;
            Ok(key.clone())
        }))
    }
    pub fn total(&self) -> Res<V> {
        self.only_counter("total")?;
        V::from_value(&sum_value(self.items().map(|(_, count)| count.to_value()), Value::Int(0))?)
    }
    /// `a + b`, `a - b`, `a | b` and `a & b`, which keep only counts above 0
    pub fn counted(&self, op: &str, other: &Self) -> Res<Self> {
        if !self.is_counter() || !other.is_counter() {
            if op == "|" {
                return Ok(self.merged(other));
            }
            return Err(Exc::new("TypeError", &format!("unsupported operand type(s) for {op}: '{}' and '{}'", class_name(self), class_name(other))));
        }
        let zero = V::from_value(&Value::Int(0))?;
        let out = Dict::counting(zero.clone());
        for (key, a) in self.items() {
            let b = other.at(&key)?;
            let count = match op {
                "+" | "-" => Self::arithmetic(op, &a, &b)?,
                "|" => if lt(&a, &b)? { b } else { a },
                _ => if lt(&a, &b)? { a } else { b },
            };
            if Self::is_positive(&count)? {
                out.put(key, count);
            }
        }
        for (key, b) in other.items() {
            if op == "&" || self.has(&key) {
                continue;
            }
            let count = if op == "-" { Self::arithmetic("-", &zero, &b)? } else { b };
            if Self::is_positive(&count)? {
                out.put(key, count);
            }
        }
        Ok(out)
    }
    /// `a <op>= b`, which changes `a` itself
    pub fn combine(&self, op: &str, other: &Self) -> Res<()> {
        if !self.is_counter() {
            if op == "|" {
                self.update(other.items());
                return Ok(());
            }
            return Err(Exc::new("TypeError", &format!("unsupported operand type(s) for {op}=: '{}' and '{}'", class_name(self), class_name(other))));
        }
        let theirs = if op == "&" { self.items() } else { other.items() };
        for (key, b) in theirs {
            let (a, b) = if op == "&" { (b, other.at(&key)?) } else { (self.at(&key)?, b) };
            match op {
                "+" | "-" => self.put(key, Self::arithmetic(op, &a, &b)?),
                "|" if lt(&a, &b)? => self.put(key, b),
                "&" if lt(&b, &a)? => self.put(key, b),
                _ => {}
            }
        }
        for (key, count) in self.items() {
            if !Self::is_positive(&count)? {
                self.pop(&key)?;
            }
        }
        Ok(())
    }
}

impl<K: Py, V: Py> Py for Dict<K, V> {
    /// A `Counter` is below another when none of its counts is above the other's
    fn py_rich(&self, op: Cmp, other: &Self) -> Res<bool> {
        if !self.is_counter() || !other.is_counter() {
            return Err(op.refused(&class_name(self), &class_name(other)));
        }
        let (small, big, strict) = match op {
            Cmp::Lt => (self, other, true),
            Cmp::Le => (self, other, false),
            Cmp::Gt => (other, self, true),
            Cmp::Ge => (other, self, false),
        };
        for key in small.iter().chain(big.iter()) {
            if !le(&small.at(&key)?, &big.at(&key)?)? {
                return Ok(false);
            }
        }
        Ok(!strict || !small.py_eq(big))
    }
    fn repr(&self) -> String {
        if self.is_counter() {
            if self.is_empty() {
                return "Counter()".to_string();
            }
            return show_once(&self.0, "...", || {
                let items = self.most_common(None).map_or_else(|_| self.items().collect(), |sorted| sorted.to_vec());
                let parts: Vec<String> = items.iter().map(|(k, v)| format!("{}: {}", k.repr(), v.repr())).collect();
                format!("Counter({{{}}})", parts.join(", "))
            });
        }
        let entries = show_once(&self.0, "{...}", || {
            let table = self.0.borrow();
            let parts: Vec<String> = table.iter().map(|(k, v)| format!("{}: {}", k.repr(), v.repr())).collect();
            format!("{{{}}}", parts.join(", "))
        });
        match &self.0.borrow().missing {
            Some((shown, _)) => format!("defaultdict({shown}, {entries})"),
            None => entries,
        }
    }
    fn type_repr(&self) -> String {
        match &self.0.borrow().missing {
            Some((COUNTER, _)) => "collections.Counter".to_string(),
            Some(_) => "collections.defaultdict".to_string(),
            None => self.type_name(),
        }
    }
    fn truthy(&self) -> bool {
        !self.is_empty()
    }
    fn py_eq(&self, other: &Self) -> bool {
        // between two Counters, what one lacks is the same as a count of 0
        if self.is_counter() && other.is_counter() {
            return self.iter().chain(other.iter()).all(|k| matches!((self.at(&k), other.at(&k)), (Ok(a), Ok(b)) if a.py_eq(&b)));
        }
        let table = self.0.borrow();
        table.len() == other.0.borrow().len()
            && table.iter().all(|(k, v)| other.0.borrow().get(k).is_some_and(|w| v.py_eq(w)))
    }
    fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    fn unhashed(&self) -> Option<String> {
        Some(if self.is_counter() { "Counter".to_string() } else { self.type_repr() })
    }
    fn to_value(&self) -> Value {
        Value::Dict(self.unknown().unwrap_or_else(|| copied("dict")))
    }
    fn into_value(self) -> Value {
        if let Some(dict) = self.unknown() {
            return Value::Dict(dict);
        }
        let table = sole(self.0, "dict").into_inner();
        let dict = Dict::collect(table.entries.into_iter().flatten().map(|(k, v)| (k.into_value(), v.into_value())));
        dict.0.borrow_mut().missing = table.missing.map(of_unknown_type);
        Value::Dict(dict)
    }
    fn look(&self) -> Value {
        Value::Dict(self.unknown().unwrap_or_else(|| {
            let dict = Dict::collect(self.items().map(|(k, v)| (k.look(), v.look())));
            dict.0.borrow_mut().missing = self.0.borrow().missing.clone().map(of_unknown_type);
            dict
        }))
    }
    fn from_value(value: &Value) -> Res<Self> {
        let Value::Dict(dict) = value else { return wrong_type("dict", value) };
        match (dict as &dyn std::any::Any).downcast_ref::<Self>() {
            Some(dict) => Ok(dict.clone()),
            None => copied("dict"),
        }
    }
    fn type_name(&self) -> String {
        "dict".to_string()
    }
}

/// The same maker for a dictionary whose values are of unknown type
fn of_unknown_type<V: Py>((shown, make): Maker<V>) -> Maker<Value> {
    let make = make.map(|make| Rc::new(move || make().map(Py::into_value)) as Rc<dyn Fn() -> Res<Value>>);
    (shown, make)
}

/// A Python set
pub struct Set<T>(pub Rc<RefCell<Table<T, ()>>>);

impl<T> Clone for Set<T> {
    fn clone(&self) -> Self {
        Set(self.0.clone())
    }
}

impl<T: Py> Set<T> {
    pub fn collect(items: impl Iterator<Item = T>) -> Self {
        let mut table = Table::new();
        items.for_each(|k| table.insert(k, ()));
        Set(Rc::new(RefCell::new(table)))
    }
    /// `collect` where an item may have no hash
    pub fn gather(items: impl Iterator<Item = T>) -> Res<Self> {
        let set = Set::new(Vec::new());
        for item in items {
            set.add(key(item)?);
        }
        Ok(set)
    }
    pub fn new(items: Vec<T>) -> Self {
        Set::collect(items.into_iter())
    }
    pub fn length(&self) -> i64 {
        self.0.borrow().len() as i64
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().len() == 0
    }
    pub fn iter(&self) -> std::vec::IntoIter<T> {
        self.0.borrow().iter().map(|(k, _)| k.clone()).collect::<Vec<T>>().into_iter()
    }
    pub fn has(&self, item: &T) -> bool {
        self.0.borrow().get(item).is_some()
    }
    pub fn add(&self, item: T) {
        self.0.borrow_mut().insert(item, ());
    }
    pub fn discard(&self, item: &T) {
        self.0.borrow_mut().remove(item);
    }
    pub fn remove(&self, item: &T) -> Res<()> {
        key_ref(item)?;
        let gone = self.0.borrow_mut().remove(item);
        gone.map(|_| ()).ok_or_else(|| Exc::with_args("KeyError", vec![item.to_value()]))
    }
    pub fn pop(&self) -> Res<T> {
        let first = self.iter().next().ok_or_else(|| Exc::new("KeyError", "pop from an empty set"))?;
        self.discard(&first);
        Ok(first)
    }
    pub fn clear(&self) {
        *self.0.borrow_mut() = Table::new();
    }
    pub fn update(&self, items: impl Iterator<Item = T>) {
        items.collect::<Vec<T>>().into_iter().for_each(|item| self.add(item));
    }
    pub fn copy(&self) -> Self {
        Set::collect(self.iter())
    }
    /// What a `for` loop walks: it raises as Python does when the size changes
    pub fn walk(&self) -> Iter<T> {
        let (set, size) = (self.clone(), self.length());
        let mut items = Some(self.iter());
        Iter::from_fn(move || {
            let Some(left) = &mut items else { return Ok(None) };
            if set.length() != size {
                return Err(Exc::new("RuntimeError", "Set changed size during iteration"));
            }
            let next = left.next();
            if next.is_none() {
                items = None;
            }
            Ok(next)
        })
    }
    pub fn union(&self, other: &Self) -> Self {
        Set::collect(self.iter().chain(other.iter()))
    }
    pub fn intersection(&self, other: &Self) -> Self {
        // of two equal items, the one in the smaller set is kept
        let (few, many) = if other.length() > self.length() { (self, other) } else { (other, self) };
        Set::collect(few.iter().filter(|x| many.has(x)))
    }
    pub fn difference(&self, other: &Self) -> Self {
        Set::collect(self.iter().filter(|x| !other.has(x)))
    }
    pub fn symmetric_difference(&self, other: &Self) -> Self {
        self.difference(other).union(&other.difference(self))
    }
    pub fn issubset(&self, other: &Self) -> bool {
        self.iter().all(|x| other.has(&x))
    }
    pub fn isdisjoint(&self, other: &Self) -> bool {
        !self.iter().any(|x| other.has(&x))
    }
    /// The same set with items of another type, for a set nothing else holds
    pub fn convert<U: Py>(self, change: impl FnMut(T) -> Res<U>) -> Res<Set<U>> {
        let entries = sole(self.0, "set").into_inner().entries;
        let items = entries.into_iter().flatten().map(|(k, _)| k);
        Ok(Set::new(items.map(change).collect::<Res<Vec<U>>>()?))
    }
    pub fn unshared(self) -> Self {
        if Rc::strong_count(&self.0) > 1 {
            copied("set");
        }
        self
    }
    fn unknown(&self) -> Option<Set<Value>> {
        (self as &dyn std::any::Any).downcast_ref::<Set<Value>>().cloned()
    }
    /// Take another set's contents, keeping this object
    fn become_like(&self, other: Self) {
        let table = std::mem::replace(&mut *other.0.borrow_mut(), Table::new());
        *self.0.borrow_mut() = table;
    }
    pub fn intersection_update(&self, other: &Self) {
        self.become_like(self.intersection(other));
    }
    pub fn difference_update(&self, other: &Self) {
        self.become_like(self.difference(other));
    }
    pub fn symmetric_difference_update(&self, other: &Self) {
        self.become_like(self.symmetric_difference(other));
    }
}

impl<T: Py> Py for Set<T> {
    fn repr(&self) -> String {
        if self.is_empty() {
            return "set()".to_string();
        }
        seq_repr("{", self.0.borrow().iter().map(|(k, _)| k), "}")
    }
    fn truthy(&self) -> bool {
        !self.is_empty()
    }
    fn py_eq(&self, other: &Self) -> bool {
        self.length() == other.length() && self.issubset(other)
    }
    fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    fn py_hash(&self) -> u64 {
        self.iter().fold(self.length() as u64, |h, x| h ^ x.py_hash())
    }
    fn to_value(&self) -> Value {
        Value::Set(self.unknown().unwrap_or_else(|| copied("set")))
    }
    fn into_value(self) -> Value {
        if let Some(set) = self.unknown() {
            return Value::Set(set);
        }
        let entries = sole(self.0, "set").into_inner().entries;
        Value::Set(Set::collect(entries.into_iter().flatten().map(|(k, _)| k.into_value())))
    }
    fn look(&self) -> Value {
        Value::Set(self.unknown().unwrap_or_else(|| Set::collect(self.iter().map(|x| x.look()))))
    }
    fn from_value(value: &Value) -> Res<Self> {
        let Value::Set(set) = value else { return wrong_type("set", value) };
        match (set as &dyn std::any::Any).downcast_ref::<Self>() {
            Some(set) => Ok(set.clone()),
            None => copied("set"),
        }
    }
    fn type_name(&self) -> String {
        "set".to_string()
    }
}

// ------------------------------------------------------------- objects ----

/// What the converted classes supply; `Py` follows from it
pub trait Object: Clone + 'static {
    fn class_name(&self) -> &'static str;
    /// The abstract base classes its class satisfies; None where not known
    fn kinds(&self) -> Option<&'static [&'static str]> {
        None
    }
    fn qualified_name(&self) -> &'static str {
        self.class_name()
    }
    /// The class and everything it is based on
    fn classes(&self) -> &'static [&'static str];
    fn address(&self) -> usize;
    fn obj_repr(&self) -> String {
        format!("<__main__.{} object at 0x{:016X}>", self.class_name(), self.address())
    }
    fn obj_str(&self) -> String {
        self.obj_repr()
    }
    /// `__format__`
    fn obj_format(&self, spec: &str) -> Res<String> {
        if spec.is_empty() {
            return Ok(self.obj_str());
        }
        Err(Exc::new("TypeError", &format!("unsupported format string passed to {}.__format__", self.class_name())))
    }
    fn obj_truthy(&self) -> bool {
        true
    }
    fn obj_eq(&self, other: &Self) -> bool {
        self.address() == other.address()
    }
    fn obj_hash(&self) -> u64 {
        self.address() as u64
    }
    fn obj_cmp(&self, _other: &Self) -> Res<Ordering> {
        let name = self.class_name();
        Err(Exc::new("TypeError", &format!("'<' not supported between instances of '{name}' and '{name}'")))
    }
    /// The answer to `<` and the like, or None for `NotImplemented`
    fn obj_rich(&self, op: Cmp, other: &Self) -> Option<Res<bool>> {
        Some(self.obj_cmp(other).map(|order| op.holds(order)))
    }
    /// Whether the class has a comparison method of its own
    fn obj_compares(&self) -> bool {
        false
    }
    /// The number or text an enum member also is, as in `class Kind(str, Enum)`
    fn plain(&self) -> Option<Value> {
        None
    }
    /// Whether Python has no hash for it, as the class says how it compares and not how it hashes
    fn obj_unhashable(&self) -> bool {
        false
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Err(no_attribute(self.class_name(), name))
    }
    /// `args`, when this is an exception
    fn obj_args(&self) -> Vec<Value> {
        Vec::new()
    }
    fn call(&self, name: &str, _args: Vec<Value>) -> Res<Value> {
        Err(no_attribute(self.class_name(), name))
    }
    /// A method called with named arguments
    fn call_kw(&self, name: &str, _args: Vec<Value>, _kwargs: Vec<(&str, Value)>) -> Res<Value> {
        cannot(&format!("keyword arguments for {name}() on a value of unknown type"))
    }
}

/// An object from a stand-in library, shared the way Python shares objects
pub struct Handle<T: 'static>(Rc<(RefCell<T>, &'static str)>);

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Handle(self.0.clone())
    }
}

impl<T> Handle<T> {
    pub fn new(value: T, name: &'static str) -> Self {
        Handle(Rc::new((RefCell::new(value), name)))
    }
    pub fn get(&self) -> std::cell::Ref<'_, T> {
        self.0 .0.borrow()
    }
    pub fn change(&self) -> std::cell::RefMut<'_, T> {
        self.0 .0.borrow_mut()
    }
}

impl<T: 'static> Object for Handle<T> {
    fn class_name(&self) -> &'static str {
        self.0 .1
    }
    fn classes(&self) -> &'static [&'static str] {
        &[]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}

/// For places Python can raise but Rust cannot pass an error on, such as printing
pub fn must<T>(result: Res<T>) -> T {
    result.unwrap_or_else(|exc| {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        eprintln!("Traceback (most recent call last):\n{}: {}", exc.class(), exc.py_str());
        std::process::exit(1)
    })
}

pub fn no_attribute(class: &str, name: &str) -> Exc {
    Exc::new("AttributeError", &format!("'{class}' object has no attribute '{name}'"))
}

/// A class of the program held as a value of unknown type: which one, and its
/// name
#[derive(Clone)]
pub struct ClassValue(pub usize, pub &'static str, pub &'static str);

impl Object for ClassValue {
    fn class_name(&self) -> &'static str {
        "type"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["type"]
    }
    fn address(&self) -> usize {
        self.0 + 1
    }
    fn obj_repr(&self) -> String {
        format!("<class '__main__.{}'>", self.1)
    }
    fn kinds(&self) -> Option<&'static [&'static str]> {
        Some(&["Callable", "Hashable"])
    }
    fn obj_eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
    fn obj_hash(&self) -> u64 {
        self.0 as u64
    }
    fn attr(&self, name: &str) -> Res<Value> {
        match name {
            "__name__" => Ok(value(&s(self.1))),
            _ => cannot("this attribute of a class that was kept as a value"),
        }
    }
    fn call(&self, _name: &str, _args: Vec<Value>) -> Res<Value> {
        cannot("a method of a class that was kept as a value")
    }
}

impl<T: Object> Py for T {
    fn repr(&self) -> String {
        self.obj_repr()
    }
    fn py_str(&self) -> String {
        self.obj_str()
    }
    fn truthy(&self) -> bool {
        self.obj_truthy()
    }
    fn py_eq(&self, other: &Self) -> bool {
        self.obj_eq(other)
    }
    fn same(&self, other: &Self) -> bool {
        self.address() == other.address()
    }
    fn py_hash(&self) -> u64 {
        self.obj_hash()
    }
    fn unhashed(&self) -> Option<String> {
        self.obj_unhashable().then(|| self.class_name().to_string())
    }
    fn py_cmp(&self, other: &Self) -> Res<Ordering> {
        self.obj_cmp(other)
    }
    fn py_rich(&self, op: Cmp, other: &Self) -> Res<bool> {
        rich(self, op, other)
    }
    fn to_value(&self) -> Value {
        Value::Obj(Rc::new(Boxed(self.clone())))
    }
    fn from_value(value: &Value) -> Res<Self> {
        if let Value::Obj(obj) = value {
            if let Some(found) = obj.any().downcast_ref::<T>() {
                return Ok(found.clone());
            }
        }
        wrong_type(std::any::type_name::<T>().rsplit("::").next().unwrap_or("object"), value)
    }
    fn type_name(&self) -> String {
        self.class_name().to_string()
    }
    fn type_repr(&self) -> String {
        self.qualified_name().to_string()
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        self.obj_format(spec)
    }
}

struct Boxed<T>(T);

/// An object whose class is only known while the program runs
pub trait AnyObject {
    fn any(&self) -> &dyn std::any::Any;
    fn kinds(&self) -> Option<&'static [&'static str]>;
    fn class_name(&self) -> &'static str;
    fn qualified_name(&self) -> &'static str;
    fn classes(&self) -> &'static [&'static str];
    fn address(&self) -> usize;
    fn repr(&self) -> String;
    fn str(&self) -> String;
    fn truthy(&self) -> bool;
    fn eq(&self, other: &dyn AnyObject) -> bool;
    /// `<` and the like with an object of the same class family, else None
    fn rich(&self, op: Cmp, other: &dyn AnyObject) -> Option<Res<bool>>;
    fn compares(&self) -> bool;
    fn hash(&self) -> u64;
    fn unhashed(&self) -> Option<String>;
    fn format(&self, spec: &str) -> Res<String>;
    fn plain(&self) -> Option<Value>;
    fn attr(&self, name: &str) -> Res<Value>;
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value>;
    fn call_kw(&self, name: &str, args: Vec<Value>, kwargs: Vec<(&str, Value)>) -> Res<Value>;
}

impl<T: Object> AnyObject for Boxed<T> {
    fn kinds(&self) -> Option<&'static [&'static str]> {
        self.0.kinds()
    }
    fn any(&self) -> &dyn std::any::Any {
        &self.0
    }
    fn class_name(&self) -> &'static str {
        self.0.class_name()
    }
    fn qualified_name(&self) -> &'static str {
        self.0.qualified_name()
    }
    fn classes(&self) -> &'static [&'static str] {
        self.0.classes()
    }
    fn address(&self) -> usize {
        self.0.address()
    }
    fn repr(&self) -> String {
        self.0.obj_repr()
    }
    fn str(&self) -> String {
        self.0.obj_str()
    }
    fn truthy(&self) -> bool {
        self.0.obj_truthy()
    }
    fn eq(&self, other: &dyn AnyObject) -> bool {
        other.any().downcast_ref::<T>().is_some_and(|other| self.0.obj_eq(other))
    }
    fn rich(&self, op: Cmp, other: &dyn AnyObject) -> Option<Res<bool>> {
        other.any().downcast_ref::<T>().map(|other| rich(&self.0, op, other))
    }
    fn compares(&self) -> bool {
        self.0.obj_compares()
    }
    fn hash(&self) -> u64 {
        self.0.obj_hash()
    }
    fn unhashed(&self) -> Option<String> {
        self.0.unhashed()
    }
    fn format(&self, spec: &str) -> Res<String> {
        self.0.obj_format(spec)
    }
    fn plain(&self) -> Option<Value> {
        self.0.plain()
    }
    fn attr(&self, name: &str) -> Res<Value> {
        self.0.attr(name)
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        self.0.call(name, args)
    }
    fn call_kw(&self, name: &str, args: Vec<Value>, kwargs: Vec<(&str, Value)>) -> Res<Value> {
        self.0.call_kw(name, args, kwargs)
    }
}

/// One attribute of an object; empty until the program first sets it
pub struct Field<T>(RefCell<Option<T>>);

impl<T> Default for Field<T> {
    fn default() -> Self {
        Field(RefCell::new(None))
    }
}

impl<T: Clone> Field<T> {
    pub fn get(&self) -> T {
        self.0.borrow().clone().expect("AttributeError: attribute read before it was set")
    }
    pub fn try_get(&self, class: &str, name: &str) -> Res<T> {
        self.0.borrow().clone().ok_or_else(|| no_attribute(class, name))
    }
    pub fn set(&self, value: T) {
        let old = self.0.borrow_mut().replace(value);
        drop(old);
    }
    pub fn is_set(&self) -> bool {
        self.0.borrow().is_some()
    }
    /// `del obj.name`
    pub fn unset(&self, class: &str, name: &str) -> Res<()> {
        let old = self.0.borrow_mut().take();
        match old {
            Some(_) => Ok(()),
            None => Err(no_attribute(class, name)),
        }
    }
    pub fn peek(&self) -> Option<T> {
        self.0.borrow().clone()
    }
}

/// A variable shared between a function and the functions inside it
pub struct Shared<T>(Rc<RefCell<Option<T>>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}

impl<T: Clone> Shared<T> {
    pub fn empty() -> Self {
        Shared(Rc::new(RefCell::new(None)))
    }
    pub fn new(value: T) -> Self {
        Shared(Rc::new(RefCell::new(Some(value))))
    }
    pub fn get(&self, name: &str) -> Res<T> {
        self.0.borrow().clone().ok_or_else(|| unbound(name))
    }
    /// The same for a variable of the module
    pub fn get_defined(&self, name: &str) -> Res<T> {
        self.0.borrow().clone().ok_or_else(|| undefined(name))
    }
    pub fn set(&self, value: T) {
        let old = self.0.borrow_mut().replace(value);
        drop(old);
    }
}

fn unbound(name: &str) -> Exc {
    let text = format!("cannot access local variable '{name}' where it is not associated with a value");
    Exc::new("UnboundLocalError", &text)
}

/// Read a local that some path may have left unset
pub fn bound<T: Clone>(value: &Option<T>, name: &str) -> Res<T> {
    value.clone().ok_or_else(|| unbound(name))
}
/// The same for a variable of the module
pub fn defined<T: Clone>(value: &Option<T>, name: &str) -> Res<T> {
    value.clone().ok_or_else(|| undefined(name))
}
fn undefined(name: &str) -> Exc {
    Exc::new("NameError", &format!("name '{name}' is not defined"))
}

/// A module-level variable
pub struct Global<T>(RefCell<Option<T>>);

impl<T: Clone> Global<T> {
    pub const fn empty() -> Self {
        Global(RefCell::new(None))
    }
}
impl<T> Global<T> {
    fn clear(&self) {
        let old = self.0.borrow_mut().take();
        drop(old);
    }
}

/// Where a module-level variable is kept: by one thread, or for all of them
pub trait Place<T> {
    fn with_global<R>(&'static self, f: impl FnOnce(&Global<T>) -> R) -> R;
    fn keep(&'static self) {}
}
impl<T: 'static> Place<T> for std::thread::LocalKey<Global<T>> {
    fn with_global<R>(&'static self, f: impl FnOnce(&Global<T>) -> R) -> R {
        self.with(f)
    }
}

pub fn global<T: Clone>(slot: &'static impl Place<T>, name: &str) -> Res<T> {
    let value = slot.with_global(|g| g.0.borrow().clone());
    value.ok_or_else(|| undefined(name))
}
/// The variable's value, if it has been given one
pub fn peek_global<T: Clone>(slot: &'static impl Place<T>) -> Option<T> {
    slot.with_global(|g| g.0.borrow().clone())
}
pub fn set_global<T: Clone>(slot: &'static impl Place<T>, value: T) {
    slot.keep();
    let old = slot.with_global(|g| g.0.borrow_mut().replace(value));
    drop(old);
}

/// What a function with `lru_cache` has given so far
#[derive(Clone)]
pub struct Kept<T>(Rc<RefCell<Given<T>>>);
struct Given<T> {
    most: Option<usize>,
    all: HashMap<u64, Vec<Answered<T>>>,
    /// When each was last asked for, where only so many are kept
    order: std::collections::BTreeMap<u64, u64>,
    clock: u64,
}
struct Answered<T> {
    asked: Value,
    answer: T,
    when: u64,
}

impl<T: Clone> Kept<T> {
    pub fn new(most: Option<usize>) -> Self {
        Kept(Rc::new(RefCell::new(Given { most, all: HashMap::new(), order: Default::default(), clock: 0 })))
    }
    /// The one in `slot`, made when it is first asked for
    pub fn of(slot: &'static impl Place<Kept<T>>, most: Option<usize>) -> Self {
        peek_global(slot).unwrap_or_else(|| {
            let made = Kept::new(most);
            set_global(slot, made.clone());
            made
        })
    }
    pub fn get(&self, asked: &Value) -> Option<T> {
        // these may run the program's own `__hash__` and `__eq__`, which may ask again
        let hash = asked.py_hash();
        let alike: Vec<(Value, u64)> = self.0.borrow().all.get(&hash)?.iter().map(|one| (one.asked.clone(), one.when)).collect();
        let when = alike.into_iter().find(|(one, _)| asked_same(one, asked))?.1;
        let given = &mut *self.0.borrow_mut();
        let found = given.all.get_mut(&hash)?.iter_mut().find(|one| one.when == when)?;
        if given.most.is_some() {
            given.clock += 1;
            given.order.remove(&found.when);
            given.order.insert(given.clock, hash);
            found.when = given.clock;
        }
        Some(found.answer.clone())
    }
    pub fn put(&self, asked: Value, answer: T) {
        // the function may have been asked the same meanwhile
        if self.get(&asked).is_some() {
            return;
        }
        let (mut old, hash) = (None, asked.py_hash());
        {
            let given = &mut *self.0.borrow_mut();
            if given.most == Some(0) {
                return;
            }
            if given.most.is_some_and(|most| given.order.len() >= most) {
                if let Some((when, hash)) = given.order.pop_first() {
                    let same = given.all.get_mut(&hash);
                    old = same.and_then(|same| same.iter().position(|one| one.when == when).map(|at| same.remove(at)));
                }
            }
            given.clock += 1;
            let when = given.clock;
            if given.most.is_some() {
                given.order.insert(when, hash);
            }
            given.all.entry(hash).or_default().push(Answered { asked, answer, when });
        }
        // which may run a `__del__`
        drop(old);
    }
}

/// An argument as `lru_cache` tells it from others
pub fn asked<T: Py>(value: &T) -> Res<Value> {
    Ok(key_ref(value)?.look())
}
/// Those given by name to a `**` parameter
pub fn asked_named<K: Py, V: Py>(named: &Dict<K, V>) -> Res<Value> {
    let pairs = named.items().map(|(name, value)| Ok(Value::Tuple(Tup::new(vec![name.look(), asked(&value)?]))));
    Ok(Value::Tuple(Tup::new(pairs.collect::<Res<Vec<Value>>>()?)))
}
/// Equal, or the same `nan`
fn asked_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(a), Value::Float(b)) => a == b || a.to_bits() == b.to_bits(),
        (Value::Tuple(a), Value::Tuple(b)) => a.0.len() == b.0.len() && a.0.iter().zip(b.0.iter()).all(|(a, b)| asked_same(a, b)),
        _ => a.py_eq(b),
    }
}
/// All of them. One whole number or text stands for itself, as in Python,
/// where `f(1)` and `f(1.0)` are two calls and `f(1, 2)` and `f(1.0, 2)` one
pub fn asked_all(args: Vec<Value>, typed: bool) -> Value {
    if let ([one @ (Value::Int(_) | Value::Str(_))], false) = (args.as_slice(), typed) {
        return one.clone();
    }
    let types: Vec<Value> = args.iter().filter(|_| typed).map(|one| Value::Str(Str::from(one.type_repr()))).collect();
    Value::Tuple(Tup::new(args.into_iter().chain(types).collect()))
}

/// What `get()` gives of a class based on `str` or `int`, for a member of an enum
pub struct Plain<T>(pub T);
impl<T: Clone> Plain<T> {
    pub fn get(&self) -> T {
        self.0.clone()
    }
}

// ---------------------------------------------------------- exceptions ----

#[derive(Clone)]
pub struct Exc(Rc<ExcObj>);

struct ExcObj {
    class: &'static str,
    args: Vec<Value>,
    user: Option<(&'static [&'static str], Value)>,
    /// What `raise ... from` named
    cause: Option<Exc>,
    /// `filename` and `filename2` of an `OSError`, `name` and `path` of an
    /// `ImportError`, `stdout` and `stderr` of a `subprocess.SubprocessError`
    file: Option<(Value, Value)>,
    /// The Windows error number of an `OSError` about a file
    windows: Option<i64>,
}

/// Built-in exceptions and what each is based on
const EXCEPTIONS: &[(&str, &str)] = &[
    ("Exception", "BaseException"),
    ("SystemExit", "BaseException"),
    ("GeneratorExit", "BaseException"),
    ("KeyboardInterrupt", "BaseException"),
    ("ArithmeticError", "Exception"),
    ("ZeroDivisionError", "ArithmeticError"),
    ("OverflowError", "ArithmeticError"),
    ("AssertionError", "Exception"),
    ("AttributeError", "Exception"),
    ("EOFError", "Exception"),
    ("ImportError", "Exception"),
    ("ModuleNotFoundError", "ImportError"),
    ("LookupError", "Exception"),
    ("IndexError", "LookupError"),
    ("KeyError", "LookupError"),
    ("NameError", "Exception"),
    ("UnboundLocalError", "NameError"),
    ("OSError", "Exception"),
    ("FileNotFoundError", "OSError"),
    ("FileExistsError", "OSError"),
    ("PermissionError", "OSError"),
    ("ProcessLookupError", "OSError"),
    ("ChildProcessError", "OSError"),
    ("IsADirectoryError", "OSError"),
    ("NotADirectoryError", "OSError"),
    ("BlockingIOError", "OSError"),
    ("InterruptedError", "OSError"),
    ("TimeoutError", "OSError"),
    ("ConnectionError", "OSError"),
    ("BrokenPipeError", "ConnectionError"),
    ("ConnectionAbortedError", "ConnectionError"),
    ("ConnectionRefusedError", "ConnectionError"),
    ("ConnectionResetError", "ConnectionError"),
    ("socket.gaierror", "OSError"),
    ("queue.Empty", "Exception"),
    ("queue.Full", "Exception"),
    ("shutil.Error", "OSError"),
    ("shutil.SameFileError", "shutil.Error"),
    ("subprocess.SubprocessError", "Exception"),
    ("subprocess.CalledProcessError", "subprocess.SubprocessError"),
    ("subprocess.TimeoutExpired", "subprocess.SubprocessError"),
    ("sqlite3.Warning", "Exception"),
    ("sqlite3.Error", "Exception"),
    ("sqlite3.InterfaceError", "sqlite3.Error"),
    ("sqlite3.DatabaseError", "sqlite3.Error"),
    ("sqlite3.DataError", "sqlite3.DatabaseError"),
    ("sqlite3.OperationalError", "sqlite3.DatabaseError"),
    ("sqlite3.IntegrityError", "sqlite3.DatabaseError"),
    ("sqlite3.InternalError", "sqlite3.DatabaseError"),
    ("sqlite3.ProgrammingError", "sqlite3.DatabaseError"),
    ("sqlite3.NotSupportedError", "sqlite3.DatabaseError"),
    ("urllib.error.URLError", "OSError"),
    ("urllib.error.HTTPError", "urllib.error.URLError"),
    ("urllib.error.ContentTooShortError", "urllib.error.URLError"),
    ("http.client.HTTPException", "Exception"),
    ("http.client.InvalidURL", "http.client.HTTPException"),
    ("http.client.UnknownProtocol", "http.client.HTTPException"),
    ("http.client.IncompleteRead", "http.client.HTTPException"),
    ("http.client.LineTooLong", "http.client.HTTPException"),
    ("http.client.BadStatusLine", "http.client.HTTPException"),
    ("http.client.RemoteDisconnected", "ConnectionResetError"),
    ("ssl.SSLError", "OSError"),
    ("ssl.SSLEOFError", "ssl.SSLError"),
    ("ssl.SSLCertVerificationError", "ssl.SSLError"),
    ("SyntaxError", "Exception"),
    ("IndentationError", "SyntaxError"),
    ("TabError", "IndentationError"),
    ("RuntimeError", "Exception"),
    ("NotImplementedError", "RuntimeError"),
    ("RecursionError", "RuntimeError"),
    ("StopIteration", "Exception"),
    ("TypeError", "Exception"),
    ("ValueError", "Exception"),
    ("UnicodeError", "ValueError"),
    ("UnicodeDecodeError", "UnicodeError"),
    ("UnicodeEncodeError", "UnicodeError"),
    ("JSONDecodeError", "ValueError"),
    ("UnpicklingError", "Exception"),
    ("struct.error", "Exception"),
    ("re.error", "Exception"),
    ("ArgumentTypeError", "Exception"),
    ("ArgumentError", "Exception"),
    ("binascii.Error", "ValueError"),
    ("Warning", "Exception"),
    ("UserWarning", "Warning"),
    ("DeprecationWarning", "Warning"),
    ("PendingDeprecationWarning", "Warning"),
    ("RuntimeWarning", "Warning"),
    ("SyntaxWarning", "Warning"),
    ("FutureWarning", "Warning"),
    ("ImportWarning", "Warning"),
    ("UnicodeWarning", "Warning"),
    ("BytesWarning", "Warning"),
    ("ResourceWarning", "Warning"),
];

impl Exc {
    pub fn new(class: &'static str, text: &str) -> Exc {
        Exc::with_args(class, vec![Value::Str(Str::from(text))])
    }
    pub fn with_parts(class: &'static str, args: Vec<Value>, parts: (Value, Value)) -> Exc {
        Exc(Rc::new(ExcObj { class, args, user: None, cause: None, file: Some(parts), windows: None }))
    }
    /// As CPython makes it: `OSError(number, words)` is the subclass the
    /// number stands for, and a file name is kept apart from `args`
    pub fn with_args(mut class: &'static str, mut args: Vec<Value>) -> Exc {
        let (mut file, mut windows) = (None, None);
        let refused = |text: &str| Exc::new("TypeError", text);
        match class {
            "urllib.error.URLError" => match args.len() {
                0 => return refused("URLError.__init__() missing 1 required positional argument: 'reason'"),
                // the second is the file name
                2 => file = args.pop().filter(|name| !name.is_none()).map(|name| (name, Value::None)),
                1 => {}
                n => return refused(&format!("URLError.__init__() takes from 2 to 3 positional arguments but {} were given", n + 1)),
            },
            "http.client.IncompleteRead" if args.len() == 2 => file = args.pop().map(|more| (more, Value::None)),
            "http.client.BadStatusLine" if args.len() == 1 && !args[0].truthy() => args = vec![Value::Str(Str::from(args[0].repr()))],
            _ => {}
        }
        if class != "urllib.error.URLError" && matches!(args.len(), 2..=5) && builtin_exc_is(class, "OSError") {
            if let (true, Value::Int(number)) = (class == "OSError", &args[0]) {
                class = os_subclass(*number).unwrap_or(class);
            }
            // the third argument of a `BlockingIOError` may be a count
            let counted = class == "BlockingIOError" && matches!(args.get(2), Some(Value::Int(_)));
            if let Some(name) = args.get(2).filter(|name| !counted && !matches!(name, Value::None)) {
                file = Some((name.clone(), args.get(4).cloned().unwrap_or(Value::None)));
                if let (true, Some(Value::Int(code))) = (cfg!(windows), args.get(3)) {
                    windows = Some(*code);
                }
                args.truncate(2);
            }
        }
        Exc(Rc::new(ExcObj { class, args, user: None, cause: None, file, windows }))
    }
    /// An `ImportError` given `name=` and `path=`
    pub fn about_module(&self, name: Value, path: Value) -> Exc {
        Exc(Rc::new(ExcObj { class: self.0.class, args: self.0.args.clone(), user: None, cause: None, file: Some((name, path)), windows: None }))
    }
    fn of_import(&self, attribute: &str) -> Value {
        let about = self.0.file.as_ref();
        let found = match attribute {
            "msg" => self.0.args.first().filter(|_| self.0.args.len() == 1),
            "name" => about.map(|a| &a.0),
            _ => about.map(|a| &a.1),
        };
        found.cloned().unwrap_or(Value::None)
    }
    /// The same error with the second file name the call was given
    pub fn with_second_file(&self, name: &str) -> Exc {
        let me = &self.0;
        let first = me.file.as_ref().map_or(Value::None, |(first, _)| first.clone());
        let file = Some((first, Value::Str(Str::from(name))));
        Exc(Rc::new(ExcObj { class: me.class, args: me.args.clone(), user: None, cause: None, file, windows: me.windows }))
    }
    /// A failure on a file whose error number is not known here
    pub fn unnumbered(message: &str, name: &str) -> Exc {
        let args = vec![Value::Str(Str::from(message))];
        let file = Some((Value::Str(Str::from(name)), Value::None));
        Exc(Rc::new(ExcObj { class: "OSError", args, user: None, cause: None, file, windows: None }))
    }
    /// Wrap an object of a class the program defined
    pub fn user<T: Object>(obj: &T) -> Exc {
        let user = Some((obj.classes(), obj.to_value()));
        Exc(Rc::new(ExcObj { class: obj.class_name(), args: obj.obj_args(), user, cause: None, file: None, windows: None }))
    }
    pub fn caused_by(&self, cause: Exc) -> Exc {
        let (class, args, user) = (self.0.class, self.0.args.clone(), self.0.user.clone());
        Exc(Rc::new(ExcObj { class, args, user, cause: Some(cause), file: self.0.file.clone(), windows: self.0.windows }))
    }
    pub fn cause(&self) -> Option<Exc> {
        self.0.cause.clone()
    }
    pub fn class(&self) -> &'static str {
        self.0.class
    }
    pub fn is(&self, class: &str) -> bool {
        if let Some((classes, _)) = &self.0.user {
            return classes.contains(&class) || builtin_exc_is(classes.last().unwrap_or(&""), class);
        }
        builtin_exc_is(self.0.class, class)
    }
    /// What the server answered, of an `HTTPError`
    fn answer(&self) -> Option<&Value> {
        self.0.file.as_ref().filter(|_| self.0.class == "urllib.error.HTTPError").map(|(answer, _)| answer)
    }
    pub fn object<T: Py>(&self) -> Res<T> {
        match &self.0.user {
            Some((_, obj)) => T::from_value(obj),
            None => Err(self.clone()),
        }
    }
    pub fn args(&self) -> Tup<Value> {
        Tup::new(self.0.args.clone())
    }
    fn exit_code(&self) -> i32 {
        match self.0.args.first() {
            None | Some(Value::None) => 0,
            Some(Value::Int(code)) => *code as i32,
            Some(Value::Bool(b)) => *b as i32,
            Some(other) => {
                eprintln!("{}", other.py_str());
                1
            }
        }
    }
}

/// The second class these are based on
fn second_base(class: &str) -> Option<&'static str> {
    match class {
        "http.client.RemoteDisconnected" => Some("http.client.BadStatusLine"),
        "ssl.SSLCertVerificationError" => Some("ValueError"),
        _ => None,
    }
}

fn builtin_exc_is(mut class: &str, wanted: &str) -> bool {
    loop {
        if class == wanted || second_base(class).is_some_and(|base| builtin_exc_is(base, wanted)) {
            return true;
        }
        match EXCEPTIONS.iter().find(|(name, _)| *name == class) {
            Some((_, base)) => class = base,
            None => return false,
        }
    }
}

/// The `OSError` subclass CPython picks for an error number
fn os_subclass(number: i64) -> Option<&'static str> {
    // EAGAIN, EWOULDBLOCK, EALREADY, EINPROGRESS, ESHUTDOWN, ECONNABORTED,
    // ECONNREFUSED, ECONNRESET and ETIMEDOUT differ between systems
    let system = if cfg!(windows) {
        [11, 10035, 10037, 10036, 10058, 10053, 10061, 10054, 10060]
    } else if cfg!(any(target_os = "linux", target_os = "android")) {
        [11, 11, 114, 115, 108, 103, 111, 104, 110]
    } else {
        [35, 35, 37, 36, 58, 53, 61, 54, 60]
    };
    let [again, block, already, progress, shutdown, aborted, refused, reset, late] = system;
    Some(match number {
        1 | 13 => "PermissionError",
        2 => "FileNotFoundError",
        3 => "ProcessLookupError",
        4 => "InterruptedError",
        10 => "ChildProcessError",
        17 => "FileExistsError",
        20 => "NotADirectoryError",
        21 => "IsADirectoryError",
        n if n == 32 || n == shutdown => "BrokenPipeError",
        n if [again, block, already, progress].contains(&n) => "BlockingIOError",
        n if n == aborted => "ConnectionAbortedError",
        n if n == refused => "ConnectionRefusedError",
        n if n == reset => "ConnectionResetError",
        n if n == late => "TimeoutError",
        _ => return None,
    })
}

/// `str(exception)` from what it was made with
pub fn exc_text(class: &str, args: &[Value]) -> String {
    match args {
        [] => String::new(),
        [one] if class == "KeyError" => one.repr(),
        [Value::Int(code), cmd] if class == "subprocess.CalledProcessError" => match code {
            ..=-1 => format!("Command '{}' died with unknown signal {}.", cmd.py_str(), -code),
            _ => format!("Command '{}' returned non-zero exit status {code}.", cmd.py_str()),
        },
        [cmd, limit] if class == "subprocess.TimeoutExpired" => format!("Command '{}' timed out after {} seconds", cmd.py_str(), limit.py_str()),
        [one] if class == "urllib.error.URLError" => format!("<urlopen error {}>", one.py_str()),
        [Value::Bytes(data)] if class == "http.client.IncompleteRead" => format!("IncompleteRead({} bytes read)", data.len()),
        [_, Value::Str(words)] if builtin_exc_is(class, "ssl.SSLError") => words.to_string(),
        [one] => one.py_str(),
        many if builtin_exc_is(class, "OSError") && os_error_text(many).is_some() => os_error_text(many).unwrap_or_default(),
        many => {
            let unicode = matches!(class, "UnicodeDecodeError" | "UnicodeEncodeError").then(|| unicode_text(many));
            unicode.flatten().unwrap_or_else(|| Tup::new(many.to_vec()).repr())
        }
    }
}

/// `str()` of an `OSError` made from an error number and its words
fn os_error_text(args: &[Value]) -> Option<String> {
    match args {
        // a third argument that names no file changes nothing
        [number, words] | [number, words, Value::None] => Some(format!("[Errno {}] {}", number.py_str(), words.py_str())),
        [_, words, Value::None, Value::Int(code), Value::None] => Some(format!("[WinError {code}] {}", words.py_str())),
        _ => None,
    }
}

impl Object for Exc {
    fn kinds(&self) -> Option<&'static [&'static str]> {
        Some(&["Hashable"])
    }
    fn class_name(&self) -> &'static str {
        // `struct.error` is called `error` everywhere but in a traceback
        self.0.class.rsplit('.').next().unwrap_or(self.0.class)
    }
    fn classes(&self) -> &'static [&'static str] {
        self.0.user.as_ref().map_or(&[], |(classes, _)| classes)
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        if let Some((_, obj)) = &self.0.user {
            return obj.repr();
        }
        if let Some(answer) = self.answer() {
            return answer.repr();
        }
        if self.0.class == "http.client.IncompleteRead" {
            return self.obj_str();
        }
        let args: Vec<String> = self.0.args.iter().map(Value::repr).collect();
        format!("{}({})", self.class_name(), args.join(", "))
    }
    fn obj_str(&self) -> String {
        match &self.0.user {
            Some((_, obj)) => obj.py_str(),
            None if self.answer().is_some() => self.answer().map_or(String::new(), Py::py_str),
            None if self.0.class == "http.client.IncompleteRead" => match self.0.file.as_ref().map_or(&Value::None, |(expected, _)| expected) {
                Value::None => exc_text(self.0.class, &self.0.args),
                more => exc_text(self.0.class, &self.0.args).replace(" read)", &format!(" read, {} more expected)", more.py_str())),
            },
            None => {
                let mut text = match (self.0.windows, self.0.args.get(1)) {
                    (Some(code), Some(words)) => format!("[WinError {code}] {}", words.py_str()),
                    _ => exc_text(self.0.class, &self.0.args),
                };
                // one made with a number and words names its file after them
                if let (Some((name, second)), 2, false) = (&self.0.file, self.0.args.len(), self.0.class.starts_with("subprocess.")) {
                    text.push_str(&format!(": {}", name.repr()));
                    if !matches!(second, Value::None) {
                        text.push_str(&format!(" -> {}", second.repr()));
                    }
                }
                text
            }
        }
    }
    fn qualified_name(&self) -> &'static str {
        self.0.class
    }
    fn attr(&self, name: &str) -> Res<Value> {
        match (&self.0.user, name) {
            (Some((_, obj)), "msg" | "name" | "path") if self.is("ImportError") => attr(obj, name).or_else(|_| Ok(self.of_import(name))),
            (Some((_, obj)), _) => attr(obj, name),
            (None, "args") => Ok(Value::Tuple(self.args())),
            (None, "errno" | "strerror" | "winerror" | "filename2") if self.is("urllib.error.URLError") => Ok(Value::None),
            (None, "filename") if self.is("urllib.error.URLError") && self.answer().is_none() => Ok(self.0.file.as_ref().map_or(Value::None, |(name, _)| name.clone())),
            (None, "reason") if self.0.class == "urllib.error.URLError" && self.0.args.len() == 1 => Ok(self.0.args[0].clone()),
            (None, "partial") if self.0.class == "http.client.IncompleteRead" && self.0.args.len() == 1 => Ok(self.0.args[0].clone()),
            (None, "expected") if self.0.class == "http.client.IncompleteRead" => Ok(self.0.file.as_ref().map_or(Value::None, |(more, _)| more.clone())),
            (None, _) if self.answer().is_some() => self.answer().map_or(Ok(Value::None), |answer| attr(answer, name)),
            (None, "code") if self.is("SystemExit") => Ok(match self.0.args.len() {
                0 => Value::None,
                1 => self.0.args[0].clone(),
                _ => Value::Tuple(self.args()),
            }),
            (None, "encoding" | "object" | "start" | "end" | "reason") if self.is("UnicodeError") && self.0.args.len() == 5 => {
                let at = ["encoding", "object", "start", "end", "reason"].iter().position(|n| *n == name);
                Ok(self.0.args[at.unwrap_or(0)].clone())
            }
            (None, "msg" | "lineno" | "colno" | "pos" | "doc") if self.is("JSONDecodeError") => {
                // "<msg>: line 1 column 2 (char 1)"
                let text = self.obj_str();
                let (msg, place) = text.rsplit_once(": line ").unwrap_or((&text, ""));
                let mut numbers = place.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<i64>().ok());
                Ok(match name {
                    "msg" => Value::Str(Str::from(msg)),
                    "doc" => cannot("the doc of a JSONDecodeError"),
                    _ => Value::Int(numbers.nth(match name { "lineno" => 0, "colno" => 1, _ => 2 }).unwrap_or(0)),
                })
            }
            (None, "returncode" | "cmd" | "timeout" | "output" | "stdout" | "stderr") if self.is("subprocess.SubprocessError") && self.0.args.len() == 2 => {
                let ended = self.is("subprocess.CalledProcessError");
                let parts = self.0.file.as_ref();
                match name {
                    "returncode" if ended => Ok(self.0.args[0].clone()),
                    "timeout" if !ended => Ok(self.0.args[1].clone()),
                    "cmd" => Ok(self.0.args[usize::from(ended)].clone()),
                    "stderr" => Ok(parts.map_or(Value::None, |p| p.1.clone())),
                    "stdout" | "output" => Ok(parts.map_or(Value::None, |p| p.0.clone())),
                    _ => Err(no_attribute(self.0.class.rsplit('.').next().unwrap_or_default(), name)),
                }
            }
            (None, "msg" | "name" | "path") if self.is("ImportError") => Ok(self.of_import(name)),
            (None, "filename" | "filename2") if self.is("OSError") => {
                let names = self.0.file.as_ref();
                Ok(names.map_or(Value::None, |(first, second)| if name == "filename" { first } else { second }.clone()))
            }
            (None, "errno" | "strerror" | "winerror") if self.is("OSError") && (cfg!(windows) || name != "winerror") => {
                if self.0.args.len() == 1 && self.0.file.is_some() {
                    cannot("the error number of this file error");
                }
                if let ("winerror", Some(code)) = (name, self.0.windows) {
                    return Ok(Value::Int(code));
                }
                let at = match name {
                    "errno" => 0,
                    "strerror" => 1,
                    _ => 3,
                };
                let numbered = matches!(self.0.args.len(), 2..=5);
                Ok(self.0.args.get(at).filter(|_| numbered).cloned().unwrap_or(Value::None))
            }
            (None, "sqlite_errorcode" | "sqlite_errorname") if self.is("sqlite3.Error") && self.0.file.is_some() => {
                let parts = self.0.file.as_ref();
                Ok(parts.map_or(Value::None, |(code, text)| if name == "sqlite_errorcode" { code } else { text }.clone()))
            }
            (_, "__class__" | "__context__" | "__traceback__" | "__suppress_context__") => cannot(&format!("{name} of an exception")),
            _ => Err(no_attribute(self.0.class.rsplit('.').next().unwrap_or_default(), name)),
        }
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        match (&self.0.user, name) {
            (_, "add_note" | "with_traceback") => cannot(&format!("{name}() of an exception")),
            (Some((_, obj)), _) => call(obj, name, args),
            (None, _) if self.answer().is_some() => self.answer().map_or(Ok(Value::None), |answer| call(answer, name, args)),
            _ => Err(no_attribute(self.0.class.rsplit('.').next().unwrap_or_default(), name)),
        }
    }
}

/// How control leaves a block that has a `finally`
pub enum Flow<R> {
    Next,
    Return(R),
    Break,
    Continue,
}

/// Give the value, or leave the named block with the exception
#[allow(unused_macros)] // used by converted programs, not by this crate
macro_rules! tr {
    ($label:lifetime, $value:expr) => {
        match $value {
            Ok(value) => value,
            Err(exc) => break $label Err(exc),
        }
    };
}
#[allow(unused_imports)]
pub(crate) use tr;

thread_local! {
    static DEPTH: StdCell<u32> = const { StdCell::new(0) };
}

/// Counts one level of recursion while it is alive
pub struct Depth;
impl Drop for Depth {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get() - 1));
    }
}
pub fn enter() -> Res<Depth> {
    let depth = DEPTH.with(|d| {
        d.set(d.get() + 1);
        d.get()
    });
    let guard = Depth;
    if depth >= 1000 {
        return Err(Exc::new("RecursionError", "maximum recursion depth exceeded"));
    }
    Ok(guard)
}

/// Whole numbers must stop the program when they leave 64 bits, never wrap
fn check_build() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let wraps = std::panic::catch_unwind(|| std::hint::black_box(i64::MAX) + std::hint::black_box(1)).is_ok();
    std::panic::set_hook(hook);
    if wraps {
        eprintln!("This program must be built with overflow-checks = true (rustc: -C overflow-checks=on).");
        std::process::exit(101);
    }
}

thread_local! {
    /// What `atexit.register` was given
    static AT_EXIT: RefCell<Vec<Box<dyn Fn() -> Res<()>>>> = const { RefCell::new(Vec::new()) };
}

pub fn at_exit(call: Box<dyn Fn() -> Res<()>>) {
    AT_EXIT.with(|list| list.borrow_mut().push(call));
}

/// The newest first, also those registered while they run
fn run_at_exit() {
    while let Some(call) = AT_EXIT.with(|list| list.borrow_mut().pop()) {
        if let Err(exc) = call() {
            eprintln!("Exception ignored in atexit callback: {}: {}", exc.class(), exc.py_str());
        }
    }
}

/// Run the program and end the process the way Python would
pub fn run(program: fn() -> Res<()>) {
    check_build();
    // Python allows about 1000 nested calls; give them plenty of room
    let thread = std::thread::Builder::new().stack_size(256 << 20).spawn(move || {
        // this thread takes the first turn; see `thread`
        thread::acquire();
        let result = program();
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let code = match result {
            Ok(()) => 0,
            Err(exc) if exc.is("SystemExit") => exc.exit_code(),
            Err(exc) => {
                let text = exc.py_str();
                let sep = if text.is_empty() { "" } else { ": " };
                eprintln!("Traceback (most recent call last):\n{}{sep}{text}", exc.class());
                match exc.is("KeyboardInterrupt") {
                    true if cfg!(windows) => 0xC000_013A_u32 as i32,
                    true => 130,
                    false => 1,
                }
            }
        };
        thread::finish();
        run_at_exit();
        flush();
        code
    });
    let code = thread.expect("could not start the program").join().unwrap_or(101);
    std::process::exit(code);
}

/// The abstract base classes a built-in type satisfies
pub fn data_kinds(name: &str) -> &'static [&'static str] {
    match name {
        "list" | "deque" => &["Iterable", "Sequence", "MutableSequence", "Sized", "Container", "Reversible", "Collection"],
        "tuple" | "str" => &["Iterable", "Sequence", "Sized", "Container", "Reversible", "Collection", "Hashable"],
        "dict" => &["Iterable", "Mapping", "MutableMapping", "Sized", "Container", "Reversible", "Collection"],
        "set" => &["Iterable", "Set", "MutableSet", "Sized", "Container", "Collection"],
        "int" => &["Number", "Integral", "Real", "Complex", "Rational", "Hashable"],
        "float" => &["Number", "Real", "Complex", "Hashable"],
        "None" => &["Hashable"],
        "function" => &["Callable", "Hashable"],
        _ => &[],
    }
}

/// Stop where going on would differ from Python. No `except` can catch this.
pub fn unsupported(what: &str) -> ! {
    flush();
    eprintln!("not supported: {what}");
    std::process::exit(1)
}

// ----------------------------------------------------- any-type values ----

/// A value whose type is only known while the program runs
#[derive(Clone)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Str),
    Bytes(Bytes),
    List(List<Value>),
    Tuple(Tup<Value>),
    Dict(Dict<Value, Value>),
    Set(Set<Value>),
    Deque(Deque<Value>),
    Iter(Iter<Value>),
    Func(Rc<dyn std::any::Any>),
    Obj(Rc<dyn AnyObject>),
}

/// A file or the cursor of a database, which hands out one line or row at a time
fn in_steps(obj: &Rc<dyn AnyObject>) -> bool {
    matches!(obj.classes().first(), Some(&("file" | "sqlite3.Cursor" | "HTTPResponse")))
}

impl Value {
    pub fn is_none(&self) -> bool {
        matches!(self, Value::None)
    }
    /// `isinstance(self, <class>)`
    pub fn is_a(&self, class: &str) -> bool {
        match (self, class) {
            (_, "object") => true,
            (Value::Bool(_), "bool" | "int") => true,
            (Value::Dict(dict), "defaultdict") => dict.is_defaulting(),
            (Value::Dict(dict), "Counter") => dict.is_counter(),
            (Value::Obj(obj), _) => match obj.any().downcast_ref::<Exc>() {
                Some(exc) => exc.is(class),
                None => obj.classes().contains(&class) || obj.plain().is_some_and(|plain| plain.is_a(class)),
            },
            _ => self.type_name() == class,
        }
    }
    /// `isinstance(self, <abstract base class>)`
    pub fn is_kind(&self, kind: &str) -> bool {
        let of = |name: &str| data_kinds(name).contains(&kind);
        let unsure = || unsupported(&format!("isinstance of a {} with {kind}", self.type_name()));
        match self {
            Value::None => kind == "NoneType" || of("None"),
            Value::Bool(_) | Value::Int(_) => of("int"),
            Value::Float(_) => of("float"),
            Value::Str(_) | Value::Bytes(_) => of("str"),
            Value::List(_) => of("list"),
            Value::Tuple(_) => of("tuple"),
            Value::Dict(_) => of("dict"),
            Value::Set(_) => of("set"),
            Value::Deque(_) => of("deque"),
            Value::Func(_) if matches!(kind, "FunctionType" | "MethodType") => unsure(),
            Value::Func(_) => of("function"),
            Value::Iter(_) if matches!(kind, "Iterable") => true,
            Value::Iter(_) => unsure(),
            Value::Obj(o) => match o.kinds() {
                Some(kinds) => kinds.contains(&kind),
                None => unsure(),
            },
        }
    }
    /// `isinstance(self, kind)` with a class, or classes, held as a value
    pub fn is_instance(&self, kind: &Value) -> bool {
        match kind {
            Value::Tuple(items) => items.iter().any(|k| self.is_instance(&k)),
            Value::Obj(o) => match o.any().downcast_ref::<ClassValue>() {
                Some(class) => self.is_a(class.2),
                None => unsupported("isinstance with a class that is only known while running"),
            },
            _ => unsupported("isinstance with a class that is only known while running"),
        }
    }
    fn number(&self) -> Option<f64> {
        match self {
            Value::Bool(b) => Some(*b as i64 as f64),
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            Value::Obj(_) => self.plain()?.number(),
            _ => None,
        }
    }
    fn whole(&self) -> Option<i64> {
        match self {
            Value::Bool(b) => Some(*b as i64),
            Value::Int(i) => Some(*i),
            Value::Obj(_) => self.plain()?.whole(),
            _ => None,
        }
    }
    pub fn length(&self) -> Res<i64> {
        if let Some(plain) = self.plain() {
            return plain.length();
        }
        Ok(match self {
            Value::Str(v) => v.length(),
            Value::Bytes(v) => v.length(),
            Value::List(v) => v.length(),
            Value::Tuple(v) => v.length(),
            Value::Dict(v) => v.length(),
            Value::Set(v) => v.length(),
            Value::Deque(v) => v.length(),
            Value::Obj(v) => match self.as_tuple() {
                Some(all) => all.length()?,
                None => i64::from_value(&v.call("__len__", Vec::new())?)?,
            },
            _ => return Err(Exc::new("TypeError", &format!("object of type '{}' has no len()", self.type_name()))),
        })
    }
    /// What a member of an enum of numbers or texts is besides
    pub fn plain(&self) -> Option<Value> {
        if let Value::Obj(v) = self { v.plain() } else { None }
    }
    /// The parts of an address, which are a tuple wherever one is looked for
    pub fn named_tuple(&self) -> Option<Value> {
        match self {
            Value::Obj(v) if matches!(v.classes().first(), Some(&("SplitResult" | "ParseResult"))) => self.as_tuple(),
            _ => None,
        }
    }
    /// `p.parents` or a row of a database, which is walked as a tuple, as one
    fn as_tuple(&self) -> Option<Value> {
        match self {
            Value::Obj(v) if matches!(v.classes().first(), Some(&("_PathParents" | "sqlite3.Row" | "SplitResult" | "ParseResult" | "HTTPMessage"))) => v.call("as a tuple", Vec::new()).ok(),
            _ => None,
        }
    }
    pub fn iter(&self) -> Res<Box<dyn Iterator<Item = Value>>> {
        if let Some(plain) = self.plain() {
            return plain.iter();
        }
        if let Some(all) = self.as_tuple() {
            return all.iter();
        }
        Ok(match self {
            Value::Str(v) => Box::new(v.iter().map(Value::Str)),
            Value::Bytes(v) => Box::new(v.iter().map(Value::Int)),
            Value::List(v) => Box::new(v.iter()),
            Value::Tuple(v) => Box::new(v.iter()),
            Value::Dict(v) => Box::new(v.iter()),
            Value::Set(v) => Box::new(v.iter()),
            Value::Deque(v) => Box::new(v.iter()),
            // taken in full here, so that what stops a generator is raised
            Value::Iter(v) => Box::new(v.rest()?.into_iter()),
            Value::Obj(v) if in_steps(v) => Box::new(self.walker()?.rest()?.into_iter()),
            _ => return Err(Exc::new("TypeError", &format!("'{}' object is not iterable", self.type_name()))),
        })
    }
    /// What a `for` loop walks over: a generator runs only as far as asked
    pub fn lazy(&self) -> Res<Box<dyn Iterator<Item = Value>>> {
        match self {
            Value::Iter(_) | Value::Dict(_) | Value::Set(_) => Ok(Box::new(self.walker()?)),
            Value::Obj(v) if in_steps(v) => Ok(Box::new(self.walker()?)),
            _ => self.iter(),
        }
    }
    /// `iter(x)`
    pub fn walker(&self) -> Res<Iter<Value>> {
        self.walked(false)
    }
    /// `next` when a step is asked for with `next()`, not by a loop
    fn walked(&self, next: bool) -> Res<Iter<Value>> {
        Ok(match self {
            Value::Iter(v) => v.clone(),
            Value::Dict(v) => v.walk(),
            Value::Set(v) => v.walk(),
            Value::Obj(v) if in_steps(v) => {
                let (file, mut begun) = (v.clone(), next || v.class_name() == "sqlite3.Cursor");
                Iter::from_fn(move || {
                    if !std::mem::replace(&mut begun, true) && file.attr("closed")?.truthy() {
                        return Err(Exc::new("ValueError", "I/O operation on closed file."));
                    }
                    let line = file.call("next line", Vec::new())?;
                    Ok(Some(line).filter(|line| !matches!(line, Value::None)))
                })
            }
            _ => Iter::over(self.iter()?),
        })
    }
    /// What `next(x)` takes a step of: an iterator or a file, not a container
    pub fn stepped(&self) -> Res<Iter<Value>> {
        match self {
            Value::Iter(_) => self.walker(),
            Value::Obj(v) if in_steps(v) => self.walked(true),
            Value::Obj(_) => cannot(&format!("next() on a {} of unknown type", self.type_name())),
            _ => Err(Exc::new("TypeError", &format!("'{}' object is not an iterator", self.type_name()))),
        }
    }
    pub fn has(&self, item: &Value) -> Res<bool> {
        if let Some(plain) = self.plain() {
            return plain.has(item);
        }
        // a text looks for the text that a member is
        if let (Value::Str(_), Some(plain)) = (self, item.plain()) {
            return self.has(&plain);
        }
        if let Value::Obj(headers) = self {
            if headers.class_name() == "HTTPMessage" {
                return Ok(headers.call("__contains__", vec![item.clone()])?.truthy());
            }
        }
        if let Some(all) = self.as_tuple() {
            return all.has(item);
        }
        Ok(match (self, item) {
            (Value::Str(text), Value::Str(part)) => text.has(part),
            (Value::Bytes(data), Value::Bytes(part)) => data.has(part),
            (Value::Bytes(data), _) => match item.whole() {
                Some(n) => data.has(&byte_needle(n)?),
                None => {
                    let text = format!("a bytes-like object is required, not '{}'", item.type_name());
                    return Err(Exc::new("TypeError", &text));
                }
            },
            (Value::Dict(dict), _) => dict.has(key_ref(item)?),
            (Value::Set(set), _) => set.has(key_ref(item)?),
            (Value::Iter(source), _) => loop {
                match source.step()? {
                    Some(x) if x.py_eq(item) => break true,
                    Some(_) => {}
                    None => break false,
                }
            },
            (Value::Str(_), _) => {
                let text = format!("'in <string>' requires string as left operand, not {}", item.type_name());
                return Err(Exc::new("TypeError", &text));
            }
            _ => self.iter()?.any(|x| x.py_eq(item)),
        })
    }
    pub fn at(&self, index: &Value) -> Res<Value> {
        if let Some(plain) = self.plain() {
            return plain.at(index);
        }
        match (self, index.whole()) {
            (Value::Dict(dict), _) => dict.at(index),
            (Value::List(v), Some(i)) => v.at(i),
            (Value::Deque(v), Some(i)) => v.at(i),
            (Value::Tuple(v), Some(i)) => v.at(i),
            (Value::Str(v), Some(i)) => v.at(i).map(Value::Str),
            (Value::Bytes(v), Some(i)) => v.at(i).map(Value::Int),
            (Value::Bytes(_), None) => {
                let text = format!("byte indices must be integers or slices, not {}", index.type_name());
                Err(Exc::new("TypeError", &text))
            }
            (Value::Obj(v), _) => v.call("__getitem__", vec![index.clone()]),
            (Value::List(_) | Value::Tuple(_) | Value::Str(_), None) => {
                let name = self.type_name();
                let text = format!("{name} indices must be integers or slices, not {}", index.type_name());
                Err(Exc::new("TypeError", &text))
            }
            _ => Err(Exc::new("TypeError", &format!("'{}' object is not subscriptable", self.type_name()))),
        }
    }
    pub fn put(&self, index: &Value, value: Value) -> Res<()> {
        match (self, index.whole()) {
            (Value::Dict(dict), _) => {
                dict.put(key(index.clone())?, value);
                Ok(())
            }
            (Value::List(v), Some(i)) => v.put(i, value),
            (Value::Deque(v), Some(i)) => v.put(i, value),
            _ => {
                let text = format!("'{}' object does not support item assignment", self.type_name());
                Err(Exc::new("TypeError", &text))
            }
        }
    }
    pub fn slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Res<Value> {
        if let Some(plain) = self.plain() {
            return plain.slice(start, stop, step);
        }
        if let Some(all) = self.as_tuple() {
            return all.slice(start, stop, step);
        }
        Ok(match self {
            Value::Str(v) => Value::Str(v.slice(start, stop, step)?),
            Value::Bytes(v) => Value::Bytes(v.slice(start, stop, step)?),
            Value::List(v) => Value::List(v.slice(start, stop, step)?),
            Value::Tuple(v) => Value::Tuple(v.slice(start, stop, step)?),
            _ => return Err(Exc::new("TypeError", &format!("'{}' object is not subscriptable", self.type_name()))),
        })
    }
    /// What `a, b = x` takes from
    pub fn unpacked(&self) -> Res<Box<dyn Iterator<Item = Value>>> {
        let plain = format!("'{}' object is not iterable", self.type_name());
        self.lazy().map_err(|e| match e.obj_str() == plain {
            true => Exc::new("TypeError", &format!("cannot unpack non-iterable {} object", self.type_name())),
            false => e,
        })
    }
    /// The object's own `__neg__` and the like
    fn unary(&self, sign: &str, method: &str) -> Res<Value> {
        let refused = || Exc::new("TypeError", &format!("bad operand type for unary {sign}: '{}'", self.type_name()));
        let Value::Obj(obj) = self else { return Err(refused()) };
        let missing = no_attribute(obj.class_name(), method).obj_str();
        obj.call(method, Vec::new()).map_err(|e| if e.is("AttributeError") && e.obj_str() == missing { refused() } else { e })
    }
    /// `+x`
    pub fn positive(&self) -> Res<Value> {
        match self {
            Value::Float(f) => Ok(Value::Float(*f)),
            _ => self.whole().map_or_else(|| self.unary("+", "__pos__"), |i| Ok(Value::Int(i))),
        }
    }
    pub fn negate(&self) -> Res<Value> {
        match self {
            Value::Float(f) => Ok(Value::Float(-f)),
            _ => match self.whole() {
                Some(i) => Ok(Value::Int(-i)),
                None => self.unary("-", "__neg__"),
            },
        }
    }
    /// `~x`
    pub fn invert(&self) -> Res<Value> {
        self.whole().map_or_else(|| self.unary("~", "__invert__"), |i| Ok(Value::Int(!i)))
    }
    pub fn abs(&self) -> Res<Value> {
        match self {
            Value::Float(f) => Ok(Value::Float(f.abs())),
            _ => match self.whole() {
                Some(i) => i
                    .checked_abs()
                    .map(Value::Int)
                    .ok_or_else(|| Exc::new("OverflowError", "int too large")),
                None => Err(Exc::new("TypeError", &format!("bad operand type for abs(): '{}'", self.type_name()))),
            },
        }
    }
}

impl Py for Value {
    fn repr(&self) -> String {
        match self {
            Value::None => "None".to_string(),
            Value::Bool(v) => v.repr(),
            Value::Int(v) => v.repr(),
            Value::Float(v) => v.repr(),
            Value::Str(v) => v.repr(),
            Value::Bytes(v) => v.repr(),
            Value::List(v) => v.repr(),
            Value::Tuple(v) => v.repr(),
            Value::Dict(v) => v.repr(),
            Value::Set(v) => v.repr(),
            Value::Deque(v) => v.repr(),
            Value::Iter(v) => v.repr(),
            Value::Func(_) => "<function>".to_string(),
            Value::Obj(v) => v.repr(),
        }
    }
    fn py_str(&self) -> String {
        match self {
            Value::Str(v) => v.to_string(),
            Value::Obj(v) => v.str(),
            _ => self.repr(),
        }
    }
    fn truthy(&self) -> bool {
        match self {
            Value::None => false,
            Value::Bool(v) => *v,
            Value::Int(v) => *v != 0,
            Value::Float(v) => *v != 0.0,
            Value::Str(v) => !v.is_empty(),
            Value::Bytes(v) => !v.is_empty(),
            Value::List(v) => !v.is_empty(),
            Value::Tuple(v) => !v.is_empty(),
            Value::Dict(v) => !v.is_empty(),
            Value::Set(v) => !v.is_empty(),
            Value::Deque(v) => !v.is_empty(),
            Value::Iter(_) | Value::Func(_) => true,
            Value::Obj(v) => v.truthy(),
        }
    }
    fn py_eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::None, Value::None) => true,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Bytes(a), Value::Bytes(b)) => a.py_eq(b),
            (Value::List(a), Value::List(b)) => a.py_eq(b),
            (Value::Tuple(a), Value::Tuple(b)) => a.py_eq(b),
            (Value::Dict(a), Value::Dict(b)) => a.py_eq(b),
            (Value::Set(a), Value::Set(b)) => a.py_eq(b),
            (Value::Deque(a), Value::Deque(b)) => a.py_eq(b),
            (Value::Iter(a), Value::Iter(b)) => a.py_eq(b),
            (Value::Func(a), Value::Func(b)) => Rc::ptr_eq(a, b),
            (Value::Obj(a), Value::Obj(b)) => a.eq(&**b) || matches!((a.plain(), b.plain()), (Some(a), Some(b)) if a.py_eq(&b)),
            (Value::Obj(a), Value::Tuple(b)) | (Value::Tuple(b), Value::Obj(a)) => {
                a.call("as a named tuple", Vec::new()).is_ok_and(|all| matches!(all, Value::Tuple(all) if all.py_eq(b)))
            }
            (Value::Obj(a), b) | (b, Value::Obj(a)) => a.plain().is_some_and(|a| a.py_eq(b)),
            _ => match (self.whole(), other.whole()) {
                (Some(a), Some(b)) => a == b,
                _ => matches!((self.number(), other.number()), (Some(a), Some(b)) if a == b),
            },
        }
    }
    fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::List(a), Value::List(b)) => a.same(b),
            (Value::Dict(a), Value::Dict(b)) => a.same(b),
            (Value::Set(a), Value::Set(b)) => a.same(b),
            (Value::Deque(a), Value::Deque(b)) => a.same(b),
            (Value::Iter(a), Value::Iter(b)) => a.py_eq(b),
            (Value::Obj(a), Value::Obj(b)) => a.address() == b.address(),
            _ => self.type_name() == other.type_name() && self.py_eq(other),
        }
    }
    fn py_hash(&self) -> u64 {
        match self {
            Value::None => 7,
            Value::Bool(v) => v.py_hash(),
            Value::Int(v) => v.py_hash(),
            Value::Float(v) => v.py_hash(),
            Value::Str(v) => v.py_hash(),
            Value::Bytes(v) => v.py_hash(),
            Value::Tuple(v) => v.py_hash(),
            Value::Func(v) => Rc::as_ptr(v) as *const u8 as u64,
            Value::Obj(v) => v.hash(),
            // only a frozenset gets here: it and a set are one type
            Value::Set(v) => v.py_hash(),
            _ => panic!("TypeError: unhashable type: '{}'", self.type_name()),
        }
    }
    fn unhashed(&self) -> Option<String> {
        match self {
            Value::List(v) => v.unhashed(),
            Value::Dict(v) => v.unhashed(),
            Value::Deque(v) => v.unhashed(),
            Value::Tuple(v) => v.unhashed(),
            Value::Obj(v) => v.unhashed(),
            _ => None,
        }
    }
    fn py_rich(&self, op: Cmp, other: &Value) -> Res<bool> {
        if let (Value::Dict(a), Value::Dict(b)) = (self, other) {
            return a.py_rich(op, b);
        }
        if let (Value::Obj(a), Value::Obj(b)) = (self, other) {
            if let Some(answer) = a.rich(op, &**b) {
                return answer;
            }
        }
        let (a, b) = (self.plain(), other.plain());
        if a.is_some() || b.is_some() {
            let (a, b) = (a.unwrap_or_else(|| self.clone()), b.unwrap_or_else(|| other.clone()));
            let said = |_| op.refused(&self.type_name(), &other.type_name());
            return a.py_rich(op, &b).map_err(said);
        }
        let compares = |v: &Value| matches!(v, Value::Obj(o) if o.compares());
        if compares(self) || compares(other) {
            cannot("comparing an object that has its own comparisons with one of another class");
        }
        if matches!(self, Value::Obj(_)) || matches!(other, Value::Obj(_)) {
            return Err(op.refused(&self.type_name(), &other.type_name()));
        }
        Ok(match op {
            Cmp::Lt => self.py_cmp(other)? == Ordering::Less,
            Cmp::Le => self.py_cmp(other).map_err(|e| op.say(e))? != Ordering::Greater,
            Cmp::Gt => other.py_cmp(self).map_err(|e| op.say(e))? == Ordering::Less,
            Cmp::Ge => other.py_cmp(self).map_err(|e| op.say(e))? != Ordering::Greater,
        })
    }
    fn py_cmp(&self, other: &Value) -> Res<Ordering> {
        match (self, other) {
            (Value::Obj(_), Value::Obj(_)) => Ok(if self.py_rich(Cmp::Lt, other)? {
                Ordering::Less
            } else if other.py_rich(Cmp::Lt, self)? {
                Ordering::Greater
            } else {
                Ordering::Equal
            }),
            (Value::Obj(a), b) if a.plain().is_some() => a.plain().map_or(Ok(Ordering::Equal), |a| a.py_cmp(b)),
            (a, Value::Obj(b)) if b.plain().is_some() => b.plain().map_or(Ok(Ordering::Equal), |b| a.py_cmp(&b)),
            (Value::Str(a), Value::Str(b)) => a.py_cmp(b),
            (Value::Bytes(a), Value::Bytes(b)) => a.py_cmp(b),
            (Value::List(a), Value::List(b)) => a.py_cmp(b),
            (Value::Tuple(a), Value::Tuple(b)) => a.py_cmp(b),
            (Value::Deque(a), Value::Deque(b)) => seq_cmp(&a.to_vec(), &b.to_vec()),
            _ => match (self.whole(), other.whole(), self.number(), other.number()) {
                (Some(a), Some(b), _, _) => Ok(a.cmp(&b)),
                (_, _, Some(a), Some(b)) => a.py_cmp(&b),
                _ => {
                    let (a, b) = (self.type_name(), other.type_name());
                    Err(Exc::new("TypeError", &format!("'<' not supported between instances of '{a}' and '{b}'")))
                }
            },
        }
    }
    fn to_value(&self) -> Value {
        self.clone()
    }
    fn from_value(value: &Value) -> Res<Value> {
        Ok(value.clone())
    }
    fn type_name(&self) -> String {
        match self {
            Value::None => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::Bytes(_) => "bytes",
            Value::List(_) => "list",
            Value::Tuple(_) => "tuple",
            Value::Dict(_) => "dict",
            Value::Set(_) => "set",
            Value::Deque(_) => "collections.deque",
            Value::Iter(_) => "generator",
            Value::Func(_) => "function",
            Value::Obj(v) => v.class_name(),
        }
        .to_string()
    }
    fn type_repr(&self) -> String {
        match self {
            Value::Dict(v) => v.type_repr(),
            Value::Obj(v) => v.qualified_name().to_string(),
            _ => self.type_name(),
        }
    }
    fn py_format(&self, spec: &str) -> Res<String> {
        match self {
            Value::Bool(v) => v.py_format(spec),
            Value::Int(v) => v.py_format(spec),
            Value::Float(v) => v.py_format(spec),
            Value::Str(v) => v.py_format(spec),
            Value::Obj(v) => v.format(spec),
            _ if spec.is_empty() => Ok(self.py_str()),
            _ => {
                let text = format!("unsupported format string passed to {}.__format__", self.type_name());
                Err(Exc::new("TypeError", &text))
            }
        }
    }
}

/// Read an attribute of an any-type value
pub fn attr(value: &Value, name: &str) -> Res<Value> {
    match value {
        Value::Obj(obj) => obj.attr(name),
        Value::Dict(v) if v.is_counter() => Err(no_attribute("Counter", name)),
        Value::Dict(_) => Err(no_attribute(&value.type_repr(), name)),
        _ => Err(no_attribute(&value.type_name(), name)),
    }
}

/// `left <op> right` when a type is only known at run time
pub fn binary(op: &str, left: &Value, right: &Value) -> Res<Value> {
    use Value::*;
    if let (Obj(_), _) | (_, Obj(_)) = (left, right) {
        let text = op == "%" && matches!(left, Str(_) | Bytes(_));
        let (a, b) = (left.plain(), right.plain().filter(|_| !text));
        if a.is_some() || b.is_some() {
            return binary(op, a.as_ref().unwrap_or(left), b.as_ref().unwrap_or(right));
        }
    }
    match (op, left, right) {
        ("+", Str(a), Str(b)) => return Ok(Str(a.add(b))),
        ("%", Bytes(a), b) => return modulo_bytes(a, b).map(Bytes),
        ("+", Bytes(a), Bytes(b)) => return Ok(Bytes(a.add(b))),
        ("*", Bytes(a), _) if right.whole().is_some() => return Ok(Bytes(a.times(right.whole().unwrap_or(0)))),
        ("*", _, Bytes(b)) if left.whole().is_some() => return Ok(Bytes(b.times(left.whole().unwrap_or(0)))),
        ("+", List(a), List(b)) => return Ok(List(a.plus(b))),
        ("+", Tuple(a), Tuple(b)) => return Ok(Tuple(a.plus(b))),
        ("*", Str(a), _) if right.whole().is_some() => return Ok(Str(a.times(right.whole().unwrap_or(0)))),
        ("*", _, Str(b)) if left.whole().is_some() => return Ok(Str(b.times(left.whole().unwrap_or(0)))),
        ("*", List(a), _) if right.whole().is_some() => return Ok(List(a.times(right.whole().unwrap_or(0)))),
        ("*", _, List(b)) if left.whole().is_some() => return Ok(List(b.times(left.whole().unwrap_or(0)))),
        ("*", Tuple(a), _) if right.whole().is_some() => return Ok(Tuple(a.times(right.whole().unwrap_or(0)))),
        ("*", _, Tuple(b)) if left.whole().is_some() => return Ok(Tuple(b.times(left.whole().unwrap_or(0)))),
        ("+" | "*", Deque(_), _) => cannot("adding or repeating deques of a type only known at run time"),
        ("-", Set(a), Set(b)) => return Ok(Set(a.difference(b))),
        ("|", Set(a), Set(b)) => return Ok(Set(a.union(b))),
        ("&", Set(a), Set(b)) => return Ok(Set(a.intersection(b))),
        ("+" | "-" | "&" | "|", Dict(a), Dict(b)) if a.is_counter() && b.is_counter() => return Ok(Dict(a.counted(op, b)?)),
        ("/", Str(_), Obj(b)) if b.classes().contains(&"PurePath") => return b.call("__rtruediv__", vec![left.clone()]),
        ("%", Str(text), _) => return Ok(Str(modulo_text(text, right)?)),
        (_, Obj(_), _) | (_, _, Obj(_)) => {
            let name = match op {
                "+" => "add",
                "-" => "sub",
                "*" => "mul",
                "/" => "truediv",
                "//" => "floordiv",
                "%" => "mod",
                "<<" => "lshift",
                ">>" => "rshift",
                "&" => "and",
                "|" => "or",
                "^" => "xor",
                "@" => "matmul",
                _ => "pow",
            };
            for (me, other, name) in [(left, right, format!("__{name}__")), (right, left, format!("__r{name}__"))] {
                let Obj(obj) = me else { continue };
                let missing = no_attribute(obj.class_name(), &name).obj_str();
                match obj.call(&name, vec![other.clone()]) {
                    Err(e) if e.is("AttributeError") && e.obj_str() == missing => {}
                    done => return done,
                }
            }
            return Err(bad_operands(op, left, right));
        }
        _ => {}
    }
    if let (Some(a), Some(b)) = (left.whole(), right.whole()) {
        let too_big = || Exc::new("OverflowError", "whole number too large for the converted program");
        return Ok(match op {
            "+" => Int(a.checked_add(b).ok_or_else(too_big)?),
            "-" => Int(a.checked_sub(b).ok_or_else(too_big)?),
            "*" => Int(a.checked_mul(b).ok_or_else(too_big)?),
            "/" => Float(divide(a as f64, b as f64)?),
            "//" => Int(floordiv(a, b)?),
            "%" => Int(modulo(a, b)?),
            "**" if b < 0 => Float((a as f64).powf(b as f64)),
            "**" => Int(power(a, b)?),
            "&" => Int(a & b),
            "|" => Int(a | b),
            "^" => Int(a ^ b),
            "<<" => Int(shift_left(a, b)?),
            ">>" => Int(shift_right(a, b)?),
            _ => return Err(bad_operands(op, left, right)),
        });
    }
    if let (Some(a), Some(b)) = (left.number(), right.number()) {
        return Ok(Float(match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => divide(a, b)?,
            "//" => floordiv(a, b)?,
            "%" => modulo(a, b)?,
            "**" => a.powf(b),
            _ => return Err(bad_operands(op, left, right)),
        }));
    }
    Err(bad_operands(op, left, right))
}

/// `left <op>= right`: a list, set, dict or deque is changed where it is, so
/// every name it goes by sees the change. The result is stored back in `left`
pub fn augmented(op: &str, left: &Value, right: &Value) -> Res<Value> {
    match (op, left, right) {
        ("+", Value::List(a), _) => a.extend(right.iter()?),
        ("+", Value::Deque(a), _) => a.extend(right.iter()?),
        ("*", Value::List(a), _) if right.whole().is_some() => a.repeat(right.whole().unwrap_or(0)),
        ("*", Value::Deque(_), _) => cannot("*= on a deque of a type only known at run time"),
        ("|", Value::Set(a), Value::Set(b)) => a.update(b.iter()),
        ("&", Value::Set(a), Value::Set(b)) => a.intersection_update(b),
        ("-", Value::Set(a), Value::Set(b)) => a.difference_update(b),
        ("^", Value::Set(a), Value::Set(b)) => a.symmetric_difference_update(b),
        ("|", Value::Dict(a), Value::Dict(b)) => a.combine(op, b)?,
        ("+" | "-" | "&", Value::Dict(a), Value::Dict(b)) if a.is_counter() => a.combine(op, b)?,
        ("|", Value::Dict(_), _) => cannot("|= with something other than a dict on a value of unknown type"),
        _ => return binary(op, left, right),
    }
    Ok(left.clone())
}

/// `template % value`: a tuple gives several values, anything else is one
pub fn modulo_text(template: &str, value: &Value) -> Res<Str> {
    if let Some(parts) = value.named_tuple() {
        return modulo_text(template, &parts);
    }
    let (values, mapping, spare) = match value {
        Value::Tuple(items) => (items.iter().collect::<Vec<Value>>(), None, false),
        Value::Dict(map) => (vec![value.clone()], Some(map), true),
        // anything that can be indexed may be left unused
        Value::List(_) | Value::Bytes(_) => (vec![value.clone()], None, true),
        _ => (vec![value.clone()], None, false),
    };
    let row = if let (Value::Obj(_), Value::Dict(row)) = (value, by_names(value)) { Some(row) } else { None };
    let (mapping, spare) = (mapping.or(row.as_ref()), spare || row.is_some());
    logging::render(template, &values, mapping, spare, false).map(Str::from)
}

/// `template % value` for bytes
pub fn modulo_bytes(template: &Bytes, value: &Value) -> Res<Bytes> {
    let (values, spare) = match value {
        Value::Tuple(items) => (items.iter().collect::<Vec<Value>>(), false),
        Value::Dict(_) | Value::List(_) | Value::Bytes(_) => (vec![value.clone()], true),
        _ => (vec![value.clone()], false),
    };
    logging::percent_bytes(template, &values, spare).map(Bytes::from)
}

/// A value's type as the messages of operators name it
fn operand_name(value: &Value) -> String {
    match value {
        Value::Obj(v) if v.class_name().starts_with("sqlite3.") => v.class_name().to_string(),
        _ => class_name(value).to_string(),
    }
}

fn bad_operands(op: &str, left: &Value, right: &Value) -> Exc {
    let (a, b) = (operand_name(left), operand_name(right));
    let op = if op == "**" { "** or pow()" } else { op };
    let text = match (op, left) {
        ("+", Value::Str(_)) => format!("can only concatenate str (not \"{b}\") to str"),
        ("+", Value::Bytes(_)) => format!("can't concat {b} to bytes"),
        ("+", Value::List(_) | Value::Tuple(_)) => format!("can only concatenate {a} (not \"{b}\") to {a}"),
        _ => format!("unsupported operand type(s) for {op}: '{a}' and '{b}'"),
    };
    Exc::new("TypeError", &text)
}

/// Call a method of an any-type value
pub fn call(value: &Value, name: &str, args: Vec<Value>) -> Res<Value> {
    let arg = |i: usize| -> Res<Value> {
        args.get(i).cloned().ok_or_else(|| Exc::new("TypeError", &format!("{name}() is missing an argument")))
    };
    if let Some(most) = most_arguments(value, name) {
        takes_at_most(name, &args, most)?;
    }
    let bound = |i: usize| -> Res<Option<i64>> { args.get(i).map_or(Ok(None), Option::<i64>::from_value) };
    Ok(match (value, name) {
        (Value::Obj(obj), _) => return obj.call(name, args),
        (Value::Bytes(v), _) => return bytes_call(v, name, &args),
        (Value::Str(v), "encode") => return str_encode(v, &args),
        (Value::Str(v), _) => return str_call(v, name, &args),
        (Value::List(v), "append") => v.append(arg(0)?).to_value(),
        (Value::List(v), "extend") => v.extend(arg(0)?.iter()?).to_value(),
        (Value::List(v), "insert") => v.insert(i64::from_value(&arg(0)?)?, arg(1)?).to_value(),
        (Value::List(v), "pop") if args.is_empty() => v.pop()?,
        (Value::List(v), "pop") => v.pop_at(i64::from_value(&arg(0)?)?)?,
        (Value::List(v), "remove") => v.remove(&arg(0)?)?.to_value(),
        (Value::List(v), "index") => v.index_between(&arg(0)?, bound(1)?, bound(2)?)?.to_value(),
        (Value::Tuple(v), "index") => v.index_between(&arg(0)?, bound(1)?, bound(2)?)?.to_value(),
        (Value::Tuple(v), "count") => v.count(&arg(0)?).to_value(),
        (Value::List(v), "count") => v.count(&arg(0)?).to_value(),
        (Value::List(v), "copy") => v.copy().to_value(),
        (Value::List(v), "clear") => v.clear().to_value(),
        (Value::List(v), "reverse") => v.reverse().to_value(),
        (Value::List(v), "sort") => v.sort(false)?.to_value(),
        (Value::Dict(v), "get") if args.len() < 2 => v.get(&key(arg(0)?)?).unwrap_or(Value::None),
        (Value::Dict(v), "popitem") => v.popitem()?.to_value(),
        (Value::Dict(v), "get") => v.get_or(&key(arg(0)?)?, arg(1)?),
        (Value::Dict(v), "keys") => List::collect(v.iter()).to_value(),
        (Value::Dict(v), "values") => List::collect(v.values()).to_value(),
        (Value::Dict(v), "items") => List::collect(v.items().map(|pair| pair.to_value())).to_value(),
        (Value::Dict(v), "pop") if args.len() < 2 => v.pop(&arg(0)?)?,
        (Value::Dict(v), "pop") => v.pop_or(&key(arg(0)?)?, arg(1)?),
        (Value::Dict(v), "setdefault") => v.setdefault(key(arg(0)?)?, arg(1).unwrap_or(Value::None)),
        (Value::Dict(_), "update") if args.is_empty() => Value::None,
        (Value::Dict(v), "update") if v.is_counter() => v.count_value("+", &arg(0)?, Ok)?.to_value(),
        (Value::Dict(v), "subtract") if v.is_counter() => args.first().map_or(Ok(()), |from| v.count_value("-", from, Ok))?.to_value(),
        (Value::Dict(v), "most_common") => v.most_common(bound(0)?)?.into_value(),
        (Value::Dict(v), "elements") => Value::Iter(v.elements()?),
        (Value::Dict(v), "total") => v.total()?,
        (Value::Dict(v), "update") => match by_names(&arg(0)?) {
            Value::Dict(other) => v.update(other.items()).to_value(),
            other => return wrong_type("dict", &other),
        },
        (Value::Dict(v), "copy") => v.copy().to_value(),
        (Value::Dict(v), "clear") => v.clear().to_value(),
        (Value::Set(v), "add") => v.add(key(arg(0)?)?).to_value(),
        (Value::Set(v), "discard") => v.discard(&key(arg(0)?)?).to_value(),
        (Value::Set(v), "remove") => v.remove(&arg(0)?)?.to_value(),
        (Value::Deque(v), "append") => v.append(arg(0)?).to_value(),
        (Value::Deque(v), "appendleft") => v.appendleft(arg(0)?).to_value(),
        (Value::Deque(v), "extend") => v.extend(arg(0)?.iter()?).to_value(),
        (Value::Deque(v), "pop") => v.pop()?,
        (Value::Deque(v), "popleft") => v.popleft()?,
        (Value::Deque(v), "rotate") => v.rotate(args.first().map_or(Ok(1), i64::from_value)?).to_value(),
        (Value::Deque(v), "reverse") => v.reverse().to_value(),
        (Value::Deque(v), "clear") => v.clear().to_value(),
        (Value::Deque(v), "copy") => Value::Deque(v.copy()),
        _ => return Err(missing_method(&value.type_name(), name)),
    })
}

pub fn call_kw(value: &Value, name: &str, args: Vec<Value>, kwargs: Vec<(&str, Value)>) -> Res<Value> {
    if kwargs.is_empty() {
        return call(value, name, args);
    }
    match value {
        Value::Str(v) if name == "format" => Ok(str_format(v, &args, &kwargs)?.to_value()),
        Value::Str(_) | Value::Bytes(_) => call(value, name, by_position(name, args, kwargs)?),
        Value::List(v) if name == "sort" => {
            takes_at_most(name, &args, 0)?;
            let mut reverse = false;
            for (key, given) in kwargs {
                match key {
                    "reverse" => reverse = given.truthy(),
                    "key" if matches!(given, Value::None) => {}
                    _ => cannot("sort() with a key on a list of a type only known at run time"),
                }
            }
            Ok(v.sort(reverse)?.to_value())
        }
        // the mapping given by position goes in first, then the named entries
        Value::Dict(v) if name == "update" => {
            takes_at_most(name, &args, 1)?;
            if !args.is_empty() {
                call(value, name, args)?;
            }
            for (key, given) in kwargs {
                v.update(std::iter::once((Value::Str(Str::from(key)), given)));
            }
            Ok(Value::None)
        }
        Value::Dict(v) if name == "subtract" && v.is_counter() => {
            takes_at_most(name, &args, 1)?;
            call(value, name, args)?;
            let named = kwargs.into_iter().map(|(key, given)| (Value::Str(Str::from(key)), given));
            Ok(v.count_all("-", named)?.to_value())
        }
        Value::Dict(_) if name == "most_common" && args.is_empty() && kwargs.len() == 1 && kwargs[0].0 == "n" => {
            call(value, name, vec![kwargs[0].1.clone()])
        }
        Value::Obj(o) => o.call_kw(name, args, kwargs),
        _ => cannot(&format!("keyword arguments for {name}() on a value of unknown type")),
    }
}

/// How many arguments a method of a list, dict, set or tuple takes at most
fn most_arguments(value: &Value, name: &str) -> Option<usize> {
    Some(match (value, name) {
        (Value::List(_), "sort" | "copy" | "clear" | "reverse") => 0,
        (Value::List(_), "append" | "extend" | "pop" | "remove" | "count") => 1,
        (Value::List(_), "insert") => 2,
        (Value::List(_) | Value::Tuple(_), "index") => 3,
        (Value::Tuple(_), "count") => 1,
        (Value::Dict(_), "keys" | "values" | "items" | "copy" | "clear" | "popitem") => 0,
        (Value::Dict(_), "elements" | "total") => 0,
        (Value::Dict(_), "update" | "subtract" | "most_common") => 1,
        (Value::Dict(_), "get" | "pop" | "setdefault") => 2,
        (Value::Set(_), "add" | "discard" | "remove") => 1,
        (Value::Deque(_), "pop" | "popleft" | "reverse" | "clear" | "copy") => 0,
        (Value::Deque(_), "append" | "appendleft" | "extend" | "rotate") => 1,
        _ => return None,
    })
}

/// A method this support code does not have. Python has it on some built-in
/// types, and then the program stops instead of raising `AttributeError`
fn missing_method(type_name: &str, name: &str) -> Exc {
    let has = match type_name {
        "str" => "format_map istitle maketrans translate",
        "list" => "",
        "collections.deque" => "count extendleft index insert remove",
        "dict" => "fromkeys",
        "set" => "clear copy difference difference_update intersection intersection_update isdisjoint issubset issuperset pop symmetric_difference symmetric_difference_update union update",
        "int" | "bool" => "as_integer_ratio bit_count bit_length conjugate from_bytes is_integer to_bytes",
        "float" => "as_integer_ratio conjugate fromhex hex is_integer",
        _ => "",
    };
    if has.split(' ').any(|known| known == name) {
        cannot(&format!("the method {name} of a {type_name} whose type is not known at conversion time"));
    }
    no_attribute(type_name, name)
}

/// Call a method on a str of a type only known at run time
fn str_call(v: &Str, name: &str, args: &[Value]) -> Res<Value> {
    let most = match name {
        "format" => usize::MAX,
        "lower" | "upper" | "title" | "capitalize" | "swapcase" | "casefold" => 0,
        "isdigit" | "isalpha" | "isalnum" | "isspace" | "isupper" | "islower" | "isidentifier" | "isnumeric" | "isdecimal" | "isascii" | "isprintable" => 0,
        "strip" | "lstrip" | "rstrip" | "removeprefix" | "removesuffix" | "partition" | "rpartition" => 1,
        "join" | "zfill" | "splitlines" | "expandtabs" => 1,
        "split" | "rsplit" | "ljust" | "rjust" | "center" => 2,
        "replace" | "startswith" | "endswith" | "find" | "rfind" | "index" | "rindex" | "count" => 3,
        _ => return Err(missing_method("str", name)),
    };
    takes_at_most(name, args, most)?;
    let arg = |i: usize| -> Res<&Value> {
        args.get(i).ok_or_else(|| Exc::new("TypeError", &format!("{name}() is missing an argument")))
    };
    let text = |i: usize| arg(i).and_then(Str::from_value);
    let maybe = |i: usize| -> Res<Option<Str>> { args.get(i).map_or(Ok(None), Option::<Str>::from_value) };
    let int = |i: usize, default: i64| args.get(i).map_or(Ok(default), i64::from_value);
    let bound = |i: usize| -> Res<Option<i64>> { args.get(i).map_or(Ok(None), Option::<i64>::from_value) };
    let fill = || maybe(1).map(|f| f.unwrap_or_else(|| s(" ")));
    Ok(match name {
        "format" => str_format(v, args, &[])?.to_value(),
        "lower" | "casefold" => v.lower().to_value(),
        "upper" => v.upper().to_value(),
        "title" => v.title().to_value(),
        "capitalize" => v.capitalize().to_value(),
        "swapcase" => v.swapcase().to_value(),
        "isdigit" | "isnumeric" | "isdecimal" => v.isdigit().to_value(),
        "isalpha" => v.isalpha().to_value(),
        "isalnum" => v.isalnum().to_value(),
        "isspace" => v.isspace().to_value(),
        "isupper" => v.isupper().to_value(),
        "islower" => v.islower().to_value(),
        "isidentifier" => v.isidentifier().to_value(),
        "isascii" => v.is_ascii().to_value(),
        "isprintable" => v.isprintable().to_value(),
        "strip" => v.strip(maybe(0)?.as_ref()).to_value(),
        "lstrip" => v.lstrip(maybe(0)?.as_ref()).to_value(),
        "rstrip" => v.rstrip(maybe(0)?.as_ref()).to_value(),
        "removeprefix" => v.removeprefix(&text(0)?).to_value(),
        "removesuffix" => v.removesuffix(&text(0)?).to_value(),
        "partition" | "rpartition" => {
            let sep = text(0)?;
            if sep.is_empty() {
                return Err(Exc::new("ValueError", "empty separator"));
            }
            if name == "partition" { v.partition(&sep).to_value() } else { v.rpartition(&sep).to_value() }
        }
        "join" => v.join(arg(0)?.iter()?.map(|x| Str::from_value(&x)).collect::<Res<Vec<Str>>>()?.into_iter()).to_value(),
        "zfill" => v.zfill(int(0, 0)?).to_value(),
        "splitlines" => v.splitlines(args.first().is_some_and(Value::truthy)).into_value(),
        "expandtabs" => v.expandtabs(int(0, 8)?).to_value(),
        "split" => v.split(maybe(0)?.as_ref(), int(1, -1)?)?.into_value(),
        "rsplit" => v.rsplit(maybe(0)?.as_ref(), int(1, -1)?)?.into_value(),
        "ljust" => v.ljust(i64::from_value(arg(0)?)?, &fill()?).to_value(),
        "rjust" => v.rjust(i64::from_value(arg(0)?)?, &fill()?).to_value(),
        "center" => v.center(i64::from_value(arg(0)?)?, &fill()?).to_value(),
        "replace" => v.swap(&text(0)?, &text(1)?, int(2, -1)?).to_value(),
        "startswith" | "endswith" => {
            let end = name == "endswith";
            let parts = match arg(0)? {
                Value::Str(part) => vec![part.clone()],
                Value::Tuple(parts) => parts.iter().map(|p| Str::from_value(&p)).collect::<Res<Vec<Str>>>()?,
                other => {
                    let wanted = format!("{name} first arg must be str or a tuple of str, not {}", other.type_name());
                    return Err(Exc::new("TypeError", &wanted));
                }
            };
            let (start, stop) = (bound(1)?, bound(2)?);
            parts.iter().any(|part| v.affixed(part, start, stop, end)).to_value()
        }
        "find" | "rfind" => v.position(&text(0)?, bound(1)?, bound(2)?, name == "rfind").to_value(),
        "index" | "rindex" => v.index_of(&text(0)?, bound(1)?, bound(2)?, name == "rindex")?.to_value(),
        "count" => v.count_of(&text(0)?, bound(1)?, bound(2)?).to_value(),
        _ => return Err(missing_method("str", name)),
    })
}

// ------------------------------------------------------------- numbers ----

pub trait Number: Copy {
    fn floordiv(self, other: Self) -> Option<Self>;
    fn modulo(self, other: Self) -> Option<Self>;
    const WHOLE: bool;
}
impl Number for i64 {
    const WHOLE: bool = true;
    fn floordiv(self, other: i64) -> Option<i64> {
        let q = self.checked_div(other)?;
        Some(if self % other != 0 && (self < 0) != (other < 0) { q - 1 } else { q })
    }
    fn modulo(self, other: i64) -> Option<i64> {
        let r = self.checked_rem(other)?;
        Some(if r != 0 && (r < 0) != (other < 0) { r + other } else { r })
    }
}
impl Number for f64 {
    const WHOLE: bool = false;
    fn floordiv(self, other: f64) -> Option<f64> {
        let r = self.modulo(other)?;
        Some(((self - r) / other).round())
    }
    fn modulo(self, other: f64) -> Option<f64> {
        if other == 0.0 {
            return None;
        }
        let r = self % other;
        Some(if r != 0.0 && (r < 0.0) != (other < 0.0) { r + other } else if r == 0.0 { 0.0f64.copysign(other) } else { r })
    }
}

fn zero_division(text: &str) -> Exc {
    Exc::new("ZeroDivisionError", text)
}
pub fn divide(a: f64, b: f64) -> Res<f64> {
    if b == 0.0 { Err(zero_division("division by zero")) } else { Ok(a / b) }
}
pub fn divide_int(a: i64, b: i64) -> Res<f64> {
    divide(a as f64, b as f64)
}
pub fn floordiv<T: Number>(a: T, b: T) -> Res<T> {
    let text = if T::WHOLE { "integer division or modulo by zero" } else { "float floor division by zero" };
    a.floordiv(b).ok_or_else(|| zero_division(text))
}
pub fn modulo<T: Number>(a: T, b: T) -> Res<T> {
    a.modulo(b).ok_or_else(|| zero_division(if T::WHOLE { "integer modulo by zero" } else { "float modulo" }))
}
pub fn power(a: i64, b: i64) -> Res<i64> {
    if b < 0 {
        return Err(Exc::new("ValueError", "a whole number to a negative power is not supported here"));
    }
    a.checked_pow(b.min(u32::MAX as i64) as u32)
        .ok_or_else(|| Exc::new("OverflowError", "whole number too large for the converted program"))
}

/// `a << b`: Python's whole numbers have no limit, so a result that does not
/// fit in 64 bits stops the program instead of losing bits
pub fn shift_left(a: i64, b: i64) -> Res<i64> {
    if b < 0 {
        return Err(Exc::new("ValueError", "negative shift count"));
    }
    if a == 0 {
        return Ok(0);
    }
    if b < 64 && (a << b) >> b == a {
        Ok(a << b)
    } else {
        Err(Exc::new("OverflowError", "whole number too large for the converted program"))
    }
}
/// `(a << b) & mask`. A mask of zero or more keeps only low bits, so the bits
/// that do not fit do not matter
pub fn shift_and(a: i64, b: i64, mask: i64) -> Res<i64> {
    if mask < 0 {
        return Ok(shift_left(a, b)? & mask);
    }
    if b < 0 {
        return Err(Exc::new("ValueError", "negative shift count"));
    }
    Ok(if b < 64 { (a << b) & mask } else { 0 })
}
/// `mask & (a << b)`, taking its parts in the order Python works them out
pub fn and_shift(mask: i64, a: i64, b: i64) -> Res<i64> {
    shift_and(a, b, mask)
}
pub fn shift_right(a: i64, b: i64) -> Res<i64> {
    if b < 0 {
        return Err(Exc::new("ValueError", "negative shift count"));
    }
    Ok(a >> b.min(63))
}

pub fn int_from_str(text: &Str, base: i64) -> Res<i64> {
    let (negative, radix, digits) = int_digits(text, base)?;
    let signed = format!("{}{digits}", if negative { "-" } else { "" });
    i64::from_str_radix(&signed, radix).map_err(|_| Exc::new("OverflowError", "whole number too large for the converted program"))
}
/// `int(text, base) % n`: what is left of a number of any size, such as a whole
/// digest, which is small again
pub fn int_from_str_mod(text: &Str, base: i64, n: i64) -> Res<i64> {
    let (negative, radix, digits) = int_digits(text, base)?;
    if n == 0 {
        return Err(Exc::new("ZeroDivisionError", "integer modulo by zero"));
    }
    let by = i128::from(n);
    let left = digits.chars().filter_map(|c| c.to_digit(radix)).fold(0, |left, d| (left * i128::from(radix) + i128::from(d)) % by.abs());
    let left = if negative { -left } else { left };
    Ok(((left % by + by) % by) as i64)
}
/// Whether a number in a text is below zero, its base, and its digits
fn int_digits(text: &Str, base: i64) -> Res<(bool, u32, String)> {
    if base != 0 && !(2..=36).contains(&base) {
        return Err(Exc::new("ValueError", "int() base must be >= 2 and <= 36, or 0"));
    }
    let bad = || Exc::new("ValueError", &format!("invalid literal for int() with base {base}: {}", str_repr(text)));
    let body = text.trim_matches(is_space);
    let (negative, body) = match body.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, body.strip_prefix('+').unwrap_or(body)),
    };
    let low = body.to_ascii_lowercase();
    let named = [(16, "0x"), (8, "0o"), (2, "0b")].into_iter().find(|(radix, mark)| (base == 0 || base == *radix) && low.starts_with(mark));
    let (radix, mut digits) = match named {
        Some((radix, _)) => (radix as u32, &low[2..]),
        None => (if base == 0 { 10 } else { base as u32 }, &low[..]),
    };
    // an underscore stands between two digits, or right after the prefix
    if named.is_some() {
        digits = digits.strip_prefix('_').unwrap_or(digits);
    }
    if digits.chars().any(|c| !c.is_ascii() && c.is_numeric()) {
        cannot("int() of digits outside ASCII");
    }
    let odd = digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__");
    if odd || !digits.chars().all(|c| c == '_' || c.to_digit(radix).is_some()) {
        return Err(bad());
    }
    // with base 0 a decimal number does not start with 0
    if base == 0 && named.is_none() && digits.starts_with('0') && digits.chars().any(|c| c != '0' && c != '_') {
        return Err(bad());
    }
    Ok((negative, radix, digits.replace('_', "")))
}
/// `int(x, base)` when the type of `x` is only known at run time
pub fn int_with_base(value: &Value, base: i64) -> Res<i64> {
    match value {
        Value::Str(text) => int_from_str(text, base),
        Value::Bytes(data) => int_from_bytes(data, base),
        _ => Err(Exc::new("TypeError", "int() can't convert non-string with explicit base")),
    }
}
pub fn int_from_float(value: f64) -> Res<i64> {
    if value.is_nan() {
        return Err(Exc::new("ValueError", "cannot convert float NaN to integer"));
    }
    // 2**63 itself does not fit, while -2**63 does
    if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&value) {
        return Err(Exc::new("OverflowError", "whole number too large for the converted program"));
    }
    Ok(value as i64)
}
pub fn int_of(value: &Value) -> Res<i64> {
    if let Some(plain) = value.plain() {
        return int_of(&plain);
    }
    match value {
        Value::Str(text) => int_from_str(text, 10),
        Value::Bytes(data) => int_from_bytes(data, 10),
        Value::Float(f) => int_from_float(*f),
        _ => value.whole().ok_or_else(|| {
            let text = format!("int() argument must be a string, a bytes-like object or a real number, not '{}'", value.type_name());
            Exc::new("TypeError", &text)
        }),
    }
}
pub fn float_from_str(text: &Str) -> Res<f64> {
    let body = text.trim_matches(is_space).replace('_', "");
    let ok = body.chars().any(|c| c.is_ascii_digit())
        || matches!(body.trim_start_matches(['+', '-']).to_lowercase().as_str(), "inf" | "infinity" | "nan");
    body.parse::<f64>()
        .ok()
        .filter(|_| ok)
        .ok_or_else(|| Exc::new("ValueError", &format!("could not convert string to float: {}", str_repr(text))))
}
pub fn float_of(value: &Value) -> Res<f64> {
    if let Some(plain) = value.plain() {
        return float_of(&plain);
    }
    match value {
        Value::Str(text) => float_from_str(text),
        Value::Bytes(data) => float_from_bytes(data),
        _ => value.number().ok_or_else(|| {
            let text = format!("float() argument must be a string or a real number, not '{}'", value.type_name());
            Exc::new("TypeError", &text)
        }),
    }
}

/// `round(x)`: halves go to the even neighbour
pub fn round(x: f64) -> Res<i64> {
    int_from_float(x.round_ties_even())
}
/// `round(x, digits)`
pub fn round_to(x: f64, digits: i64) -> f64 {
    if !x.is_finite() || digits > 300 {
        return x;
    }
    if digits >= 0 {
        return format!("{:.*}", digits as usize, x).parse().unwrap_or(x);
    }
    let scale = 10f64.powi(-digits as i32);
    (x / scale).round_ties_even() * scale
}

/// `round(x)` where only the running program knows what `x` is
pub fn round_whole(x: &Value) -> Res<i64> {
    match x.whole() {
        Some(n) => Ok(n),
        None => round(cast::<f64>(x)?),
    }
}
/// `round(x, digits)` of the same: an int gives an int
pub fn round_value(x: &Value, digits: i64) -> Res<Value> {
    let Some(n) = x.whole() else { return Ok(Value::Float(round_to(cast::<f64>(x)?, digits))) };
    if digits >= 0 {
        return Ok(Value::Int(n));
    }
    // to the nearest ten, hundred and so on, halves going to the even one
    let scale = 10i128.pow(digits.unsigned_abs().min(30) as u32);
    let (mut tens, rest) = ((n as i128).div_euclid(scale), (n as i128).rem_euclid(scale));
    if 2 * rest > scale || (2 * rest == scale && tens % 2 != 0) {
        tens += 1;
    }
    let made = i64::try_from(tens * scale).map_err(|_| Exc::new("OverflowError", "the rounded number does not fit in 64 bits"))?;
    Ok(Value::Int(made))
}

/// Python's shortest exact text for a float
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x.is_infinite() {
        return (if x > 0.0 { "inf" } else { "-inf" }).to_string();
    }
    let mut sci = format!("{x:e}");
    let count = sci.bytes().take_while(|b| *b != b'e').filter(u8::is_ascii_digit).count();
    let mut plain = format!("{x}");
    if count > 14 {
        // halfway between two equally short texts Python takes the even one
        let even = format!("{:.*e}", count - 1, x);
        if even != sci && even.parse() == Ok(x) {
            let exp: i32 = even.rsplit('e').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            plain = format!("{:.*}", (count as i32 - 1 - exp).max(0) as usize, x);
            sci = even;
        }
    }
    let (digits, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if (-4..16).contains(&exp) {
        return if plain.contains('.') { plain } else { plain + ".0" };
    }
    format!("{digits}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
}

// ---------------------------------------------------------- formatting ----

struct Spec {
    fill: char,
    align: Option<char>,
    sign: char,
    alternate: bool,
    width: usize,
    group: Option<char>,
    precision: Option<usize>,
    kind: char,
}

fn parse_spec(spec: &str) -> Res<Spec> {
    let chars: Vec<char> = spec.chars().collect();
    let mut out = Spec { fill: ' ', align: None, sign: '-', alternate: false, width: 0, group: None, precision: None, kind: ' ' };
    let mut i = 0;
    let is_align = |c: Option<&char>| c.is_some_and(|c| "<>=^".contains(*c));
    if is_align(chars.get(1)) {
        (out.fill, out.align, i) = (chars[0], Some(chars[1]), 2);
    } else if is_align(chars.first()) {
        (out.align, i) = (Some(chars[0]), 1);
    }
    if let Some(c) = chars.get(i).filter(|c| "+- ".contains(**c)) {
        (out.sign, i) = (*c, i + 1);
    }
    if chars.get(i) == Some(&'#') {
        (out.alternate, i) = (true, i + 1);
    }
    if chars.get(i) == Some(&'0') {
        if out.align.is_none() {
            (out.fill, out.align) = ('0', Some('='));
        }
        i += 1;
    }
    let number = |i: &mut usize| {
        let start = *i;
        while chars.get(*i).is_some_and(char::is_ascii_digit) {
            *i += 1;
        }
        chars[start..*i].iter().collect::<String>().parse::<usize>().ok()
    };
    out.width = number(&mut i).unwrap_or(0);
    if let Some(c) = chars.get(i).filter(|c| ",_".contains(**c)) {
        (out.group, i) = (Some(*c), i + 1);
    }
    if chars.get(i) == Some(&'.') {
        i += 1;
        out.precision = Some(number(&mut i).ok_or_else(|| Exc::new("ValueError", "Format specifier missing precision"))?);
    }
    if let Some(c) = chars.get(i) {
        (out.kind, i) = (*c, i + 1);
    }
    if i < chars.len() {
        return Err(Exc::new("ValueError", &format!("Invalid format specifier '{spec}'")));
    }
    Ok(out)
}

fn pad(text: &str, width: usize, align: char, fill: char) -> String {
    let gap = width.saturating_sub(text.chars().count());
    let side = |k: usize| std::iter::repeat(fill).take(k).collect::<String>();
    match align {
        '<' => format!("{text}{}", side(gap)),
        '^' => format!("{}{text}{}", side(gap / 2), side(gap - gap / 2)),
        '=' => {
            let split = usize::from(text.starts_with(['+', '-', ' ']));
            format!("{}{}{}", &text[..split], side(gap), &text[split..])
        }
        _ => format!("{}{text}", side(gap)),
    }
}

fn grouped(digits: &str, every: usize, mark: char) -> String {
    let (whole, rest) = digits.split_at(digits.find(['.', 'e']).unwrap_or(digits.len()));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % every == 0 {
            out.push(mark);
        }
        out.push(c);
    }
    out + rest
}

fn finish_number(spec: &Spec, negative: bool, prefix: &str, digits: String) -> String {
    let sign = match (negative, spec.sign) {
        (true, _) => "-",
        (false, '+') => "+",
        (false, ' ') => " ",
        _ => "",
    };
    let digits = match spec.group {
        Some(mark) => grouped(&digits, if "xXbo".contains(spec.kind) { 4 } else { 3 }, mark),
        None => digits,
    };
    pad(&format!("{sign}{prefix}{digits}"), spec.width, spec.align.unwrap_or('>'), spec.fill)
}

fn bad_code(kind: char, name: &str) -> Exc {
    Exc::new("ValueError", &format!("Unknown format code '{kind}' for object of type '{name}'"))
}

pub fn format_str(text: &str, spec: &str) -> Res<String> {
    let spec = parse_spec(spec)?;
    if !" s".contains(spec.kind) {
        return Err(bad_code(spec.kind, "str"));
    }
    let cut: String = text.chars().take(spec.precision.unwrap_or(usize::MAX)).collect();
    Ok(pad(&cut, spec.width, spec.align.unwrap_or('<'), spec.fill))
}

pub fn format_int(value: i64, text: &str) -> Res<String> {
    let spec = parse_spec(text)?;
    let size = value.unsigned_abs();
    let mark = |p: &'static str| if spec.alternate { p } else { "" };
    let (prefix, digits) = match spec.kind {
        ' ' | 'd' | 'n' => ("", size.to_string()),
        'x' => (mark("0x"), format!("{size:x}")),
        'X' => (mark("0X"), format!("{size:X}")),
        'b' => (mark("0b"), format!("{size:b}")),
        'o' => (mark("0o"), format!("{size:o}")),
        'c' => ("", char::from_u32(size as u32).unwrap_or(' ').to_string()),
        'e' | 'E' | 'f' | 'F' | 'g' | 'G' | '%' => return format_float(value as f64, text),
        other => return Err(bad_code(other, "int")),
    };
    Ok(finish_number(&spec, value < 0, prefix, digits))
}

fn exponent(size: f64, precision: usize) -> String {
    let sci = format!("{size:.precision$e}");
    let (digits, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    format!("{digits}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
}

fn general(size: f64, precision: usize, keep_point: bool) -> String {
    let precision = precision.max(1);
    let sci = format!("{size:.*e}", precision - 1);
    let exp: i32 = sci.split_once('e').and_then(|(_, e)| e.parse().ok()).unwrap_or(0);
    let limit = precision as i32 - i32::from(keep_point);
    if (-4..limit.max(0)).contains(&exp) || (exp == 0 && !keep_point) {
        let plain = format!("{size:.*}", (precision as i32 - 1 - exp).max(0) as usize);
        let plain = if plain.contains('.') { plain.trim_end_matches('0').trim_end_matches('.').to_string() } else { plain };
        return if keep_point && !plain.contains('.') { plain + ".0" } else { plain };
    }
    let text = exponent(size, precision - 1);
    let (digits, exp) = text.split_once('e').unwrap_or((&text, "+00"));
    let digits = if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { digits };
    format!("{digits}e{exp}")
}

pub fn format_float(value: f64, text: &str) -> Res<String> {
    let spec = parse_spec(text)?;
    let size = value.abs();
    let places = spec.precision.unwrap_or(6);
    let digits = if !size.is_finite() {
        float_repr(size)
    } else {
        match spec.kind {
            ' ' if spec.precision.is_none() => float_repr(size),
            ' ' => general(size, places, true),
            'f' | 'F' => format!("{size:.places$}"),
            'e' => exponent(size, places),
            'E' => exponent(size, places).to_uppercase(),
            'g' | 'n' => general(size, places, false),
            'G' => general(size, places, false).to_uppercase(),
            '%' => format!("{:.places$}%", size * 100.0),
            other => return Err(bad_code(other, "float")),
        }
    };
    Ok(finish_number(&spec, value.is_sign_negative() && !value.is_nan(), "", digits))
}

// ------------------------------------------------- built-in functions ----

pub fn range(start: i64, stop: i64, step: i64) -> Res<Range> {
    if step == 0 {
        return Err(Exc::new("ValueError", "range() arg 3 must not be zero"));
    }
    Ok(Range { next: start, stop, step })
}
pub struct Range {
    next: i64,
    stop: i64,
    step: i64,
}
impl Iterator for Range {
    type Item = i64;
    fn next(&mut self) -> Option<i64> {
        let i = self.next;
        if (self.step > 0 && i >= self.stop) || (self.step < 0 && i <= self.stop) {
            return None;
        }
        self.next += self.step;
        Some(i)
    }
}

pub fn sum_int(items: impl Iterator<Item = i64>) -> i64 {
    items.fold(0, |a, b| a + b)
}
/// Adds with the same error correction Python 3.12 uses
pub fn sum_float(items: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut lost) = (0.0f64, 0.0f64);
    for x in items {
        let t = sum + x;
        lost += if sum.abs() >= x.abs() { (sum - t) + x } else { (x - t) + sum };
        sum = t;
    }
    if lost != 0.0 && lost.is_finite() { sum + lost } else { sum }
}
pub fn sum_value(items: impl Iterator<Item = Value>, start: Value) -> Res<Value> {
    let mut total = start;
    // what rounding lost while the total is a float, as `sum_float` keeps it
    let mut lost = 0.0f64;
    let settle = |sum: f64, lost: f64| Value::Float(if lost != 0.0 && lost.is_finite() { sum + lost } else { sum });
    for item in items {
        total = match (&total, &item) {
            (Value::Float(sum), Value::Float(x)) => {
                let t = sum + x;
                lost += if sum.abs() >= x.abs() { (sum - t) + x } else { (x - t) + sum };
                Value::Float(t)
            }
            (Value::Float(sum), Value::Int(x)) => Value::Float(sum + *x as f64),
            (Value::Float(sum), Value::Bool(x)) => Value::Float(sum + f64::from(u8::from(*x))),
            (Value::Float(sum), _) => binary("+", &settle(*sum, std::mem::take(&mut lost)), &item)?,
            _ => binary("+", &total, &item)?,
        };
    }
    Ok(if let Value::Float(sum) = total { settle(sum, lost) } else { total })
}

fn pick<T: Py>(items: impl Iterator<Item = T>, want: Cmp) -> Res<Option<T>> {
    let mut best: Option<T> = None;
    for item in items {
        let better = match &best {
            None => true,
            Some(b) => item.py_rich(want, b)?,
        };
        if better {
            best = Some(item);
        }
    }
    Ok(best)
}
fn pick_by<T: Py, K: Py>(items: impl Iterator<Item = T>, mut key: impl FnMut(T) -> Res<K>, want: Cmp) -> Res<Option<T>> {
    let mut best: Option<(K, T)> = None;
    for item in items {
        let k = key(item.clone())?;
        let better = match &best {
            None => true,
            Some((b, _)) => k.py_rich(want, b)?,
        };
        if better {
            best = Some((k, item));
        }
    }
    Ok(best.map(|(_, item)| item))
}
fn not_empty<T>(name: &str, found: Option<T>) -> Res<T> {
    found.ok_or_else(|| Exc::new("ValueError", &format!("{name}() iterable argument is empty")))
}
/// What `max` or `min` was given with a `*`: a single value would be looked
/// into instead
pub fn several<T>(items: Vec<T>, name: &str) -> Res<Vec<T>> {
    match items.len() {
        0 => Err(Exc::new("TypeError", &format!("{name} expected at least 1 argument, got 0"))),
        1 => cannot(&format!("* in {name}() where it gives a single value")),
        _ => Ok(items),
    }
}
pub fn min_opt<T: Py>(items: impl Iterator<Item = T>) -> Res<Option<T>> {
    pick(items, Cmp::Lt)
}
pub fn max_opt<T: Py>(items: impl Iterator<Item = T>) -> Res<Option<T>> {
    pick(items, Cmp::Gt)
}
pub fn min<T: Py>(items: impl Iterator<Item = T>) -> Res<T> {
    not_empty("min", min_opt(items)?)
}
pub fn max<T: Py>(items: impl Iterator<Item = T>) -> Res<T> {
    not_empty("max", max_opt(items)?)
}
pub fn min_opt_by<T: Py, K: Py>(items: impl Iterator<Item = T>, key: impl FnMut(T) -> Res<K>) -> Res<Option<T>> {
    pick_by(items, key, Cmp::Lt)
}
pub fn max_opt_by<T: Py, K: Py>(items: impl Iterator<Item = T>, key: impl FnMut(T) -> Res<K>) -> Res<Option<T>> {
    pick_by(items, key, Cmp::Gt)
}
pub fn min_by<T: Py, K: Py>(items: impl Iterator<Item = T>, key: impl FnMut(T) -> Res<K>) -> Res<T> {
    not_empty("min", min_opt_by(items, key)?)
}
pub fn max_by<T: Py, K: Py>(items: impl Iterator<Item = T>, key: impl FnMut(T) -> Res<K>) -> Res<T> {
    not_empty("max", max_opt_by(items, key)?)
}

/// Merge sort: stable, and safe when comparing raises an exception
fn merge_sort<T>(mut items: Vec<T>, less: &mut dyn FnMut(&T, &T) -> Res<bool>) -> Res<Vec<T>> {
    if items.len() < 2 {
        return Ok(items);
    }
    let right = merge_sort(items.split_off(items.len() / 2), less)?;
    let left = merge_sort(items, less)?;
    let mut out = Vec::with_capacity(left.len() + right.len());
    let (mut left, mut right) = (left.into_iter().peekable(), right.into_iter().peekable());
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        let take_right = less(b, a)?;
        out.extend(if take_right { right.next() } else { left.next() });
    }
    out.extend(left);
    out.extend(right);
    Ok(out)
}
pub fn sorted<T: Py>(items: impl Iterator<Item = T>, reverse: bool) -> Res<List<T>> {
    merge_sort(items.collect(), &mut |a: &T, b: &T| if reverse { lt(b, a) } else { lt(a, b) }).map(List::new)
}
pub fn sorted_by<T: Py, K: Py>(items: impl Iterator<Item = T>, mut key: impl FnMut(T) -> Res<K>, reverse: bool) -> Res<List<T>> {
    let keyed = items.map(|x| Ok((key(x.clone())?, x))).collect::<Res<Vec<(K, T)>>>()?;
    let sorted = merge_sort(keyed, &mut |a: &(K, T), b: &(K, T)| if reverse { lt(&b.0, &a.0) } else { lt(&a.0, &b.0) })?;
    Ok(List::new(sorted.into_iter().map(|(_, x)| x).collect()))
}

pub fn ord(c: &Str) -> Res<i64> {
    let mut chars = c.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c as i64),
        _ => {
            let text = format!("ord() expected a character, but string of length {} found", c.length());
            Err(Exc::new("TypeError", &text))
        }
    }
}
pub fn chr(code: i64) -> Res<Str> {
    let c = u32::try_from(code).ok().and_then(char::from_u32);
    c.map(char_str).ok_or_else(|| Exc::new("ValueError", "chr() arg not in range(0x110000)"))
}

/// Split a sequence over several names
pub fn unpack<T: Py>(items: impl Iterator<Item = T>, count: usize) -> Res<std::vec::IntoIter<T>> {
    // one more tells that there are too many; an iterator keeps the others
    let items: Vec<T> = items.take(count + 1).collect();
    pending()?;
    if items.len() < count {
        let text = format!("not enough values to unpack (expected {count}, got {})", items.len());
        return Err(Exc::new("ValueError", &text));
    }
    if items.len() > count {
        return Err(Exc::new("ValueError", &format!("too many values to unpack (expected {count})")));
    }
    Ok(items.into_iter())
}

/// A row of a database as the dictionary it is for `**` and `update`, though
/// a loop over it gives its values. Anything else stays as it is
pub fn by_names(value: &Value) -> Value {
    match value {
        Value::Obj(row) if matches!(row.classes().first(), Some(&("sqlite3.Row" | "HTTPMessage"))) => row.call("as a dict", Vec::new()).unwrap_or(Value::None),
        _ => value.clone(),
    }
}

/// `dict(value)` for a value of unknown type: a dictionary, or things holding two each
pub fn dict_from(value: &Value) -> Res<Dict<Value, Value>> {
    if let Value::Dict(dict) = value {
        return Ok(Dict::collect(dict.items()));
    }
    if let Value::Dict(row) = by_names(value) {
        return Ok(row);
    }
    let mut entries = Vec::new();
    for (at, item) in value.iter()?.enumerate() {
        entries.push(pair(item.iter()?, at)?);
    }
    Ok(Dict::new(entries))
}

/// Item `at` of what `dict()` is built from, when it is a list
pub fn pair<T: Py>(items: impl Iterator<Item = T>, at: usize) -> Res<(T, T)> {
    let mut items: Vec<T> = items.collect();
    match (items.pop(), items.pop(), items.len()) {
        (Some(second), Some(first), 0) => Ok((first, second)),
        (second, first, rest) => {
            let length = rest + usize::from(first.is_some()) + usize::from(second.is_some());
            let text = format!("dictionary update sequence element #{at} has length {length}; 2 is required");
            Err(Exc::new("ValueError", &text))
        }
    }
}

pub fn print(text: &str) {
    use std::io::Write;
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}
pub fn print_err(text: &str) {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().lock().write_all(text.as_bytes());
}
pub fn flush() {
    use std::io::Write;
    let _ = std::io::stdout().flush();
}
pub fn input(prompt: &str) -> Res<Str> {
    print(prompt);
    flush();
    let mut line = String::new();
    // other threads run while this one waits for the line
    match thread::blocking(|| std::io::stdin().read_line(&mut line)) {
        Ok(n) if n > 0 => Ok(Str::from(line.trim_end_matches(['\n', '\r']))),
        _ => Err(Exc::new("EOFError", "EOF when reading a line")),
    }
}
pub fn argv() -> List<Str> {
    List::collect(std::env::args().map(Str::from))
}
