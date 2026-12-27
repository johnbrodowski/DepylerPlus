// `logging`, `warnings` and `%` formatting
use super::files::File;
use super::thread::{at_end, Program, ProgramCell};
use super::*;
use std::collections::HashSet;

// ------------------------------------------------------ `format % args` ----

struct Conversion {
    left: bool,
    plus: bool,
    space: bool,
    alternate: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
    kind: char,
}

fn type_error(text: &str) -> Exc {
    Exc::new("TypeError", text)
}

fn incomplete() -> Exc {
    Exc::new("ValueError", "incomplete format")
}

fn ascii_repr(value: &Value) -> String {
    let mut out = String::new();
    for c in value.repr().chars() {
        match u32::from(c) {
            n if n < 0x80 => out.push(c),
            n if n < 0x100 => out.push_str(&format!("\\x{n:02x}")),
            n if n < 0x10000 => out.push_str(&format!("\\u{n:04x}")),
            n => out.push_str(&format!("\\U{n:08x}")),
        }
    }
    out
}

/// The sign, the prefix and the digits of a number
fn number(spec: &Conversion, value: &Value) -> Res<(bool, &'static str, String)> {
    let kind = spec.kind;
    if "diu".contains(kind) {
        let n = match value {
            Value::Float(f) => int_from_float(f.trunc())?,
            _ => value.whole().ok_or_else(|| type_error(&format!("%{kind} format: a real number is required, not {}", value.type_name())))?,
        };
        let digits = format!("{:0>width$}", n.unsigned_abs(), width = spec.precision.unwrap_or(0));
        return Ok((n < 0, "", digits));
    }
    if "xXo".contains(kind) {
        let n = value.whole().ok_or_else(|| type_error(&format!("%{kind} format: an integer is required, not {}", value.type_name())))?;
        let size = n.unsigned_abs();
        let (prefix, digits) = match kind {
            'x' => ("0x", format!("{size:x}")),
            'X' => ("0X", format!("{size:X}")),
            _ => ("0o", format!("{size:o}")),
        };
        let digits = format!("{digits:0>width$}", width = spec.precision.unwrap_or(0));
        return Ok((n < 0, if spec.alternate { prefix } else { "" }, digits));
    }
    let x = value.number().ok_or_else(|| type_error(&format!("must be real number, not {}", value.type_name())))?;
    let places = spec.precision.unwrap_or(6);
    if spec.alternate && "gG".contains(kind) {
        cannot("the # flag with %g");
    }
    let mut digits = format_float(x.abs(), &format!(".{places}{kind}"))?;
    if kind.is_ascii_uppercase() {
        digits = digits.to_uppercase();
    }
    if spec.alternate && places == 0 && x.is_finite() {
        let end = digits.find(['e', 'E']).unwrap_or(digits.len());
        digits.insert(end, '.');
    }
    Ok((x.is_sign_negative() && !x.is_nan(), "", digits))
}

/// Each byte as the character of the same number, and back
fn latin1(data: &[u8]) -> String {
    data.iter().map(|b| char::from(*b)).collect()
}

/// `%s`, `%b` and `%c` in a bytes template take bytes, not text
fn convert_bytes(spec: &Conversion, value: &Value) -> Res<Option<String>> {
    Ok(match spec.kind {
        's' | 'b' => Some(match value {
            Value::Bytes(data) => latin1(data),
            Value::Obj(_) => cannot("bytes % an object"),
            _ => return Err(type_error(&format!("%b requires a bytes-like object, or an object that implements __bytes__, not '{}'", value.type_name()))),
        }),
        'r' | 'a' => Some(ascii_repr(value)),
        'c' => {
            let range = "%c requires an integer in range(256) or a single byte";
            Some(match value {
                Value::Bytes(data) if data.len() == 1 => latin1(data),
                _ => {
                    let n = value.whole().ok_or_else(|| type_error(range))?;
                    let byte = u8::try_from(n).map_err(|_| Exc::new("OverflowError", "%c arg not in range(256)"))?;
                    latin1(&[byte])
                }
            })
        }
        _ => None,
    })
}

