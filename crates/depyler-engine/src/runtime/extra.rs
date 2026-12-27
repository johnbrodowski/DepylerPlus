// Smaller standard-library pieces: csv, shlex, datetime, random, pickle, time
use super::files::File;
use super::*;

/// `csv.writer(file)`
#[derive(Clone)]
pub struct CsvWriter(pub File, pub Str);

impl CsvWriter {
    pub fn row(&self, cells: impl Iterator<Item = Value>) -> Res<()> {
        let cells: Vec<Value> = cells.collect();
        let quoted: Vec<String> = cells
            .iter()
            .map(|cell| {
                let text = if cell.is_none() { String::new() } else { cell.py_str() };
                let plain = !text.contains(['"', '\n', '\r']) && !text.contains(&*self.1);
                if plain && !(text.is_empty() && cells.len() == 1) { text } else { format!("\"{}\"", text.replace('"', "\"\"")) }
            })
            .collect();
        self.0.write(&(quoted.join(&self.1) + "\r\n")).map(|_| ())
    }
}

impl Object for CsvWriter {
    fn class_name(&self) -> &'static str {
        "writer"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["writer"]
    }
    fn address(&self) -> usize {
        self.0.address()
    }
}

/// Every row `csv.reader(file)` would give
pub fn csv_rows(file: &File, delimiter: &Str) -> Res<List<List<Str>>> {
    let text = file.read(None)?;
    let mark = delimiter.chars().next().unwrap_or(',');
    let (mut rows, mut row, mut cell, mut quoted, mut any) = (Vec::new(), Vec::new(), String::new(), false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            _ if quoted => cell.push(c),
            '"' if cell.is_empty() => (quoted, any) = (true, true),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                if any || !cell.is_empty() || !row.is_empty() {
                    row.push(Str::from(std::mem::take(&mut cell)));
                }
                rows.push(List::new(std::mem::take(&mut row)));
                any = false;
            }
            c if c == mark => {
                row.push(Str::from(std::mem::take(&mut cell)));
                any = true;
            }
            c => cell.push(c),
        }
    }
    if any || !cell.is_empty() || !row.is_empty() {
        row.push(Str::from(cell));
        rows.push(List::new(row));
    }
    Ok(List::new(rows))
}

/// `shlex.split`
pub fn shlex_split(text: &Str) -> Res<List<Str>> {
    let (mut out, mut word, mut started) = (Vec::new(), String::new(), false);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                if std::mem::take(&mut started) {
                    out.push(Str::from(std::mem::take(&mut word)));
                }
            }
            '\\' => {
                started = true;
                word.push(chars.next().ok_or_else(|| Exc::new("ValueError", "No escaped character"))?);
            }
            '\'' | '"' => {
                started = true;
                loop {
                    let missing = || Exc::new("ValueError", "No closing quotation");
                    match chars.next().ok_or_else(missing)? {
                        q if q == c => break,
                        '\\' if c == '"' => {
                            let next = chars.next().ok_or_else(missing)?;
                            if !matches!(next, '"' | '\\') {
                                word.push('\\');
                            }
                            word.push(next);
                        }
                        other => word.push(other),
                    }
                }
            }
            _ => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        out.push(Str::from(word));
    }
    Ok(List::new(out))
}

