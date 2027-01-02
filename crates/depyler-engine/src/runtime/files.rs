// Files, paths and the `os` calls that go with them
use super::thread::{Program, ProgramCell};
use super::*;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path as StdPath, PathBuf};

pub fn os_error(err: &std::io::Error, name: &str) -> Exc {
    use std::io::ErrorKind::*;
    let (class, code, text) = match err.kind() {
        NotFound => ("FileNotFoundError", 2, "No such file or directory".to_string()),
        AlreadyExists => ("FileExistsError", 17, "File exists".to_string()),
        PermissionDenied => ("PermissionError", 13, "Permission denied".to_string()),
        // elsewhere than Windows the system's number is Python's
        _ if cfg!(unix) && err.raw_os_error().is_some() => {
            let text = err.to_string();
            let text = text.rsplit_once(" (os error ").map_or(text.as_str(), |(words, _)| words).to_string();
            ("OSError", err.raw_os_error().unwrap_or(0), text)
        }
        _ if cfg!(windows) && err.raw_os_error().is_some() => {
            // what C makes of the Windows number, in C's words
            let (code, text) = match windows_errno(err.raw_os_error().unwrap_or(0)) {
                2 => (2, "No such file or directory"),
                9 => (9, "Bad file descriptor"),
                12 => (12, "Not enough space"),
                13 => (13, "Permission denied"),
                17 => (17, "File exists"),
                24 => (24, "Too many open files"),
                28 => (28, "No space left on device"),
                32 => (32, "Broken pipe"),
                _ => (22, "Invalid argument"),
            };
            ("OSError", code, text.to_string())
        }
        _ => {
            let code = err.raw_os_error().unwrap_or(0);
            return Exc::unnumbered(&format!("[Errno {code}] {err}: {}", str_repr(name)), name);
        }
    };
    named(class, code, &text, name)
}

/// The error of a call that asks the system directly, as `os` and `pathlib` do
/// where `open` goes through C. Windows words these in its own way
pub fn system_error(err: &std::io::Error, name: &str, second: Option<&str>) -> Exc {
    let Some(code) = err.raw_os_error().filter(|_| cfg!(windows)) else {
        return match second {
            None => os_error(err, name),
            Some(second) => os_error(err, name).with_second_file(second),
        };
    };
    let text = err.to_string();
    let text = text.rsplit_once(" (os error ").map_or(text.as_str(), |(words, _)| words);
    let text = Value::Str(Str::from(text.trim_end_matches(|c: char| c == '.' || c.is_whitespace())));
    let second = second.map_or(Value::None, |name| Value::Str(Str::from(name)));
    let number = Value::Int(windows_errno(code).into());
    Exc::with_args("OSError", vec![number, text, Value::Str(Str::from(name)), Value::Int(code.into()), second])
}

/// The C error number CPython gives for a Windows one
fn windows_errno(code: i32) -> i32 {
    match code {
        2 | 3 | 15 | 18 | 53 | 67 | 161 | 206 => 2,
        10 => 7,
        11 | 188..=202 => 8,
        6 | 114 | 130 => 9,
        128 | 129 => 10,
        89 | 164 | 215 => 11,
        7..=9 | 1816 => 12,
        5 | 16 | 19..=36 | 65 | 82 | 83 | 108 | 132 | 158 | 167 => 13,
        80 | 183 => 17,
        17 => 18,
        267 => 20,
        4 => 24,
        112 => 28,
        109 | 232 => 32,
        145 => 41,
        1113 => 42,
        10000..=11999 => code,
        _ => 22,
    }
}

fn named(class: &'static str, code: i32, text: &str, name: &str) -> Exc {
    let text = Value::Str(Str::from(text));
    Exc::with_args(class, vec![Value::Int(code.into()), text, Value::Str(Str::from(name))])
}

enum Mode {
    Read(Reading),
    /// Bytes, read as they are asked for, and written too with a "+" mode
    Stream(std::io::BufReader<std::fs::File>),
    Write(std::io::BufWriter<std::fs::File>),
    Out,
    Err,
    Closed,
}

/// Text, read and decoded a piece at a time
struct Reading {
    /// None for standard input
    source: Option<std::fs::File>,
    /// The start of a character whose end has not been read yet
    raw: Vec<u8>,
    /// What was decoded, and how much of it the program has had
    text: String,
    at: usize,
    /// A "\r" that may turn out to be the start of "\r\n"
    held: bool,
    errors: String,
    /// Every line ending becomes "\n"
    translate: bool,
}

impl Reading {
    fn new(source: Option<std::fs::File>, errors: &str, translate: bool) -> Reading {
        Reading { source, raw: Vec::new(), text: String::new(), at: 0, held: false, errors: errors.to_string(), translate }
    }
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }
    fn take(&mut self, end: usize) -> Str {
        let part = Str::from(self.rest()[..end].to_string());
        self.at += end;
        part
    }
    /// Decode another piece, or the last one
    fn add(&mut self, piece: &[u8], last: bool, any_end: bool) -> Res<()> {
        self.raw.extend_from_slice(piece);
        let ready = if last { self.raw.len() } else { whole_characters(&self.raw) };
        let data: Vec<u8> = self.raw.drain(..ready).collect();
        let mut text = if std::mem::take(&mut self.held) { "\r".to_string() } else { String::new() };
        match String::from_utf8(data) {
            Ok(good) => text.push_str(&good),
            Err(bad) => text.push_str(&Bytes::from(bad.into_bytes()).decode("utf-8", &self.errors)?),
        }
        if (self.translate || any_end) && !last && text.ends_with('\r') {
            text.pop();
            self.held = true;
        }
        if self.translate && text.contains('\r') {
            text = text.replace("\r\n", "\n").replace('\r', "\n");
        }
        self.text.drain(..std::mem::take(&mut self.at));
        self.text.push_str(&text);
        Ok(())
    }
}

/// How much of the data is not the start of a character that is cut off
fn whole_characters(data: &[u8]) -> usize {
    let mut at = 0;
    while let Err(e) = std::str::from_utf8(&data[at..]) {
        at += e.valid_up_to();
        match e.error_len() {
            Some(n) => at += n,
            None => return at,
        }
    }
    data.len()
}

struct FileObj {
    mode: Mode,
    /// Write "\n" as the platform's line ending
    native_lines: bool,
    /// Opened with `b`, so it holds bytes rather than text
    binary: bool,
    /// Opened with `newline=""`: a lone "\r" ends a line too
    any_end: bool,
    /// `name` and `mode`
    name: Str,
    opened: Str,
    /// Gone once closed, as `tempfile.NamedTemporaryFile` has it
    passing: bool,
}