fn convert(spec: &Conversion, value: &Value, bytes: bool) -> Res<String> {
    let text = match spec.kind {
        _ if bytes => convert_bytes(spec, value)?,
        's' => Some(value.py_str()),
        'r' => Some(value.repr()),
        'a' => Some(ascii_repr(value)),
        'c' => Some(match value {
            Value::Str(s) if s.length() == 1 => s.to_string(),
            _ => chr(value.whole().ok_or_else(|| type_error("%c requires int or char"))?)?.to_string(),
        }),
        _ => None,
    };
    let pad = |text: &str, gap: usize| if spec.left { format!("{text}{}", " ".repeat(gap)) } else { format!("{}{text}", " ".repeat(gap)) };
    if let Some(text) = text {
        let limit = spec.precision.filter(|_| spec.kind != 'c').unwrap_or(usize::MAX);
        let cut: String = text.chars().take(limit).collect();
        return Ok(pad(&cut, spec.width.saturating_sub(cut.chars().count())));
    }
    let (negative, prefix, digits) = number(spec, value)?;
    let sign = match (negative, spec.plus, spec.space) {
        (true, _, _) => "-",
        (false, true, _) => "+",
        (false, false, true) => " ",
        _ => "",
    };
    let gap = spec.width.saturating_sub(sign.len() + prefix.len() + digits.len());
    if spec.zero && !spec.left {
        return Ok(format!("{sign}{prefix}{}{digits}", "0".repeat(gap)));
    }
    Ok(pad(&format!("{sign}{prefix}{digits}"), gap))
}

/// `format % args`, where a lone non-empty dict is read by `%(name)s`
pub fn percent(format: &str, args: &[Value]) -> Res<String> {
    let mapping = match args {
        [Value::Dict(d)] if !d.is_empty() => Some(d),
        _ => None,
    };
    render(format, args, mapping, mapping.is_some(), false)
}

/// `template % value` for a bytes template
pub fn percent_bytes(template: &[u8], args: &[Value], spare: bool) -> Res<Vec<u8>> {
    let made = render(&latin1(template), args, None, spare, true)?;
    Ok(made.chars().map(|c| c as u8).collect())
}

/// Fill the conversions of `format`; `spare` says unused values are allowed
pub fn render(format: &str, args: &[Value], mapping: Option<&Dict<Value, Value>>, spare: bool, bytes: bool) -> Res<String> {
    let chars: Vec<char> = format.chars().collect();
    let (mut out, mut i, mut next) = (String::new(), 0, 0);
    let take = |next: &mut usize| -> Res<Value> {
        let value = args.get(*next).cloned().ok_or_else(|| type_error("not enough arguments for format string"));
        *next += 1;
        value
    };
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut mapped = None;
        if chars.get(i) == Some(&'(') {
            if bytes {
                cannot("bytes % with names");
            }
            let found = mapping.ok_or_else(|| type_error("format requires a mapping"))?;
            let (start, mut depth) = (i + 1, 0);
            loop {
                match chars.get(i) {
                    Some('(') => depth += 1,
                    Some(')') => depth -= 1,
                    Some(_) => {}
                    None => return Err(Exc::new("ValueError", "incomplete format key")),
                }
                i += 1;
                if depth == 0 {
                    break;
                }
            }
            let key: String = chars[start..i - 1].iter().collect();
            mapped = Some(found.at(&Value::Str(Str::from(key)))?);
        }
        let mut spec = Conversion { left: false, plus: false, space: false, alternate: false, zero: false, width: 0, precision: None, kind: ' ' };
        while let Some(flag) = chars.get(i).filter(|f| "-+ #0".contains(**f)) {
            match flag {
                '-' => spec.left = true,
                '+' => spec.plus = true,
                ' ' => spec.space = true,
                '#' => spec.alternate = true,
                _ => spec.zero = true,
            }
            i += 1;
        }
        let size = |i: &mut usize, next: &mut usize| -> Res<i64> {
            if chars.get(*i) == Some(&'*') {
                *i += 1;
                return take(next)?.whole().ok_or_else(|| type_error("* wants int"));
            }
            let mut n = 0i64;
            while let Some(d) = chars.get(*i).and_then(|c| c.to_digit(10)) {
                n = (n * 10 + i64::from(d)).min(1 << 20);
                *i += 1;
            }
            Ok(n)
        };
        let width = size(&mut i, &mut next)?;
        spec.left |= width < 0;
        spec.width = width.unsigned_abs().min(1 << 20) as usize;
        if chars.get(i) == Some(&'.') {
            i += 1;
            spec.precision = Some(size(&mut i, &mut next)?.clamp(0, 1 << 20) as usize);
        }
        if chars.get(i).is_some_and(|c| "hlL".contains(*c)) {
            i += 1;
        }
        spec.kind = *chars.get(i).ok_or_else(incomplete)?;
        i += 1;
        if spec.kind == '%' {
            out.push('%');
            continue;
        }
        if !"sracdiuxXoeEfFgG".contains(spec.kind) && !(bytes && spec.kind == 'b') {
            let text = format!("unsupported format character '{}' (0x{:x}) at index {}", spec.kind, u32::from(spec.kind), i - 1);
            return Err(Exc::new("ValueError", &text));
        }
        let value = match mapped {
            Some(value) => value,
            None => take(&mut next)?,
        };
        out.push_str(&convert(&spec, &value, bytes)?);
    }
    if next < args.len() && !spare {
        return Err(type_error("not all arguments converted during string formatting"));
    }
    Ok(out)
}