/// `datetime.datetime`, and `datetime.date` when `date_only`
#[derive(Clone, PartialEq, PartialOrd)]
pub struct DateTime {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    date_only: bool,
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl DateTime {
    pub fn new(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> Res<DateTime> {
        let bad = |text: &str| Err(Exc::new("ValueError", text));
        if !(1..=9999).contains(&year) {
            return bad(&format!("year {year} is out of range"));
        }
        if !(1..=12).contains(&month) {
            return bad("month must be in 1..12");
        }
        if !(1..=month_days(year, month)).contains(&day) {
            return bad("day is out of range for month");
        }
        if !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) {
            return bad("time is out of range");
        }
        Ok(DateTime { year, month, day, hour, minute, second, date_only: false })
    }
    pub fn new_date(year: i64, month: i64, day: i64) -> Res<DateTime> {
        Ok(DateTime::new(year, month, day, 0, 0, 0)?.date())
    }
    pub fn date(&self) -> DateTime {
        DateTime { hour: 0, minute: 0, second: 0, date_only: true, ..self.clone() }
    }
    pub fn toordinal(&self) -> i64 {
        let y = self.year - 1;
        let earlier: i64 = (1..self.month).map(|m| month_days(self.year, m)).sum();
        y * 365 + y / 4 - y / 100 + y / 400 + earlier + self.day
    }
    pub fn weekday(&self) -> i64 {
        (self.toordinal() + 6) % 7
    }
    pub fn isoformat(&self) -> Str {
        let date = format!("{:04}-{:02}-{:02}", self.year, self.month, self.day);
        Str::from(if self.date_only { date } else { format!("{date}T{:02}:{:02}:{:02}", self.hour, self.minute, self.second) })
    }
    pub fn strftime(&self, format: &str) -> Str {
        let mut out = String::new();
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            let month = MONTHS[self.month as usize - 1];
            let day = DAYS[self.weekday() as usize];
            let hour12 = (self.hour + 11) % 12 + 1;
            match chars.next() {
                Some('Y') => out.push_str(&format!("{:04}", self.year)),
                Some('y') => out.push_str(&format!("{:02}", self.year % 100)),
                Some('m') => out.push_str(&format!("{:02}", self.month)),
                Some('d') => out.push_str(&format!("{:02}", self.day)),
                Some('H') => out.push_str(&format!("{:02}", self.hour)),
                Some('I') => out.push_str(&format!("{hour12:02}")),
                Some('M') => out.push_str(&format!("{:02}", self.minute)),
                Some('S') => out.push_str(&format!("{:02}", self.second)),
                Some('p') => out.push_str(if self.hour < 12 { "AM" } else { "PM" }),
                Some('B') => out.push_str(month),
                Some('b') => out.push_str(&month[..3]),
                Some('A') => out.push_str(day),
                Some('a') => out.push_str(&day[..3]),
                Some('%') => out.push('%'),
                Some(other) => out.extend(['%', other]),
                None => out.push('%'),
            }
        }
        Str::from(out)
    }
    pub fn strptime(text: &str, format: &str) -> Res<DateTime> {
        let mismatch =
            || Exc::new("ValueError", &format!("time data {} does not match format {}", str_repr(text), str_repr(format)));
        let mut out = DateTime { year: 1900, month: 1, day: 1, hour: 0, minute: 0, second: 0, date_only: false };
        let mut rest = text;
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            if c.is_whitespace() {
                rest = rest.trim_start();
                continue;
            }
            if c != '%' {
                rest = rest.strip_prefix(c).ok_or_else(mismatch)?;
                continue;
            }
            let code = chars.next().unwrap_or('%');
            if matches!(code, 'b' | 'B') {
                let size = |m: &str| if code == 'B' { m.len() } else { 3 };
                let hit = MONTHS.iter().position(|m| rest.get(..size(m)).is_some_and(|r| r.eq_ignore_ascii_case(&m[..size(m)])));
                let hit = hit.ok_or_else(mismatch)?;
                out.month = hit as i64 + 1;
                rest = &rest[size(MONTHS[hit])..];
                continue;
            }
            // Take as many digits as are allowed and still in range, as Python's pattern does
            let (least, most, low, high) = match code {
                'Y' => (4, 4, 0, 9999),
                'y' => (2, 2, 0, 99),
                'm' => (1, 2, 1, 12),
                'd' => (1, 2, 1, 31),
                'H' => (1, 2, 0, 23),
                'M' | 'S' => (1, 2, 0, 59),
                _ => return Err(Exc::new("ValueError", &format!("'%{code}' is not supported by the converted program"))),
            };
            let digits = rest.bytes().take(most).take_while(u8::is_ascii_digit).count();
            let fits = (least..=digits).rev().find_map(|n| {
                let value: i64 = rest[..n].parse().ok()?;
                (low..=high).contains(&value).then_some((n, value))
            });
            let (used, value) = fits.ok_or_else(mismatch)?;
            rest = &rest[used..];
            match code {
                'Y' => out.year = value,
                'y' => out.year = value + if value < 69 { 2000 } else { 1900 },
                'm' => out.month = value,
                'd' => out.day = value,
                'H' => out.hour = value,
                'M' => out.minute = value,
                _ => out.second = value,
            }
        }
        if !rest.is_empty() {
            return Err(Exc::new("ValueError", &format!("unconverted data remains: {rest}")));
        }
        DateTime::new(out.year, out.month, out.day, out.hour, out.minute, out.second)
    }
}