impl Drop for FileObj {
    fn drop(&mut self) {
        self.end();
    }
}

impl FileObj {
    fn end(&mut self) {
        self.mode = Mode::Closed;
        if std::mem::take(&mut self.passing) {
            let _ = std::fs::remove_file(&*self.name);
        }
    }
    fn standard(mode: Mode, name: &'static str) -> File {
        let (name, opened) = (s(name), s(if matches!(mode, Mode::Read(_)) { "r" } else { "w" }));
        File(Rc::new(RefCell::new(FileObj { mode, native_lines: false, binary: false, any_end: false, name, opened, passing: false })))
    }
}

/// An open file, or standard output or error
#[derive(Clone)]
pub struct File(Rc<RefCell<FileObj>>);

pub fn stdout() -> File {
    FileObj::standard(Mode::Out, "<stdout>")
}
pub fn stderr() -> File {
    FileObj::standard(Mode::Err, "<stderr>")
}
/// One for the whole program, as it may hold text that was read but not used
static STDIN: Program<File> =
    Program::new(|| ProgramCell::new(FileObj::standard(Mode::Read(Reading::new(None, "strict", true)), "<stdin>")));
pub fn stdin() -> File {
    STDIN.with(File::clone)
}

pub fn open(name: impl AsRef<StdPath>, mode: &str, newline: Option<&str>) -> Res<File> {
    open_decoding(name, mode, newline, "strict")
}

/// `open(..., errors=...)`: "replace" or "ignore" for bytes that are not utf-8
pub fn open_decoding(name: impl AsRef<StdPath>, mode: &str, newline: Option<&str>, errors: &str) -> Res<File> {
    let path = name.as_ref();
    let shown = path.to_string_lossy().to_string();
    let fail = |e: std::io::Error| os_error(&e, &shown);
    let binary = mode.contains('b');
    check_mode(mode)?;
    let mut options = open_options();
    let opened = match mode.chars().find(|c| "rwax".contains(*c)).unwrap_or('r') {
        'r' => {
            if path.is_dir() {
                return Err(named("PermissionError", 13, "Permission denied", &shown));
            }
            let file = options.read(true).write(mode.contains('+')).open(path).map_err(fail)?;
            if binary {
                Mode::Stream(std::io::BufReader::new(file))
            } else {
                Mode::Read(Reading::new(Some(file), errors, newline.is_none()))
            }
        }
        how => {
            match how {
                'a' => options.append(true).create(true),
                'x' => options.write(true).create_new(true),
                _ => options.write(true).create(true).truncate(true),
            };
            let mut file = options.read(mode.contains('+')).open(path).map_err(fail)?;
            if how == 'a' {
                // so that `tell` counts what is there already
                file.seek(SeekFrom::End(0)).map_err(fail)?;
            }
            if mode.contains('+') {
                Mode::Stream(std::io::BufReader::new(file))
            } else {
                Mode::Write(std::io::BufWriter::new(file))
            }
        }
    };
    let native_lines = cfg!(windows) && !binary && newline.is_none();
    let (any_end, name) = (newline == Some(""), Str::from(shown));
    // a file of bytes says its mode in a fixed order
    let opened_as = Str::from(match mode.chars().find(|c| "rwax".contains(*c)).filter(|_| binary) {
        Some('w') if mode.contains('+') => "rb+".to_string(),
        Some(how) => format!("{how}b{}", if mode.contains('+') { "+" } else { "" }),
        None => mode.to_string(),
    });
    Ok(File(Rc::new(RefCell::new(FileObj { mode: opened, native_lines, binary, any_end, name, opened: opened_as, passing: false }))))
}

fn check_mode(mode: &str) -> Res<()> {
    let fail = |text: &str| Err(Exc::new("ValueError", text));
    let twice = mode.char_indices().any(|(i, c)| mode[..i].contains(c));
    if twice || !mode.chars().all(|c| "rwaxbt+".contains(c)) {
        return fail(&format!("invalid mode: {}", Str::from(mode).repr()));
    }
    if mode.contains('b') && mode.contains('t') {
        return fail("can't have text and binary mode at once");
    }
    match mode.chars().filter(|c| "rwax".contains(*c)).count() {
        0 => fail("Must have exactly one of create/read/write/append mode and at most one plus"),
        1 => Ok(()),
        _ => fail("must have exactly one of create/read/write/append mode"),
    }
}

/// As CPython opens files: on Windows an open file cannot be deleted
fn open_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        const SHARE_READ_AND_WRITE: u32 = 3;
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, SHARE_READ_AND_WRITE);
    }
    options
}

/// `open` with a mode that is only known while running, so the program was
/// built for a file of text
pub fn open_text(name: impl AsRef<StdPath>, mode: &str, newline: Option<&str>) -> Res<File> {
    check_mode(mode)?;
    if mode.contains(['b', '+']) {
        cannot(&format!("the open() mode {mode:?} when it is not written out"));
    }
    open(name, mode, newline)
}

fn closed() -> Exc {
    Exc::new("ValueError", "I/O operation on closed file.")
}
fn unnamed(err: std::io::Error) -> Exc {
    Exc::new("OSError", &err.to_string())
}

/// The files `fileno` was asked about. Their numbers start at 3, after
/// standard input, output and error
static NUMBERED: Program<RefCell<Vec<Weak<RefCell<FileObj>>>>> = Program::new(|| ProgramCell::new(RefCell::new(Vec::new())));

/// What `os.stat` and `os.fstat` give
#[derive(Clone)]
pub struct Stat(std::fs::Metadata);

impl Stat {
    pub fn size(&self) -> i64 {
        self.0.len() as i64
    }
    pub fn modified(&self) -> f64 {
        let Ok(time) = self.0.modified() else { return 0.0 };
        match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(after) => after.as_secs() as f64 + f64::from(after.subsec_nanos()) * 1e-9,
            Err(before) => -before.duration().as_secs_f64(),
        }
    }
}

impl Object for Stat {
    fn class_name(&self) -> &'static str {
        "stat_result"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["stat_result"]
    }
    fn address(&self) -> usize {
        self as *const Stat as usize
    }
    fn obj_repr(&self) -> String {
        cannot("printing an os.stat_result")
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "st_size" => self.size().to_value(),
            "st_mtime" => self.modified().to_value(),
            _ => cannot(&format!("{name} of an os.stat_result")),
        })
    }
}

