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
    // no more than the one value is read, so that the next can be loaded too
    pickle_read(|n| Ok(file.read_data(Some(n as i64))?.to_vec()))
}

/// `pickle.loads` for plain data
pub fn pickle_loads(data: &[u8]) -> Res<Value> {
    let mut rest = data;
    pickle_read(|n| {
        let (part, after) = rest.split_at(n.min(rest.len()));
        rest = after;
        Ok(part.to_vec())
    })
}

/// `read` gives that many bytes, or as many as there are left
fn pickle_read(mut read: impl FnMut(usize) -> Res<Vec<u8>>) -> Res<Value> {
    let bad = || Exc::new("UnpicklingError", "the saved data is damaged or of a kind the converted program cannot read");
    let mut stack: Vec<Value> = Vec::new();
    let mut marks: Vec<usize> = Vec::new();
    let mut memo: Vec<Value> = Vec::new();
    let mut take = |n: usize| -> Res<Vec<u8>> {
        let part = read(n)?;
        if part.len() == n { Ok(part) } else { Err(Exc::new("UnpicklingError", "pickle data was truncated")) }
    };
    let whole = |bytes: &[u8]| bytes.iter().rev().fold(0usize, |n, b| (n << 8) | *b as usize);
    loop {
        let op = take(1).map_err(|_| Exc::new("EOFError", "Ran out of input"))?[0];
        match op {
            0x80 => match take(1)?[0] {
                0..=5 => {}
                other => return Err(Exc::new("ValueError", &format!("unsupported pickle protocol: {other}"))),
            },
            0x95 => drop(take(8)?),
            b'.' => return stack.pop().ok_or_else(bad),
            b'N' => stack.push(Value::None),
            0x88 | 0x89 => stack.push(Value::Bool(op == 0x88)),
            b'K' => stack.push(Value::Int(take(1)?[0] as i64)),
            b'M' => stack.push(Value::Int(whole(&take(2)?) as i64)),
            b'J' => stack.push(Value::Int(whole(&take(4)?) as u32 as i32 as i64)),
            0x8a => {
                let n = take(1)?[0] as usize;
                let bytes = take(n)?;
                if n > 8 {
                    return Err(bad());
                }
                let fill = if bytes.last().is_some_and(|b| *b >= 128) { 255 } else { 0 };
                let mut full = [fill; 8];
                full[..n].copy_from_slice(&bytes);
                stack.push(Value::Int(i64::from_le_bytes(full)));
            }
            b'G' => stack.push(Value::Float(f64::from_be_bytes(take(8)?.try_into().map_err(|_| bad())?))),
            0x8c | b'X' | 0x8d => {
                let n = whole(&take(match op { 0x8c => 1, b'X' => 4, _ => 8 })?);
                let text = String::from_utf8(take(n)?).map_err(|_| bad())?;
                stack.push(Value::Str(Str::from(text)));
            }
            b'C' | b'B' | 0x8e => {
                let n = whole(&take(match op { b'C' => 1, b'B' => 4, _ => 8 })?);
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
            0x80..=0x98 => return Err(bad()),
            _ if b"(.012FIJKLMNPQRSTUVXabcdeghijlopqrstu]})G".contains(&op) => return Err(bad()),
            _ => {
                let key = if (b' '..=b'~').contains(&op) { (op as char).to_string() } else { format!("\\x{op:02x}") };
                return Err(Exc::new("UnpicklingError", &format!("invalid load key, '{key}'.")));
            }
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

// ------------------------------------------------------------ deep copies ----

type Copied = HashMap<usize, Value>;

/// `copy.deepcopy`; what is in there twice is in the copy twice too
pub fn deepcopy(value: &Value) -> Value {
    deeper(value, &mut HashMap::new())
}
pub fn deepcopy_list(list: &List<Value>) -> List<Value> {
    copied_list(list, &mut HashMap::new())
}
/// Only the values need a copy: what can be a key does not change
pub fn deepcopy_dict<K: Py>(dict: &Dict<K, Value>) -> Dict<K, Value> {
    copied_dict(dict, &mut HashMap::new())
}

fn copied_list(list: &List<Value>, done: &mut Copied) -> List<Value> {
    let made = list.copy();
    done.insert(Rc::as_ptr(&list.0) as usize, Value::List(made.clone()));
    let items: Vec<Value> = list.iter().collect();
    for (i, item) in items.iter().enumerate() {
        let item = deeper(item, done);
        made.0.borrow_mut()[i] = item;
    }
    made
}
fn copied_dict<K: Py>(dict: &Dict<K, Value>, done: &mut Copied) -> Dict<K, Value> {
    let made = dict.copy();
    for (key, item) in dict.items() {
        made.put(key, deeper(&item, done));
    }
    made
}
fn deeper(value: &Value, done: &mut Copied) -> Value {
    let known = |done: &Copied, at: usize| done.get(&at).cloned();
    match value {
        Value::List(list) => known(done, Rc::as_ptr(&list.0) as usize).unwrap_or_else(|| Value::List(copied_list(list, done))),
        Value::Dict(dict) => {
            let at = Rc::as_ptr(&dict.0) as usize;
            if let Some(made) = known(done, at) {
                return made;
            }
            let made = dict.copy();
            done.insert(at, Value::Dict(made.clone()));
            for (key, item) in dict.items() {
                made.put(key, deeper(&item, done));
            }
            Value::Dict(made)
        }
        Value::Tuple(all) => {
            let items: Vec<Value> = all.iter().collect();
            let made: Vec<Value> = items.iter().map(|item| deeper(item, done)).collect();
            if made.iter().zip(&items).all(|(new, old)| new.same(old)) { value.clone() } else { Value::Tuple(Tup::new(made)) }
        }
        Value::Set(set) if set.iter().all(|item| !matches!(item, Value::Obj(_) | Value::Tuple(_))) => {
            let at = Rc::as_ptr(&set.0) as usize;
            known(done, at).unwrap_or_else(|| {
                let made = Value::Set(set.copy());
                done.insert(at, made.clone());
                made
            })
        }
        Value::Set(_) | Value::Deque(_) | Value::Iter(_) => cannot(&format!("copy.deepcopy of a {}", value.type_name())),
        Value::Obj(_) if value.plain().is_none() => cannot(&format!("copy.deepcopy of a {}", value.type_name())),
        _ => value.clone(),
    }
}