impl Object for DateTime {
    fn class_name(&self) -> &'static str {
        if self.date_only { "date" } else { "datetime" }
    }
    fn classes(&self) -> &'static [&'static str] {
        &["datetime", "date"]
    }
    fn address(&self) -> usize {
        self as *const DateTime as usize
    }
    fn obj_repr(&self) -> String {
        if self.date_only {
            return format!("datetime.date({}, {}, {})", self.year, self.month, self.day);
        }
        format!("datetime.datetime({}, {}, {}, {}, {})", self.year, self.month, self.day, self.hour, self.minute)
    }
    fn obj_str(&self) -> String {
        self.isoformat().replace('T', " ")
    }
    fn obj_eq(&self, other: &DateTime) -> bool {
        self == other
    }
    fn obj_hash(&self) -> u64 {
        self.isoformat().py_hash()
    }
    fn obj_cmp(&self, other: &DateTime) -> Res<std::cmp::Ordering> {
        Ok(self.partial_cmp(other).unwrap_or(std::cmp::Ordering::Equal))
    }
}

static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn next_random() -> u64 {
    // one sequence for all threads; only the thread with the turn is here
    use std::sync::atomic::Ordering::Relaxed;
    let mut seed = SEED.load(Relaxed);
    if seed == 0 {
        use std::hash::{BuildHasher, Hasher};
        seed = std::collections::hash_map::RandomState::new().build_hasher().finish() | 1;
    }
    seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    SEED.store(seed, Relaxed);
    let z = (seed ^ (seed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
pub fn random() -> f64 {
    (next_random() >> 11) as f64 / (1u64 << 53) as f64
}
pub fn randrange(low: i64, high: i64) -> Res<i64> {
    if low >= high {
        return Err(Exc::new("ValueError", &format!("empty range in randrange({low}, {high})")));
    }
    Ok(low + (next_random() % (high - low) as u64) as i64)
}
pub fn choice<T: Py>(items: impl Iterator<Item = T>) -> Res<T> {
    let items: Vec<T> = items.collect();
    if items.is_empty() {
        return Err(Exc::new("IndexError", "Cannot choose from an empty sequence"));
    }
    Ok(items[next_random() as usize % items.len()].clone())
}
pub fn shuffle<T: Py>(list: &List<T>) {
    let mut items = list.0.borrow_mut();
    for i in (1..items.len()).rev() {
        items.swap(i, next_random() as usize % (i + 1));
    }
}
pub fn sample<T: Py>(items: impl Iterator<Item = T>, count: i64) -> Res<List<T>> {
    let list = List::collect(items);
    if count < 0 || count > list.length() {
        return Err(Exc::new("ValueError", "Sample larger than population or is negative"));
    }
    shuffle(&list);
    list.slice(None, Some(count), None)
}

pub fn time() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}
pub fn perf_counter() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}
pub fn sleep(seconds: f64) {
    flush();
    let length = std::time::Duration::from_secs_f64(seconds.max(0.0));
    super::thread::blocking(|| std::thread::sleep(length));
}

/// `pickle.dumps` for plain data
pub fn pickle_dumps(value: &Value) -> Res<Vec<u8>> {
    fn put(value: &Value, out: &mut Vec<u8>) -> Res<()> {
        match value {
            Value::None => out.push(b'N'),
            Value::Bool(b) => out.push(if *b { 0x88 } else { 0x89 }),
            Value::Int(i) => match i32::try_from(*i) {
                Ok(i) => {
                    out.push(b'J');
                    out.extend(i.to_le_bytes());
                }
                Err(_) => {
                    out.extend([0x8a, 8]);
                    out.extend(i.to_le_bytes());
                }
            },
            Value::Float(f) => {
                out.push(b'G');
                out.extend(f.to_be_bytes());
            }
            Value::Str(text) => {
                out.push(b'X');
                out.extend((text.len() as u32).to_le_bytes());
                out.extend(text.as_bytes());
            }
            Value::Bytes(data) => {
                out.push(b'B');
                out.extend((data.len() as u32).to_le_bytes());
                out.extend_from_slice(data);
            }
            Value::List(list) => {
                out.extend(*b"](");
                list.iter().try_for_each(|item| put(&item, out))?;
                out.push(b'e');
            }
            Value::Tuple(items) => {
                out.push(b'(');
                items.iter().try_for_each(|item| put(&item, out))?;
                out.push(b't');
            }
            Value::Dict(dict) => {
                out.extend(*b"}(");
                dict.items().try_for_each(|(k, v)| put(&k, out).and_then(|_| put(&v, out)))?;
                out.push(b'u');
            }
            other => {
                let text = format!("the converted program cannot pickle '{}' objects", other.type_name());
                return Err(Exc::new("TypeError", &text));
            }
        }
        Ok(())
    }
    let mut out = vec![0x80, 3];
    put(value, &mut out)?;
    out.push(b'.');
    Ok(out)
}

pub fn pickle_dump(value: &Value, file: &File) -> Res<()> {
    file.write_bytes(&pickle_dumps(value)?)
}
pub fn pickle_load(file: &File) -> Res<Value> {
    pickle_loads(&file.read_bytes(<[u8]>::len)?)
}

/// `pickle.loads` for plain data
pub fn pickle_loads(data: &[u8]) -> Res<Value> {
    if data.is_empty() {
        return Err(Exc::new("EOFError", "Ran out of input"));
    }
    let bad = || Exc::new("UnpicklingError", "the saved data is damaged or of a kind the converted program cannot read");
    let mut at = 0;
    let mut stack: Vec<Value> = Vec::new();
    let mut marks: Vec<usize> = Vec::new();
    let mut memo: Vec<Value> = Vec::new();
    let mut take = |n: usize| -> Res<&[u8]> {
        let part = data.get(at..at + n).ok_or_else(bad)?;
        at += n;
        Ok(part)
    };
    let whole = |bytes: &[u8]| bytes.iter().rev().fold(0usize, |n, b| (n << 8) | *b as usize);
    loop {
        let op = take(1)?[0];
        match op {
            0x80 => drop(take(1)?),
            0x95 => drop(take(8)?),
            b'.' => return stack.pop().ok_or_else(bad),
            b'N' => stack.push(Value::None),
            0x88 | 0x89 => stack.push(Value::Bool(op == 0x88)),
            b'K' => stack.push(Value::Int(take(1)?[0] as i64)),
            b'M' => stack.push(Value::Int(whole(take(2)?) as i64)),
            b'J' => stack.push(Value::Int(whole(take(4)?) as u32 as i32 as i64)),
            0x8a => {
                let n = take(1)?[0] as usize;
                let bytes = take(n)?;
                if n > 8 {
                    return Err(bad());
                }
                let fill = if bytes.last().is_some_and(|b| *b >= 128) { 255 } else { 0 };
                let mut full = [fill; 8];
                full[..n].copy_from_slice(bytes);
                stack.push(Value::Int(i64::from_le_bytes(full)));
            }
            b'G' => stack.push(Value::Float(f64::from_be_bytes(take(8)?.try_into().map_err(|_| bad())?))),
            0x8c | b'X' | 0x8d => {
                let n = whole(take(match op { 0x8c => 1, b'X' => 4, _ => 8 })?);
                let text = std::str::from_utf8(take(n)?).map_err(|_| bad())?;
                stack.push(Value::Str(Str::from(text)));
            }
            b'C' | b'B' | 0x8e => {
                let n = whole(take(match op { b'C' => 1, b'B' => 4, _ => 8 })?);
                stack.push(Value::Bytes(Bytes::from(take(n)?)));
            }
            b']' => stack.push(Value::List(List::new(Vec::new()))),
            b'}' => stack.push(Value::Dict(Dict::new(Vec::new()))),
            b')' => stack.push(Value::Tuple(Tup::new(Vec::new()))),
            b'(' => marks.push(stack.len()),
            0x85..=0x87 | b't' | b'e' | b'u' | b'a' | b's' => {
                let from = match op {
                    0x85..=0x87 => stack.len().checked_sub(op as usize - 0x84),
                    b'a' => stack.len().checked_sub(1),
                    b's' => stack.len().checked_sub(2),
                    _ => marks.pop(),
                };
                let items = stack.split_off(from.filter(|n| *n <= stack.len()).ok_or_else(bad)?);
                match (op, stack.last()) {
                    (0x85..=0x87 | b't', _) => stack.push(Value::Tuple(Tup::new(items))),
                    (b'e' | b'a', Some(Value::List(list))) => list.extend(items.into_iter()),
                    (b'u' | b's', Some(Value::Dict(dict))) => items.chunks(2).for_each(|kv| dict.put(kv[0].clone(), kv[1].clone())),
                    _ => return Err(bad()),
                }
            }
            0x94 => memo.push(stack.last().cloned().ok_or_else(bad)?),
            b'q' => {
                let i = take(1)?[0] as usize;
                memo.resize(memo.len().max(i + 1), Value::None);
                memo[i] = stack.last().cloned().ok_or_else(bad)?;
            }
            b'h' => {
                let i = take(1)?[0] as usize;
                stack.push(memo.get(i).cloned().ok_or_else(bad)?);
            }
            _ => return Err(bad()),
        }
    }
}

// `math`
fn domain<T>() -> Res<T> {
    Err(Exc::new("ValueError", "math domain error"))
}
pub fn sqrt(x: f64) -> Res<f64> {
    if x < 0.0 { domain() } else { Ok(x.sqrt()) }
}
pub fn log(x: f64) -> Res<f64> {
    if x <= 0.0 { domain() } else { Ok(x.ln()) }
}
pub fn log_base(x: f64, base: f64) -> Res<f64> {
    divide(log(x)?, log(base)?)
}
pub fn log2(x: f64) -> Res<f64> {
    if x <= 0.0 { domain() } else { Ok(x.log2()) }
}
pub fn log10(x: f64) -> Res<f64> {
    if x <= 0.0 { domain() } else { Ok(x.log10()) }
}
pub fn isqrt(n: i64) -> Res<i64> {
    if n < 0 {
        return Err(Exc::new("ValueError", "isqrt() argument must be nonnegative"));
    }
    let mut root = (n as f64).sqrt() as i64;
    while root.checked_mul(root).is_none_or(|sq| sq > n) {
        root -= 1;
    }
    while (root + 1).checked_mul(root + 1).is_some_and(|sq| sq <= n) {
        root += 1;
    }
    Ok(root)
}
pub fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}
pub fn factorial(n: i64) -> Res<i64> {
    if n < 0 {
        return Err(Exc::new("ValueError", "factorial() not defined for negative values"));
    }
    let product = (1..=n).try_fold(1i64, i64::checked_mul);
    product.ok_or_else(|| Exc::new("OverflowError", "whole number too large for the converted program"))
}
pub fn isclose(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    a == b || (a - b).abs() <= (rel * a.abs().max(b.abs())).max(abs)
}