pub fn os_stat(name: &Str) -> Res<Stat> {
    std::fs::metadata(&**name).map(Stat).map_err(|e| system_error(&e, name, None))
}
pub fn os_fstat(number: i64) -> Res<Stat> {
    let bad = || {
        let words = |text| Value::Str(s(text));
        Exc::with_args(
            "OSError",
            if cfg!(windows) {
                vec![Value::Int(9), words("The handle is invalid"), Value::None, Value::Int(6), Value::None]
            } else {
                vec![Value::Int(9), words("Bad file descriptor")]
            },
        )
    };
    if (0..3).contains(&number) {
        cannot("os.fstat() of standard input or output");
    }
    let file = usize::try_from(number).ok().and_then(|n| NUMBERED.with(|all| all.borrow().get(n - 3)?.upgrade()));
    let file = file.ok_or_else(bad)?;
    let found = match &file.borrow().mode {
        Mode::Read(Reading { source: Some(file), .. }) => file.metadata(),
        Mode::Stream(file) => file.get_ref().metadata(),
        Mode::Write(file) => file.get_ref().metadata(),
        _ => return Err(bad()),
    };
    found.map(Stat).map_err(unnamed)
}

impl File {
    pub fn passes(&self) {
        self.0.borrow_mut().passing = true;
    }
    pub fn write_bytes(&self, bytes: &[u8]) -> Res<()> {
        let mut obj = self.0.borrow_mut();
        let (binary, both) = (obj.binary, obj.opened.contains('+'));
        let done = match &mut obj.mode {
            Mode::Write(file) => file.write_all(bytes),
            // first go to where reading has got to
            Mode::Stream(file) if both => file.seek(SeekFrom::Current(0)).and_then(|_| file.get_mut().write_all(bytes)),
            Mode::Out => std::io::stdout().write_all(bytes),
            Mode::Err => {
                flush();
                std::io::stderr().write_all(bytes)
            }
            Mode::Stream(_) => return Err(Exc::new("OSError", "write")),
            Mode::Read(_) => return Err(Exc::new("OSError", "not writable")),
            Mode::Closed if binary => return Err(Exc::new("ValueError", "write to closed file")),
            Mode::Closed => return Err(closed()),
        };
        done.map_err(unnamed)
    }
    pub fn write(&self, text: &str) -> Res<i64> {
        let native = self.0.borrow().native_lines && text.contains('\n');
        if native {
            self.write_bytes(text.replace('\n', "\r\n").as_bytes())?;
        } else {
            self.write_bytes(text.as_bytes())?;
        }
        Ok(text.chars().count() as i64)
    }
    pub fn writelines(&self, lines: impl Iterator<Item = Str>) -> Res<()> {
        for line in lines {
            self.write(&line)?;
        }
        Ok(())
    }
    /// Read and decode some more, or all there is. False at the end
    fn fill(&self, all: bool) -> Res<bool> {
        let mut piece = Vec::new();
        if matches!(self.0.borrow().mode, Mode::Read(Reading { source: None, .. })) {
            // a line at a time, so that `input()` still gets the lines after it
            let read = super::thread::blocking(|| {
                let mut input = std::io::stdin().lock();
                if all { input.read_to_end(&mut piece) } else { input.read_until(b'\n', &mut piece) }
            });
            read.map_err(unnamed)?;
        }
        let mut obj = self.0.borrow_mut();
        let any_end = obj.any_end;
        match &mut obj.mode {
            Mode::Read(text) => {
                if let Some(file) = &mut text.source {
                    let read = if all {
                        file.read_to_end(&mut piece)
                    } else {
                        // CPython's own size, which decides how far it has read when it finds bad data
                        piece.resize(8192, 0);
                        file.read(&mut piece)
                    };
                    piece.truncate(read.map_err(unnamed)?);
                }
                text.add(&piece, all || piece.is_empty(), any_end)?;
                Ok(!all && !piece.is_empty())
            }
            Mode::Stream(_) => cannot("reading text from a file of bytes"),
            Mode::Closed => Err(closed()),
            _ => Err(Exc::new("OSError", "not readable")),
        }
    }
    /// The text up to the place `end` finds, reading on until it does. It is
    /// given the unread text and how much of that it has seen
    fn read_text(&self, mut end: impl FnMut(&str, usize) -> Option<usize>) -> Res<Str> {
        let (mut seen, mut more) = (0, true);
        loop {
            if let Mode::Read(text) = &mut self.0.borrow_mut().mode {
                if let Some(at) = end(text.rest(), seen) {
                    return Ok(text.take(at));
                }
                seen = text.rest().len();
                if !more {
                    return Ok(text.take(seen));
                }
            }
            more = self.fill(false)?;
        }
    }
    /// The file of bytes, to do `what` with
    fn stream<R>(&self, what: &str, work: impl FnOnce(&mut std::io::BufReader<std::fs::File>) -> std::io::Result<R>) -> Res<R> {
        match &mut self.0.borrow_mut().mode {
            Mode::Stream(file) => work(file).map_err(unnamed),
            Mode::Read(_) => cannot("reading bytes from a file of text"),
            Mode::Closed => Err(Exc::new("ValueError", &format!("{what} of closed file"))),
            _ => Err(Exc::new("OSError", "read")),
        }
    }
    /// Where the next byte is read or written
    pub fn tell(&self) -> Res<i64> {
        let mut obj = self.0.borrow_mut();
        let binary = obj.binary;
        let at = match &mut obj.mode {
            Mode::Stream(file) => file.stream_position(),
            // asking the writer itself would write out what it holds
            Mode::Write(file) if binary => {
                let waiting = file.buffer().len() as u64;
                file.get_ref().stream_position().map(|n| n + waiting)
            }
            Mode::Closed => return Err(Exc::new("ValueError", "I/O operation on closed file")),
            _ => cannot("tell() of a file of text"),
        };
        at.map(|n| n as i64).map_err(unnamed)
    }
    /// Go to `offset` from the start (0), from here (1) or from the end (2)
    pub fn seek(&self, offset: i64, from: i64) -> Res<i64> {
        let mut obj = self.0.borrow_mut();
        let binary = obj.binary;
        if matches!(obj.mode, Mode::Closed) {
            return Err(Exc::new("ValueError", "seek of closed file"));
        }
        if let (Mode::Read(text), 0, 0) = (&mut obj.mode, offset, from) {
            let Some(mut file) = text.source.take() else { cannot("seek() of standard input") };
            file.seek(SeekFrom::Start(0)).map_err(unnamed)?;
            *text = Reading::new(Some(file), &text.errors, text.translate);
            return Ok(0);
        }
        let invalid = || Exc::with_args("OSError", vec![Value::Int(22), Value::Str(s("Invalid argument"))]);
        let to = match from {
            0 => SeekFrom::Start(u64::try_from(offset).map_err(|_| invalid())?),
            1 => SeekFrom::Current(offset),
            2 => SeekFrom::End(offset),
            _ => return Err(Exc::new("ValueError", &format!("whence value {from} unsupported"))),
        };
        let at = match &mut obj.mode {
            Mode::Stream(file) => file.seek(to),
            Mode::Write(file) if binary => file.seek(to),
            _ => cannot("seek() in a file of text to anywhere but its start"),
        };
        at.map(|n| n as i64).map_err(|_| invalid())
    }
    /// The number `os.fstat` knows this file by
    pub fn fileno(&self) -> Res<i64> {
        match self.0.borrow().mode {
            Mode::Read(Reading { source: None, .. }) => return Ok(0),
            Mode::Out => return Ok(1),
            Mode::Err => return Ok(2),
            Mode::Closed => return Err(Exc::new("ValueError", "I/O operation on closed file")),
            _ => {}
        }
        let me = Rc::downgrade(&self.0);
        let at = NUMBERED.with(|all| {
            let mut all = all.borrow_mut();
            let known = all.iter().position(|one| one.ptr_eq(&me));
            let free = || all.iter().position(|one| one.strong_count() == 0);
            let (at, len) = (known.or_else(free).unwrap_or(all.len()), all.len());
            all.resize(len.max(at + 1), Weak::new());
            all[at] = me;
            at
        });
        Ok(at as i64 + 3)
    }
    pub fn read(&self, count: Option<i64>) -> Res<Str> {
        let Some(count) = count.filter(|n| *n >= 0) else {
            self.fill(true)?;
            return self.read_text(|rest, _| Some(rest.len()));
        };
        if self.closed() {
            return Err(closed());
        }
        let mut left = count as usize;
        self.read_text(|rest, seen| match rest[seen..].char_indices().nth(left) {
            Some((i, _)) => Some(seen + i),
            None => {
                left -= rest[seen..].chars().count();
                (left == 0).then_some(rest.len())
            }
        })
    }
    pub fn readline(&self) -> Res<Str> {
        let any_end = self.0.borrow().any_end;
        self.read_text(|rest, seen| {
            let end = seen + rest[seen..].find(|c| c == '\n' || any_end && c == '\r')?;
            Some(if rest[end..].starts_with("\r\n") { end + 2 } else { end + 1 })
        })
    }
    /// The lines of a loop over the file, each read when it is asked for
    pub fn lines(&self) -> Iter<Str> {
        let file = self.clone();
        Iter::from_fn(move || file.readline().map(|line| Some(line).filter(|line| !line.is_empty())))
    }
    pub fn lines_bytes(&self) -> Iter<Bytes> {
        let (file, mut begun) = (self.clone(), false);
        Iter::from_fn(move || {
            if !std::mem::replace(&mut begun, true) {
                file.entered()?;
            }
            file.next_bytes()
        })
    }
    /// The same for `next(file)`, which a closed file answers in other words
    pub fn more_bytes(&self) -> Iter<Bytes> {
        let file = self.clone();
        Iter::from_fn(move || file.next_bytes())
    }
    pub fn next_bytes(&self) -> Res<Option<Bytes>> {
        self.readline_bytes().map(|line| Some(line).filter(|line| !line.is_empty()))
    }
    /// The file, unless it is closed
    pub fn entered(&self) -> Res<&File> {
        if self.closed() { Err(closed()) } else { Ok(self) }
    }
    pub fn is_binary(&self) -> bool {
        self.0.borrow().binary
    }
    pub fn closed(&self) -> bool {
        matches!(self.0.borrow().mode, Mode::Closed)
    }
    pub fn name(&self) -> Str {
        self.0.borrow().name.clone()
    }
    pub fn mode(&self) -> Str {
        self.0.borrow().opened.clone()
    }
    pub fn readlines(&self) -> Res<List<Str>> {
        let mut lines = Vec::new();
        loop {
            let line = self.readline()?;
            if line.is_empty() {
                return Ok(List::new(lines));
            }
            lines.push(line);
        }
    }
    pub fn write_data(&self, data: &Bytes) -> Res<i64> {
        self.write_bytes(data)?;
        Ok(data.len() as i64)
    }
    pub fn writelines_data(&self, lines: impl Iterator<Item = Bytes>) -> Res<()> {
        for line in lines {
            self.write_bytes(&line)?;
        }
        Ok(())
    }
    pub fn read_data(&self, count: Option<i64>) -> Res<Bytes> {
        let most = count.filter(|n| *n >= 0).map_or(u64::MAX, |n| n as u64);
        let mut data = Vec::new();
        self.stream("read", |file| file.take(most).read_to_end(&mut data))?;
        Ok(Bytes::from(data))
    }
    pub fn readline_bytes(&self) -> Res<Bytes> {
        let mut line = Vec::new();
        self.stream("readline", |file| file.read_until(b'\n', &mut line))?;
        Ok(Bytes::from(line))
    }
    pub fn readlines_bytes(&self) -> Res<List<Bytes>> {
        Ok(List::new(self.lines_bytes().rest()?))
    }
    pub fn flush(&self) -> Res<()> {
        let mut obj = self.0.borrow_mut();
        let writing = obj.binary && &*obj.opened != "rb";
        match &mut obj.mode {
            Mode::Write(file) => file.flush().map_err(unnamed),
            Mode::Closed if writing => Err(Exc::new("ValueError", "flush of closed file")),
            Mode::Closed => Err(closed()),
            _ => Ok(()),
        }
    }
    pub fn close(&self) -> Res<()> {
        if !self.closed() {
            self.flush()?;
        }
        self.0.borrow_mut().end();
        Ok(())
    }
}