// ------------------------------------------------------------- logging ----

const LEVELS: &[(i64, &str)] = &[(0, "NOTSET"), (10, "DEBUG"), (20, "INFO"), (30, "WARNING"), (40, "ERROR"), (50, "CRITICAL")];
const WARNING: i64 = 30;
/// The fields a format given to `basicConfig` may use
const FIELDS: &[&str] = &["levelname", "levelno", "name", "message"];

/// Says what in a `basicConfig` format the support code cannot fill in
pub fn check_format(format: &str) -> Result<(), String> {
    let mut rest = format;
    let mut fields = 0;
    while let Some(at) = rest.find('%') {
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('%') {
            rest = after;
            continue;
        }
        let Some((name, after)) = rest.strip_prefix('(').and_then(|r| r.split_once(')')) else {
            return Err("a % that does not name a field".to_string());
        };
        if !FIELDS.contains(&name) {
            return Err(format!("the field %({name})s"));
        }
        let after = after.trim_start_matches(|c: char| "-+ #0.".contains(c) || c.is_ascii_digit());
        let fits = after.starts_with(['s', 'r']) || name == "levelno" && after.starts_with(['d', 'i']);
        if !fits {
            return Err(format!("this conversion of the field {name}"));
        }
        rest = &after[1..];
        fields += 1;
    }
    if fields == 0 {
        return Err("a format with no field".to_string());
    }
    Ok(())
}

pub fn level_name(level: i64) -> String {
    LEVELS.iter().find(|(n, _)| *n == level).map_or_else(|| format!("Level {level}"), |(_, name)| name.to_string())
}

/// A level given as a number or as its name
fn level_of(value: &Value) -> Res<i64> {
    if let Some(n) = value.whole() {
        return Ok(n);
    }
    let Value::Str(name) = value else {
        return Err(type_error(&format!("Level not an integer or a valid string: {}", value.repr())));
    };
    let wanted = match &**name {
        "WARN" => "WARNING",
        "FATAL" => "CRITICAL",
        other => other,
    };
    let found = LEVELS.iter().find(|(_, n)| *n == wanted).map(|(level, _)| *level);
    found.ok_or_else(|| Exc::new("ValueError", &format!("Unknown level: {}", value.repr())))
}

/// The root logger's handler: its stream and its format
static HANDLER: Program<RefCell<Option<(File, Str)>>> = Program::new(|| ProgramCell::new(RefCell::new(None)));
/// The levels that have been set, by logger name
static SET_LEVELS: Program<RefCell<HashMap<String, i64>>> = Program::new(|| ProgramCell::new(RefCell::new(HashMap::new())));

fn set_level_of(name: &str, level: i64) {
    SET_LEVELS.with(|l| l.borrow_mut().insert(name.to_string(), level));
}

#[derive(Clone)]
pub struct Logger(Str);

pub fn get_logger(name: Option<&Str>) -> Logger {
    Logger(name.filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| Str::from("root")))
}

impl Logger {
    fn root(&self) -> bool {
        &*self.0 == "root"
    }
    pub fn name(&self) -> Str {
        self.0.clone()
    }
    /// The level set on this logger itself
    pub fn level(&self) -> i64 {
        let own = SET_LEVELS.with(|l| l.borrow().get(&*self.0).copied());
        own.unwrap_or(if self.root() { WARNING } else { 0 })
    }
    /// The nearest level set here or on a logger this one is inside
    pub fn effective_level(&self) -> i64 {
        let mut name: &str = &self.0;
        loop {
            let found = SET_LEVELS.with(|l| l.borrow().get(name).copied());
            match (found, name.rsplit_once('.')) {
                (Some(level), _) if level != 0 && name != "root" => return level,
                (_, Some((outer, _))) => name = outer,
                _ => return get_logger(None).level(),
            }
        }
    }
    pub fn set_level(&self, level: &Value) -> Res<()> {
        set_level_of(&self.0, level_of(level)?);
        Ok(())
    }
    pub fn enabled(&self, level: i64) -> bool {
        level >= self.effective_level()
    }
    pub fn log(&self, level: i64, message: Value, args: Vec<Value>) -> Res<()> {
        if !self.enabled(level) {
            return Ok(());
        }
        let handler = HANDLER.with(|h| h.borrow().clone());
        if handler.is_none() && level < WARNING {
            return Ok(());
        }
        let written = self.write(level, &message, &args, handler);
        if let Err(problem) = written {
            // Python reports this and carries on
            print_err(&format!("--- Logging error ---\n{}: {}\n", problem.class(), problem.py_str()));
        }
        Ok(())
    }
    fn write(&self, level: i64, message: &Value, args: &[Value], handler: Option<(File, Str)>) -> Res<()> {
        let mut text = message.py_str();
        if !args.is_empty() {
            text = percent(&text, args)?;
        }
        let Some((stream, format)) = handler else {
            print_err(&format!("{text}\n"));
            return Ok(());
        };
        let field = |name: &str, value: Value| (Value::Str(Str::from(name)), value);
        let record = Dict::new(vec![
            field("levelname", Value::Str(Str::from(level_name(level)))),
            field("levelno", Value::Int(level)),
            field("name", Value::Str(self.name())),
            field("message", Value::Str(Str::from(text))),
        ]);
        let line = percent(&format, &[Value::Dict(record)])?;
        stream.write(&format!("{line}\n"))?;
        Ok(())
    }
}