// `argparse`
#[derive(Clone)]
struct ArgSpec {
    flags: Vec<String>,
    dest: String,
    default: Value,
    action: String,
    kind: String,
}

#[derive(Clone)]
pub struct ArgParser(std::rc::Rc<std::cell::RefCell<Vec<ArgSpec>>>);

#[derive(Clone)]
pub struct Namespace(Dict<Str, Value>);

impl ArgParser {
    pub fn new() -> Self {
        ArgParser(std::rc::Rc::new(std::cell::RefCell::new(Vec::new())))
    }
    pub fn add_argument(&self, names: Vec<Str>, dest: Option<Str>, default: Value, action: Str, kind: Str) {
        let flags: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let computed_dest = dest.map(|d| d.to_string()).unwrap_or_else(|| {
            let pick = flags
                .iter()
                .find(|f| f.starts_with("--"))
                .or_else(|| flags.first())
                .map(|s| s.as_str())
                .unwrap_or("arg");
            pick.trim_start_matches('-').replace('-', "_")
        });
        let act = action.to_string();
        let def = if matches!(default, Value::None) && act == "store_true" {
            Value::Bool(false)
        } else if matches!(default, Value::None) && act == "store_false" {
            Value::Bool(true)
        } else {
            default
        };
        self.0.borrow_mut().push(ArgSpec {
            flags,
            dest: computed_dest,
            default: def,
            action: act,
            kind: kind.to_string(),
        });
    }
    pub fn parse_args(&self, argv: Option<List<Str>>) -> Res<Namespace> {
        let raw: Vec<String> = match argv {
            Some(list) => list.iter().map(|s| s.to_string()).collect(),
            None => std::env::args().skip(1).collect(),
        };
        let specs = self.0.borrow().clone();
        let out = Dict::<Str, Value>::new(vec![]);
        for sp in &specs {
            out.put(Str::from(sp.dest.as_str()), sp.default.clone());
        }
        let mut pos_idx = 0usize;
        let pos_specs: Vec<&ArgSpec> = specs.iter().filter(|s| s.flags.iter().all(|f| !f.starts_with('-'))).collect();
        let convert = |s: &str, kind: &str| -> Res<Value> {
            match kind {
                "int" => s.parse::<i64>().map(Value::Int).map_err(|_| Exc::new("ValueError", &format!("invalid int value: '{s}'"))),
                "float" => s.parse::<f64>().map(Value::Float).map_err(|_| Exc::new("ValueError", &format!("invalid float value: '{s}'"))),
                _ => Ok(Value::Str(Str::from(s))),
            }
        };
        let mut i = 0usize;
        while i < raw.len() {
            let tok = &raw[i];
            if tok.starts_with('-') {
                let (flag, inline_val) = match tok.split_once('=') {
                    Some((f, v)) => (f, Some(v)),
                    None => (tok.as_str(), None),
                };
                if let Some(sp) = specs.iter().find(|s| s.flags.iter().any(|f| f == flag)) {
                    match sp.action.as_str() {
                        "store_true" => out.put(Str::from(sp.dest.as_str()), Value::Bool(true)),
                        "store_false" => out.put(Str::from(sp.dest.as_str()), Value::Bool(false)),
                        _ => {
                            let val_str = if let Some(v) = inline_val {
                                v.to_string()
                            } else {
                                i += 1;
                                raw.get(i).cloned().unwrap_or_default()
                            };
                            out.put(Str::from(sp.dest.as_str()), convert(&val_str, &sp.kind)?);
                        }
                    }
                }
            } else if let Some(sp) = pos_specs.get(pos_idx) {
                out.put(Str::from(sp.dest.as_str()), convert(tok, &sp.kind)?);
                pos_idx += 1;
            }
            i += 1;
        }
        Ok(Namespace(out))
    }
}