/// Closes the file when a `with` block is left, however that happens
pub struct Closer(pub File);
impl Drop for Closer {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

impl Object for File {
    fn class_name(&self) -> &'static str {
        let obj = self.0.borrow();
        match (obj.binary, obj.opened.contains('+'), obj.opened.contains('r')) {
            (false, ..) => "TextIOWrapper",
            (_, true, _) => "BufferedRandom",
            (.., true) => "BufferedReader",
            _ => "BufferedWriter",
        }
    }
    fn classes(&self) -> &'static [&'static str] {
        if self.0.borrow().binary { &["file", "BufferedIOBase"] } else { &["file", "TextIOWrapper"] }
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    /// An attribute of a file whose type is only known at run time
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "name" => self.name().to_value(),
            "mode" => self.mode().to_value(),
            "closed" => self.closed().to_value(),
            _ => cannot(&format!("the attribute {name} of a file")),
        })
    }
    /// A method of a file whose type is only known at run time
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let binary = self.0.borrow().binary;
        let most = if name == "seek" { 2 } else { usize::from(matches!(name, "read" | "write" | "writelines")) };
        takes_at_most(name, &args, most)?;
        let arg = || args.first().ok_or_else(|| Exc::new("TypeError", &format!("{name}() is missing an argument")));
        let count = || args.first().map_or(Ok(None), Option::<i64>::from_value);
        Ok(match name {
            "write" if binary => self.write_data(&Bytes::from_value(arg()?)?)?.to_value(),
            "write" => self.write(&Str::from_value(arg()?)?)?.to_value(),
            "writelines" => {
                for line in arg()?.iter()? {
                    self.call("write", vec![line])?;
                }
                Value::None
            }
            "read" if binary => self.read_data(count()?)?.to_value(),
            "read" => self.read(count()?)?.to_value(),
            "readline" if binary => self.readline_bytes()?.to_value(),
            "readline" => self.readline()?.to_value(),
            "readlines" if binary => self.readlines_bytes()?.into_value(),
            "readlines" => self.readlines()?.into_value(),
            // a step of a loop over the file; None at the end
            "next line" if binary => self.next_bytes()?.map_or(Value::None, Value::Bytes),
            "next line" => self.lines().step()?.map_or(Value::None, Value::Str),
            "tell" => self.tell()?.to_value(),
            "seek" => {
                let from = args.get(1).map_or(Ok(0), i64::from_value)?;
                self.seek(i64::from_value(arg()?)?, from)?.to_value()
            }
            "fileno" => self.fileno()?.to_value(),
            "flush" => {
                self.flush()?;
                Value::None
            }
            "close" => {
                self.close()?;
                Value::None
            }
            _ => cannot(&format!("the method {name} of a file")),
        })
    }
}