/// `basicConfig`: does nothing once the root logger has a handler
pub fn basic_config(stream: Option<File>, format: Option<&Str>, level: &Value, force: bool) -> Res<()> {
    if force {
        HANDLER.with(|h| h.borrow_mut().take());
    }
    if HANDLER.with(|h| h.borrow().is_some()) {
        return Ok(());
    }
    let format = format.cloned().unwrap_or_else(|| Str::from("%(levelname)s:%(name)s:%(message)s"));
    let stream = stream.unwrap_or_else(files::stderr);
    HANDLER.with(|h| *h.borrow_mut() = Some((stream, format)));
    // the stream is written out when the program ends
    at_end(|| HANDLER.with(|h| drop(h.borrow_mut().take())));
    if !level.is_none() {
        get_logger(None).set_level(level)?;
    }
    Ok(())
}

/// `logging.info(...)` and the like configure the root logger when nothing has
pub fn root_log(level: i64, message: Value, args: Vec<Value>) -> Res<()> {
    basic_config(None, None, &Value::None, false)?;
    get_logger(None).log(level, message, args)
}

impl Object for Logger {
    fn class_name(&self) -> &'static str {
        if self.root() { "RootLogger" } else { "Logger" }
    }
    fn classes(&self) -> &'static [&'static str] {
        if self.root() { &["RootLogger", "Logger"] } else { &["Logger"] }
    }
    fn address(&self) -> usize {
        self.0.py_hash() as usize
    }
    fn obj_repr(&self) -> String {
        format!("<{} {} ({})>", self.class_name(), self.0, level_name(self.effective_level()))
    }
    fn obj_eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
    fn obj_hash(&self) -> u64 {
        self.0.py_hash()
    }
}

// ------------------------------------------------------------ warnings ----

/// The actions and categories of the filters, first match first
fn default_filters() -> Vec<(String, &'static str)> {
    let ignored = ["PendingDeprecationWarning", "ImportWarning", "ResourceWarning"];
    // Python shows a DeprecationWarning only when the program's own file raises it
    let mut out = vec![("default".to_string(), "DeprecationWarning")];
    out.extend(ignored.iter().map(|c| ("ignore".to_string(), *c)));
    out
}

static FILTERS: Program<RefCell<Vec<(String, &'static str)>>> = Program::new(|| ProgramCell::new(RefCell::new(default_filters())));
static SHOWN: Program<RefCell<HashSet<String>>> = Program::new(|| ProgramCell::new(RefCell::new(HashSet::new())));

pub fn filter_warnings(action: &str, category: &'static str, append: bool) -> Res<()> {
    if !["error", "ignore", "always", "default", "module", "once"].contains(&action) {
        return Err(Exc::new("AssertionError", &format!("invalid action: {}", str_repr(action))));
    }
    let new = (action.to_string(), category);
    FILTERS.with(|f| {
        let mut filters = f.borrow_mut();
        if !append {
            filters.retain(|old| *old != new);
            filters.insert(0, new);
        } else if !filters.contains(&new) {
            filters.push(new);
        }
    });
    SHOWN.with(|s| s.borrow_mut().clear());
    Ok(())
}

pub fn reset_warnings() {
    FILTERS.with(|f| f.borrow_mut().clear());
    SHOWN.with(|s| s.borrow_mut().clear());
}

/// `warnings.warn`; `place` tells one call in the program from another
pub fn warn(message: Exc, category: &'static str, place: u32) -> Res<()> {
    let warning = if message.is("Warning") { message } else { Exc::with_args(category, vec![message.to_value()]) };
    let action = FILTERS.with(|f| f.borrow().iter().find(|(_, c)| warning.is(c)).map(|(a, _)| a.clone()));
    let text = warning.py_str();
    let seen = |key: String| !SHOWN.with(|s| s.borrow_mut().insert(key));
    let shown = match action.as_deref().unwrap_or("default") {
        "ignore" => false,
        "error" => return Err(warning),
        "always" => true,
        "default" => !seen(format!("{place} {} {text}", warning.class())),
        _ => !seen(format!("{} {text}", warning.class())),
    };
    if shown {
        print_err(&format!("{}: {text}\n", warning.class()));
    }
    Ok(())
}
