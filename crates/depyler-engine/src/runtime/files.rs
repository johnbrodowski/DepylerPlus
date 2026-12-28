// Files, paths and the `os` calls that go with them
use super::*;
use std::io::Write;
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
        // ERROR_INVALID_NAME
        _ if err.raw_os_error() == Some(123) => ("OSError", 22, "Invalid argument".to_string()),
        _ => {
            let code = err.raw_os_error().unwrap_or(0);
            return Exc::unnumbered(&format!("[Errno {code}] {err}: {}", str_repr(name)), name);
        }
    };
    named(class, code, &text, name)
}

fn named(class: &'static str, code: i32, text: &str, name: &str) -> Exc {
    let text = Value::Str(Str::from(text));
    Exc::with_args(class, vec![Value::Int(code.into()), text, Value::Str(Str::from(name))])
}

enum Mode {
    Read { data: Vec<u8>, at: usize },
    Write(std::io::BufWriter<std::fs::File>),
    Out,
    Err,
    Closed,
}

struct FileObj {
    mode: Mode,
    /// Write "\n" as the platform's line ending
    native_lines: bool,
    /// Opened with `b`, so it holds bytes rather than text
    binary: bool,
}

/// An open file, or standard output or error
#[derive(Clone)]
pub struct File(Rc<RefCell<FileObj>>);

pub fn stdout() -> File {
    File(Rc::new(RefCell::new(FileObj { mode: Mode::Out, native_lines: false, binary: false })))
}
pub fn stderr() -> File {
    File(Rc::new(RefCell::new(FileObj { mode: Mode::Err, native_lines: false, binary: false })))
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
    let mut options = std::fs::OpenOptions::new();
    let opened = match mode.chars().find(|c| "rwax".contains(*c)).unwrap_or('r') {
        'r' => {
            if path.is_dir() {
                return Err(named("PermissionError", 13, "Permission denied", &shown));
            }
            let mut data = std::fs::read(path).map_err(fail)?;
            if !binary {
                let text = match errors {
                    "replace" => String::from_utf8_lossy(&data).into_owned(),
                    "ignore" => data.utf8_chunks().map(|chunk| chunk.valid()).collect(),
                    _ => String::from_utf8(data)
                        .map_err(|_| Exc::new("UnicodeDecodeError", "'utf-8' codec can't decode the file"))?,
                };
                data = if newline.is_none() { text.replace("\r\n", "\n").replace('\r', "\n") } else { text }.into_bytes();
            }
            Mode::Read { data, at: 0 }
        }
        'a' => Mode::Write(std::io::BufWriter::new(options.append(true).create(true).open(path).map_err(fail)?)),
        'x' => Mode::Write(std::io::BufWriter::new(options.write(true).create_new(true).open(path).map_err(fail)?)),
        _ => Mode::Write(std::io::BufWriter::new(std::fs::File::create(path).map_err(fail)?)),
    };
    let native_lines = cfg!(windows) && !binary && newline.is_none();
    Ok(File(Rc::new(RefCell::new(FileObj { mode: opened, native_lines, binary }))))
}

/// `open` with a mode that is only known while running, so the program was
/// built for a file of text
pub fn open_text(name: impl AsRef<StdPath>, mode: &str, newline: Option<&str>) -> Res<File> {
    if mode.contains(['b', '+']) {
        cannot(&format!("the open() mode {mode:?} when it is not written out"));
    }
    open(name, mode, newline)
}

fn closed() -> Exc {
    Exc::new("ValueError", "I/O operation on closed file.")
}