/// `pathlib.Path`
#[derive(Clone)]
pub struct Path(pub PathBuf);

/// `p.parents`: the folders a path is in, the nearest first
#[derive(Clone)]
pub struct Parents(Rc<Vec<Path>>);

impl Parents {
    pub fn all(&self) -> Tup<Path> {
        Tup(self.0.clone())
    }
    pub fn at(&self, i: i64) -> Res<Path> {
        let at = if i < 0 { i + self.0.len() as i64 } else { i };
        let found = usize::try_from(at).ok().and_then(|at| self.0.get(at));
        found.cloned().ok_or_else(|| Exc::with_args("IndexError", vec![i.to_value()]))
    }
}

impl Object for Parents {
    fn class_name(&self) -> &'static str {
        "_PathParents"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["_PathParents"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<{}.parents>", if cfg!(windows) { "WindowsPath" } else { "PosixPath" })
    }
    fn obj_truthy(&self) -> bool {
        !self.0.is_empty()
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        match (name, args.as_slice()) {
            ("as a tuple", _) => Ok(self.all().to_value()),
            ("__getitem__", [i]) => match i.whole() {
                Some(i) => Ok(self.at(i)?.to_value()),
                None => Err(Exc::new("TypeError", &format!("'>=' not supported between instances of '{}' and 'int'", i.type_name()))),
            },
            _ => Err(no_attribute(self.class_name(), name)),
        }
    }
}

/// Tidy a path the way `pathlib` does
pub fn path(text: impl AsRef<StdPath>) -> Path {
    // as `pathlib` does, leave out every ".", and on Windows turn every "/"
    let text = text.as_ref();
    let turned = text.to_str().filter(|t| cfg!(windows) && t.starts_with("//")).map(|t| PathBuf::from(t.replace('/', "\\")));
    let tidy: PathBuf = turned.as_deref().unwrap_or(text).components().filter(|c| *c != std::path::Component::CurDir).collect();
    Path(if tidy.as_os_str().is_empty() { PathBuf::from(".") } else { tidy })
}

impl AsRef<StdPath> for Path {
    fn as_ref(&self) -> &StdPath {
        &self.0
    }
}

fn lossy(text: Option<&std::ffi::OsStr>) -> Str {
    text.map_or(s(""), |t| Str::from(t.to_string_lossy().into_owned()))
}