impl Namespace {
    pub fn get(&self, name: &str) -> Res<Value> {
        self.0
            .get(&Str::from(name))
            .ok_or_else(|| Exc::new("AttributeError", &format!("'Namespace' object has no attribute '{name}'")))
    }
}

impl Py for ArgParser {
    fn repr(&self) -> String { "ArgumentParser()".to_string() }
    fn truthy(&self) -> bool { true }
    fn py_eq(&self, other: &Self) -> bool { std::rc::Rc::ptr_eq(&self.0, &other.0) }
    fn type_name(&self) -> String { "ArgumentParser".to_string() }
    fn to_value(&self) -> Value { Value::None }
    fn from_value(v: &Value) -> Res<Self> { Err(Exc::new("TypeError", &format!("expected ArgumentParser, got {}", v.type_name()))) }
}

impl Py for Namespace {
    fn repr(&self) -> String { format!("Namespace({})", self.0.repr()) }
    fn truthy(&self) -> bool { true }
    fn py_eq(&self, other: &Self) -> bool { self.0.py_eq(&other.0) }
    fn type_name(&self) -> String { "Namespace".to_string() }
    fn to_value(&self) -> Value { Value::Dict(Dict::collect(self.0.items().map(|(k, v)| (Value::Str(k), v)))) }
    fn from_value(v: &Value) -> Res<Self> { Err(Exc::new("TypeError", &format!("expected Namespace, got {}", v.type_name()))) }
}