impl File {
    pub fn write_bytes(&self, bytes: &[u8]) -> Res<()> {
        let mut obj = self.0.borrow_mut();
        let done = match &mut obj.mode {
            Mode::Write(file) => file.write_all(bytes),
            Mode::Out => std::io::stdout().write_all(bytes),
            Mode::Err => {
                flush();
                std::io::stderr().write_all(bytes)
            }
            Mode::Read { .. } => return Err(Exc::new("OSError", "not writable")),
            Mode::Closed => return Err(closed()),
        };
        done.map_err(|e| Exc::new("OSError", &e.to_string()))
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
    /// The unread bytes up to `end` of them
    pub fn read_bytes(&self, end: impl Fn(&[u8]) -> usize) -> Res<Vec<u8>> {
        let mut obj = self.0.borrow_mut();
        match &mut obj.mode {
            Mode::Read { data, at } => {
                let rest = &data[*at..];
                let part = rest[..end(rest).min(rest.len())].to_vec();
                *at += part.len();
                Ok(part)
            }
            Mode::Closed => Err(closed()),
            _ => Err(Exc::new("OSError", "not readable")),
        }
    }
    fn read_text(&self, end: impl Fn(&[u8]) -> usize) -> Res<Str> {
        Ok(Str::from(String::from_utf8_lossy(&self.read_bytes(end)?).into_owned()))
    }
    pub fn read(&self, count: Option<i64>) -> Res<Str> {
        let Some(count) = count.filter(|n| *n >= 0) else { return self.read_text(<[u8]>::len) };
        self.read_text(|rest| {
            let text = String::from_utf8_lossy(rest);
            text.char_indices().nth(count as usize).map_or(rest.len(), |(i, _)| i)
        })
    }
    pub fn readline(&self) -> Res<Str> {
        self.read_text(|rest| rest.iter().position(|b| *b == b'\n').map_or(rest.len(), |i| i + 1))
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
        let most = count.filter(|n| *n >= 0).map_or(usize::MAX, |n| n as usize);
        Ok(Bytes::from(self.read_bytes(|rest| rest.len().min(most))?))
    }
    pub fn readline_bytes(&self) -> Res<Bytes> {
        let line = |rest: &[u8]| rest.iter().position(|b| *b == b'\n').map_or(rest.len(), |i| i + 1);
        Ok(Bytes::from(self.read_bytes(line)?))
    }
    pub fn readlines_bytes(&self) -> Res<List<Bytes>> {
        let mut lines = Vec::new();
        loop {
            let line = self.readline_bytes()?;
            if line.is_empty() {
                return Ok(List::new(lines));
            }
            lines.push(line);
        }
    }
    pub fn flush(&self) -> Res<()> {
        if let Mode::Write(file) = &mut self.0.borrow_mut().mode {
            file.flush().map_err(|e| Exc::new("OSError", &e.to_string()))?;
        }
        Ok(())
    }
    pub fn close(&self) -> Res<()> {
        self.flush()?;
        self.0.borrow_mut().mode = Mode::Closed;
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
        "TextIOWrapper"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["TextIOWrapper"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    /// A method of a file whose type is only known at run time
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let binary = self.0.borrow().binary;
        let most = usize::from(matches!(name, "read" | "write" | "writelines"));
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
            "readlines" | "__iter__" if binary => self.readlines_bytes()?.into_value(),
            "readlines" | "__iter__" => self.readlines()?.into_value(),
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

/// Tidy a path the way `pathlib` does
pub fn path(text: impl AsRef<StdPath>) -> Path {
    // as `pathlib` does, leave out every "."
    let tidy: PathBuf = text.as_ref().components().filter(|c| *c != std::path::Component::CurDir).collect();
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
        |e| os_error(&e, &self.text())
    }
    pub fn join(&self, part: impl AsRef<StdPath>) -> Path {
        path(self.0.join(part))
    }
    pub fn name(&self) -> Str {
        // `pathlib` calls a last part of ".." a name
        if self.0.ends_with("..") { s("..") } else { lossy(self.0.file_name()) }
    }
    pub fn stem(&self) -> Str {
        if self.0.ends_with("..") { s("..") } else { lossy(self.0.file_stem()) }
    }
    pub fn suffix(&self) -> Str {
        self.0.extension().map_or(s(""), |e| Str::from(format!(".{}", e.to_string_lossy())))
    }
    pub fn parent(&self) -> Path {
        self.0.parent().map_or(self.clone(), path)
    }
    pub fn with_suffix(&self, suffix: &str) -> Path {
        Path(self.0.with_extension(suffix.trim_start_matches('.')))
    }
    pub fn with_name(&self, name: &str) -> Path {
        Path(self.0.with_file_name(name))
    }
    pub fn exists(&self) -> bool {
        self.0.exists()
    }
    pub fn is_file(&self) -> bool {
        self.0.is_file()
    }
    pub fn is_dir(&self) -> bool {
        self.0.is_dir()
    }
    pub fn resolve(&self) -> Path {
        abspath(&self.0).map_or(self.clone(), path)
    }
    pub fn read_text(&self) -> Res<Str> {
        open(self, "r", None)?.read(None)
    }
    pub fn write_text(&self, text: &str) -> Res<i64> {
        let file = open(self, "w", None)?;
        let count = file.write(text)?;
        file.close()?;
        Ok(count)
    }
    pub fn mkdir(&self, parents: bool, exist_ok: bool) -> Res<()> {
        if exist_ok && self.is_dir() {
            return Ok(());
        }
        if parents { std::fs::create_dir_all(&self.0) } else { std::fs::create_dir(&self.0) }.map_err(self.fail())
    }
    pub fn unlink(&self, missing_ok: bool) -> Res<()> {
        if missing_ok && !self.exists() {
            return Ok(());
        }
        std::fs::remove_file(&self.0).map_err(self.fail())
    }
    pub fn iterdir(&self) -> Res<List<Path>> {
        let mut found: Vec<PathBuf> =
            std::fs::read_dir(&self.0).map_err(self.fail())?.flatten().map(|entry| entry.path()).collect();
        found.sort();
        Ok(List::new(found.into_iter().map(path).collect()))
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
        self.0 == other.0
    }
    fn obj_hash(&self) -> u64 {
        Str::from(self.text()).py_hash()
    }
    fn obj_cmp(&self, other: &Path) -> Res<std::cmp::Ordering> {
        Ok(self.0.cmp(&other.0))
    }
    /// An attribute of a path whose type is only known at run time
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "name" => self.name().to_value(),
            "stem" => self.stem().to_value(),
            "suffix" => self.suffix().to_value(),
            "parent" => self.parent().to_value(),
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
            "exists" | "is_file" | "is_dir" | "resolve" | "iterdir" => &[],
            "read_text" => &["encoding", "errors"],
            "write_text" => &["data", "encoding", "errors", "newline"],
            "mkdir" => &["mode", "parents", "exist_ok"],
            "unlink" => &["missing_ok"],
            "open" => &["mode", "buffering", "encoding", "errors", "newline"],
            "with_suffix" => &["suffix"],
            "with_name" => &["name"],
            "__truediv__" | "__rtruediv__" => &["other"],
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
            "is_file" => self.is_file().to_value(),
            "is_dir" => self.is_dir().to_value(),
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
            "with_suffix" => self.with_suffix(&Str::from_value(&need("suffix")?)?).to_value(),
            "with_name" => self.with_name(&Str::from_value(&need("name")?)?).to_value(),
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
    const PYTHONS: &str = " glob rglob rename replace match samefile with_stem relative_to is_relative_to \
        read_bytes write_bytes stat lstat touch suffixes parts parents as_posix as_uri absolute is_absolute \
        expanduser chmod rmdir is_symlink walk home cwd owner group symlink_to readlink anchor drive root ";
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
    std::fs::remove_file(&**name).map_err(|e| os_error(&e, name))
}
pub fn os_makedirs(name: &Str, exist_ok: bool) -> Res<()> {
    path(name).mkdir(true, exist_ok)
}
pub fn os_listdir(name: &Str) -> Res<List<Str>> {
    Ok(List::collect(path(name).iterdir()?.iter().map(|p| p.name())))
}
pub fn os_getcwd() -> Str {
    std::env::current_dir().map_or(s("."), |p| Str::from(p.to_string_lossy().into_owned()))
}
pub fn os_getenv(name: &Str) -> Option<Str> {
    std::env::var(&**name).ok().map(Str::from)
}
/// `__file__`: the program itself
pub fn program_file() -> Str {
    std::env::current_exe().map_or(s(""), |p| Str::from(p.to_string_lossy().into_owned()))
}