impl Path {
    pub fn text(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
    fn fail(&self) -> impl Fn(std::io::Error) -> Exc + '_ {
        |e| system_error(&e, &self.text(), None)
    }
    pub fn join(&self, part: impl AsRef<StdPath>) -> Path {
        path(self.0.join(part))
    }
    pub fn name(&self) -> Str {
        // `pathlib` calls a last part of ".." a name
        if self.0.ends_with("..") { s("..") } else { lossy(self.0.file_name()) }
    }
    pub fn stem(&self) -> Str {
        let name = self.name();
        Str::from(&name[..name.len() - self.suffix().len()])
    }
    pub fn suffix(&self) -> Str {
        let name = self.name();
        let dot = name.rfind('.').filter(|i| (1..name.len() - 1).contains(i));
        dot.map_or(s(""), |i| Str::from(&name[i..]))
    }
    pub fn parent(&self) -> Path {
        self.0.parent().map_or(self.clone(), path)
    }
    pub fn parents(&self) -> Parents {
        let above = |p: &Path| Some(p.parent()).filter(|up| up.0 != p.0);
        Parents(Rc::new(std::iter::successors(above(self), above).collect()))
    }
    /// How `pathlib` compares: on Windows, large and small letters are the same
    fn plain(&self) -> String {
        if cfg!(windows) { self.text().to_lowercase() } else { self.text() }
    }
    pub fn with_suffix(&self, suffix: &str) -> Res<Path> {
        let dotted = suffix.is_empty() || (suffix.starts_with('.') && suffix != ".");
        if !dotted || suffix.contains(std::path::is_separator) {
            return Err(Exc::new("ValueError", &format!("Invalid suffix {}", str_repr(suffix))));
        }
        self.named(&format!("{}{suffix}", self.stem()))
    }
    pub fn with_name(&self, name: &str) -> Res<Path> {
        if !self.name().is_empty() && (name.is_empty() || name == "." || name.contains(std::path::is_separator)) {
            return Err(Exc::new("ValueError", &format!("Invalid name {}", str_repr(name))));
        }
        self.named(name)
    }
    fn named(&self, name: &str) -> Res<Path> {
        if self.name().is_empty() {
            return Err(Exc::new("ValueError", &format!("{} has an empty name", self.obj_repr())));
        }
        Ok(Path(self.0.parent().map_or_else(PathBuf::new, PathBuf::from).join(name)))
    }
    pub fn exists(&self) -> bool {
        // the second is for a device, as `nul` on Windows
        self.0.exists() || std::fs::exists(&self.0).unwrap_or(false)
    }
    pub fn is_absolute(&self) -> bool {
        self.0.is_absolute()
    }
    pub fn expanduser(&self) -> Res<Path> {
        let text = Str::from(self.text());
        if !text.starts_with('~') {
            return Ok(self.clone());
        }
        let made = os_expanduser(&text);
        if made.starts_with('~') {
            return Err(Exc::new("RuntimeError", "Could not determine home directory."));
        }
        Ok(path(&*made))
    }
    pub fn is_file(&self) -> bool {
        self.0.is_file()
    }
    pub fn is_dir(&self) -> bool {
        self.0.is_dir()
    }
    pub fn is_symlink(&self) -> bool {
        std::fs::symlink_metadata(&self.0).is_ok_and(|m| m.is_symlink())
    }
    pub fn as_posix(&self) -> Str {
        Str::from(if cfg!(windows) { self.text().replace('\\', "/") } else { self.text() })
    }
    pub fn parts(&self) -> Tup<Str> {
        let mut out: Vec<String> = Vec::new();
        for c in self.0.components() {
            match c {
                std::path::Component::CurDir => {}
                std::path::Component::RootDir if cfg!(windows) && !out.is_empty() => out[0].push('\\'),
                other => out.push(other.as_os_str().to_string_lossy().into_owned()),
            }
        }
        Tup::new(out.into_iter().map(Str::from).collect())
    }
    /// What is left of the path after `other`, if it starts with that
    fn after(&self, other: &Path) -> Option<Path> {
        let (mine, theirs) = (self.parts(), other.parts());
        let same = |a: &Str, b: &Str| a == b || cfg!(windows) && a.to_lowercase() == b.to_lowercase();
        let starts = mine.0.len() >= theirs.0.len() && mine.0.iter().zip(theirs.0.iter()).all(|(a, b)| same(a, b));
        starts.then(|| path(mine.0[theirs.0.len()..].iter().map(|p| &**p).collect::<PathBuf>()))
    }
    pub fn relative_to(&self, other: &Path) -> Res<Path> {
        let what = || format!("{} is not in the subpath of {}", str_repr(&self.text()), str_repr(&other.text()));
        self.after(other).ok_or_else(|| Exc::new("ValueError", &what()))
    }
    pub fn is_relative_to(&self, other: &Path) -> bool {
        self.after(other).is_some()
    }
    pub fn rmdir(&self) -> Res<()> {
        std::fs::remove_dir(&self.0).map_err(self.fail())
    }
    pub fn resolve(&self) -> Path {
        abspath(&self.0).map_or(self.clone(), path)
    }
    pub fn read_text(&self) -> Res<Str> {
        open(self, "r", None)?.read(None)
    }
    pub fn read_bytes(&self) -> Res<Bytes> {
        open(self, "rb", None)?.read_data(None)
    }
    pub fn write_bytes(&self, data: &Bytes) -> Res<i64> {
        let file = open(self, "wb", None)?;
        file.write_data(data)?;
        file.close()?;
        Ok(data.len() as i64)
    }
    pub fn write_text(&self, text: &str) -> Res<i64> {
        let file = open(self, "w", None)?;
        let count = file.write(text)?;
        file.close()?;
        Ok(count)
    }
    pub fn mkdir(&self, parents: bool, exist_ok: bool) -> Res<()> {
        let Err(err) = std::fs::create_dir(&self.0) else { return Ok(()) };
        if parents && err.kind() == std::io::ErrorKind::NotFound && self.0.parent().is_some_and(|up| path(up).0 != self.0) {
            self.parent().mkdir(true, true)?;
            return self.mkdir(false, exist_ok);
        }
        if exist_ok && self.is_dir() { Ok(()) } else { Err(self.fail()(err)) }
    }
    pub fn symlink_to(&self, target: &Str, folder: bool) -> Res<()> {
        #[cfg(windows)]
        let made = {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            // Windows has two kinds; a folder that is there gets its own
            let there = self.0.parent().map_or(PathBuf::from(&**target), |up| up.join(&**target));
            if folder || there.is_dir() { symlink_dir(&**target, &self.0) } else { symlink_file(&**target, &self.0) }
        };
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&**target, &self.0);
        made.map_err(|e| system_error(&e, target, Some(&self.text())))
    }
    pub fn unlink(&self, missing_ok: bool) -> Res<()> {
        match std::fs::remove_file(&self.0) {
            Err(e) if missing_ok && e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            done => done.map_err(self.fail()),
        }
    }
    pub fn stat(&self) -> Res<Stat> {
        os_stat(&Str::from(self.text()))
    }
    pub fn iterdir(&self) -> Res<List<Path>> {
        // in the order the system gives them, as in Python
        let found = std::fs::read_dir(&self.0).map_err(self.fail())?.flatten();
        Ok(List::new(found.map(|entry| path(entry.path())).collect()))
    }
}

impl Object for Path {
    fn class_name(&self) -> &'static str {
        if cfg!(windows) { "WindowsPath" } else { "PosixPath" }
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Path", "PurePath"]
    }
    fn address(&self) -> usize {
        self as *const Path as usize
    }
    fn obj_repr(&self) -> String {
        format!("{}({})", self.class_name(), str_repr(&self.text().replace('\\', "/")))
    }
    fn obj_str(&self) -> String {
        self.text()
    }
    fn obj_eq(&self, other: &Path) -> bool {
        self.0 == other.0 || (cfg!(windows) && self.plain() == other.plain())
    }
    fn obj_hash(&self) -> u64 {
        Str::from(self.plain()).py_hash()
    }
    fn obj_cmp(&self, other: &Path) -> Res<std::cmp::Ordering> {
        let sep = std::path::MAIN_SEPARATOR;
        Ok(self.plain().split(sep).cmp(other.plain().split(sep)))
    }
    /// An attribute of a path whose type is only known at run time
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "name" => self.name().to_value(),
            "stem" => self.stem().to_value(),
            "suffix" => self.suffix().to_value(),
            "parent" => self.parent().to_value(),
            "parents" => self.parents().to_value(),
            "parts" => self.parts().to_value(),
            _ => return Err(path_lacks(self.class_name(), name)),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        self.call_kw(name, args, Vec::new())
    }
    fn call_kw(&self, name: &str, args: Vec<Value>, kwargs: Vec<(&str, Value)>) -> Res<Value> {
        if name == "joinpath" && kwargs.is_empty() {
            let mut made = self.clone();
            for part in &args {
                made = made.join(&*fs_name(part)?);
            }
            return Ok(made.to_value());
        }
        // the parameters of each method, in the order `pathlib` takes them
        let order: &[&str] = match name {
            "exists" | "is_file" | "is_dir" | "resolve" | "iterdir" | "stat" | "read_bytes" | "is_symlink" | "is_absolute"
            | "as_posix" | "expanduser" | "rmdir" => &[],
            "write_bytes" => &["data"],
            "read_text" => &["encoding", "errors"],
            "write_text" => &["data", "encoding", "errors", "newline"],
            "mkdir" => &["mode", "parents", "exist_ok"],
            "unlink" => &["missing_ok"],
            "open" => &["mode", "buffering", "encoding", "errors", "newline"],
            "with_suffix" => &["suffix"],
            "with_name" => &["name"],
            "symlink_to" => &["target", "target_is_directory"],
            "__truediv__" | "__rtruediv__" | "relative_to" | "is_relative_to" => &["other"],
            _ => return Err(path_lacks(self.class_name(), name)),
        };
        takes_at_most(name, &args, order.len())?;
        let mut given: Vec<Option<Value>> = args.into_iter().map(Some).collect();
        given.resize(order.len(), None);
        for (key, value) in kwargs {
            let wrong = |what: &str| Exc::new("TypeError", &format!("{name}() got {what} '{key}'"));
            let Some(at) = order.iter().position(|p| *p == key) else {
                return Err(wrong("an unexpected keyword argument"));
            };
            if given[at].replace(value).is_some() {
                return Err(wrong("multiple values for argument"));
            }
        }
        let slot = |p: &str| order.iter().position(|o| *o == p).and_then(|at| given[at].clone());
        let need = |p: &str| {
            slot(p).ok_or_else(|| Exc::new("TypeError", &format!("{name}() missing 1 required positional argument: '{p}'")))
        };
        let flag = |p: &str| slot(p).is_some_and(|v| v.truthy());
        // a `str` argument that may also be left out or be None
        let word = |p: &str| match slot(p) {
            None | Some(Value::None) => Ok(None),
            Some(v) => Str::from_value(&v).map(Some),
        };
        if let Some(encoding) = word("encoding")? {
            if !matches!(encoding.to_lowercase().as_str(), "utf-8" | "utf8") {
                cannot("an encoding other than utf-8");
            }
        }
        let errors = word("errors")?.unwrap_or_else(|| s("strict"));
        let newline = word("newline")?;
        let opened = |mode: &str| {
            if mode.contains('+') {
                cannot(&format!("the open() mode {mode:?} when it is not written out"));
            }
            open_decoding(self, mode, newline.as_deref(), &errors)
        };
        Ok(match name {
            "exists" => self.exists().to_value(),
            "stat" => self.stat()?.to_value(),
            "read_bytes" => self.read_bytes()?.to_value(),
            "is_file" => self.is_file().to_value(),
            "is_dir" => self.is_dir().to_value(),
            "is_symlink" => self.is_symlink().to_value(),
            "is_absolute" => self.is_absolute().to_value(),
            "as_posix" => self.as_posix().to_value(),
            "expanduser" => self.expanduser()?.to_value(),
            "relative_to" => self.relative_to(&path(&*fs_name(&need("other")?)?))?.to_value(),
            "is_relative_to" => self.is_relative_to(&path(&*fs_name(&need("other")?)?)).to_value(),
            "write_bytes" => self.write_bytes(&Bytes::from_value(&need("data")?)?)?.to_value(),
            "rmdir" => {
                self.rmdir()?;
                Value::None
            }
            "symlink_to" => {
                self.symlink_to(&fs_name(&need("target")?)?, flag("target_is_directory"))?;
                Value::None
            }
            "resolve" => self.resolve().to_value(),
            "iterdir" => self.iterdir()?.into_value(),
            "read_text" => opened("r")?.read(None)?.to_value(),
            "write_text" => {
                let text = Str::from_value(&need("data")?)?;
                let file = opened("w")?;
                let count = file.write(&text)?;
                file.close()?;
                count.to_value()
            }
            "with_suffix" => self.with_suffix(&Str::from_value(&need("suffix")?)?)?.to_value(),
            "with_name" => self.with_name(&Str::from_value(&need("name")?)?)?.to_value(),
            "__truediv__" => self.join(&*fs_name(&need("other")?)?).to_value(),
            "__rtruediv__" => path(&*fs_name(&need("other")?)?).join(&self.0).to_value(),
            "mkdir" => {
                self.mkdir(flag("parents"), flag("exist_ok"))?;
                Value::None
            }
            "unlink" => {
                self.unlink(flag("missing_ok"))?;
                Value::None
            }
            "open" => opened(word("mode")?.as_deref().unwrap_or("r"))?.to_value(),
            _ => return Err(path_lacks(self.class_name(), name)),
        })
    }
}

/// What to say of a name that paths here do not have
fn path_lacks(class: &str, name: &str) -> Exc {
    // these are in Python, so saying there is no such attribute would mislead
    const PYTHONS: &str = " glob rglob rename replace match samefile with_stem \
        lstat touch suffixes as_uri absolute chmod walk home cwd owner group readlink anchor drive root ";
    if PYTHONS.contains(&format!(" {name} ")) {
        cannot(&format!("Path.{name} on a path whose type is only known at run time"));
    }
    no_attribute(class, name)
}

/// The name of a file given by a value of unknown type: a str or a path
pub fn fs_name(value: &Value) -> Res<Str> {
    if let Value::Str(name) = value {
        return Ok(name.clone());
    }
    Path::from_value(value).map(|p| Str::from(p.text())).map_err(|_| {
        let text = format!("expected str, bytes or os.PathLike object, not {}", value.type_name());
        Exc::new("TypeError", &text)
    })
}

fn abspath(name: &StdPath) -> std::io::Result<PathBuf> {
    std::path::absolute(name)
}

// `os` and `os.path`
pub fn os_join(parts: &[Str]) -> Str {
    let mut out = String::new();
    for part in parts {
        if StdPath::new(&**part).is_absolute() || part.starts_with('/') {
            out.clear();
        } else if !out.is_empty() && !out.ends_with(['/', '\\']) {
            out.push(std::path::MAIN_SEPARATOR);
        }
        out.push_str(part);
    }
    Str::from(out)
}
pub fn os_abspath(name: &Str) -> Str {
    abspath(StdPath::new(&**name)).map_or(name.clone(), |p| Str::from(p.to_string_lossy().into_owned()))
}
fn os_cut(name: &Str) -> usize {
    let seps: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    name.rfind(seps).map_or(0, |i| i + 1)
}
pub fn os_dirname(name: &Str) -> Str {
    let head = &name[..os_cut(name)];
    let short = head.trim_end_matches(['/', '\\']);
    Str::from(if short.is_empty() || short.ends_with(':') { head } else { short })
}
pub fn os_basename(name: &Str) -> Str {
    Str::from(&name[os_cut(name)..])
}
pub fn tempfile_gettempdir() -> Str {
    let p = std::env::temp_dir();
    let s = p.to_string_lossy();
    let trimmed = s.trim_end_matches(['/', '\\']);
    Str::from(if trimmed.is_empty() || trimmed.ends_with(':') { s.as_ref() } else { trimmed })
}
pub fn os_splitext(name: &Str) -> (Str, Str) {
    let base = os_cut(name);
    let start = base + name[base..].len() - name[base..].trim_start_matches('.').len();
    match name[start..].rfind('.') {
        Some(i) => (Str::from(&name[..start + i]), Str::from(&name[start + i..])),
        None => (name.clone(), s("")),
    }
}
pub fn os_remove(name: &Str) -> Res<()> {
    std::fs::remove_file(&**name).map_err(|e| system_error(&e, name, None))
}
pub fn os_mkdir(name: &Str) -> Res<()> {
    std::fs::create_dir(&**name).map_err(|e| system_error(&e, name, None))
}
pub fn os_rmdir(name: &Str) -> Res<()> {
    std::fs::remove_dir(&**name).map_err(|e| system_error(&e, name, None))
}
/// `os.replace`, and `os.rename`, which on Windows never writes over a file
pub fn os_rename(from: &Str, to: &Str, replace: bool) -> Res<()> {
    let fail = |e| system_error(&e, from, Some(to));
    let same = || std::fs::canonicalize(&**from).ok() == std::fs::canonicalize(&**to).ok();
    if cfg!(windows) && !replace && std::fs::symlink_metadata(&**to).is_ok() && std::fs::symlink_metadata(&**from).is_ok() && !same() {
        // ERROR_ALREADY_EXISTS
        return Err(fail(std::io::Error::from_raw_os_error(183)));
    }
    std::fs::rename(&**from, &**to).map_err(fail)
}
pub fn os_link(from: &Str, to: &Str) -> Res<()> {
    std::fs::hard_link(&**from, &**to).map_err(|e| system_error(&e, from, Some(to)))
}
pub fn os_makedirs(name: &Str, exist_ok: bool) -> Res<()> {
    let folder = StdPath::new(&**name);
    let (mut up, mut last) = (os_dirname(name), os_basename(name));
    if up.len() < name.len() && last.is_empty() {
        (up, last) = (os_dirname(&up), os_basename(&up));
    }
    if !up.is_empty() && up.len() < name.len() && !StdPath::new(&*up).exists() {
        match os_makedirs(&up, exist_ok) {
            Err(e) if !e.is("FileExistsError") => return Err(e),
            _ if &*last == "." => return Ok(()),
            _ => {}
        }
    }
    match std::fs::create_dir(folder) {
        Err(_) if exist_ok && folder.is_dir() => Ok(()),
        made => made.map_err(|e| system_error(&e, name, None)),
    }
}
pub fn os_listdir(name: &Str) -> Res<List<Str>> {
    // in the order the system gives them, as in Python
    let found = std::fs::read_dir(&**name).map_err(|e| system_error(&e, name, None))?.flatten();
    Ok(List::collect(found.map(|entry| Str::from(entry.file_name().to_string_lossy().into_owned()))))
}
pub fn os_getcwd() -> Str {
    std::env::current_dir().map_or(s("."), |p| Str::from(p.to_string_lossy().into_owned()))
}
pub fn os_getenv(name: &Str) -> Option<Str> {
    // such a name cannot be there
    let asked = !name.is_empty() && !name.contains(['=', '\0']);
    std::env::var_os(&**name).filter(|_| asked).map(|v| Str::from(v.to_string_lossy().into_owned()))
}
/// `os.environ`, as it is now
pub fn environ() -> Dict<Str, Str> {
    let text = |t: std::ffi::OsString| Str::from(t.to_string_lossy().into_owned());
    // Windows also keeps each drive's folder there, under names like `=C:`
    let shown = std::env::vars_os().map(|(k, v)| (text(k), text(v))).filter(|(k, _)| !k.starts_with('='));
    Dict::collect(shown.map(|(k, v)| (if cfg!(windows) { Str::from(k.to_uppercase()) } else { k }, v)))
}
pub fn environ_at(name: &Str) -> Res<Str> {
    os_getenv(name).ok_or_else(|| Exc::with_args("KeyError", vec![name.to_value()]))
}
pub fn environ_set(name: &Str, value: &Str) -> Res<()> {
    if name.is_empty() || name.contains('=') {
        return Err(Exc::new("ValueError", "illegal environment variable name"));
    }
    if name.contains('\0') || value.contains('\0') {
        return Err(Exc::new("ValueError", "embedded null character"));
    }
    std::env::set_var(&**name, &**value);
    Ok(())
}
pub fn environ_take(name: &Str) -> Option<Str> {
    let old = os_getenv(name);
    if old.is_some() {
        std::env::remove_var(&**name);
    }
    old
}
pub fn environ_pop(name: &Str) -> Res<Str> {
    environ_take(name).ok_or_else(|| Exc::with_args("KeyError", vec![name.to_value()]))
}
pub fn environ_default(name: &Str, value: &Str) -> Res<Str> {
    if let Some(old) = os_getenv(name) {
        return Ok(old);
    }
    environ_set(name, value)?;
    Ok(value.clone())
}
/// The user's folder, as `os.path.expanduser("~")` finds it
fn home() -> Option<Str> {
    let var = |name: &str| os_getenv(&Str::from(name));
    if cfg!(windows) {
        return var("USERPROFILE").or_else(|| Some(os_join(&[var("HOMEDRIVE").unwrap_or(s("")), var("HOMEPATH")?])));
    }
    var("HOME")
}
pub fn os_expanduser(name: &Str) -> Str {
    let Some(rest) = name.strip_prefix('~') else { return name.clone() };
    let own = rest.is_empty() || rest.starts_with('/') || cfg!(windows) && rest.starts_with('\\');
    match home().filter(|_| own) {
        Some(home) if cfg!(windows) => Str::from(format!("{home}{rest}")),
        Some(home) => {
            let whole = format!("{}{rest}", home.trim_end_matches('/'));
            Str::from(if whole.is_empty() { "/".to_string() } else { whole })
        }
        None => name.clone(),
    }
}
/// `__file__` of a module, which is found from where the program is
pub fn module_file(name: &str) -> Str {
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(StdPath::to_path_buf)).unwrap_or_default();
    Str::from(name.split('/').fold(folder, |p, part| p.join(part)).to_string_lossy().into_owned())
}
/// `__file__`: the program itself
pub fn program_file() -> Str {
    std::env::current_exe().map_or(s(""), |p| Str::from(p.to_string_lossy().into_owned()))
}
