// Folders as a whole, patterns for names, and where programs are
use super::*;
use std::path::{Component, Path as StdPath, PathBuf};

/// `shutil.which`
pub fn which(name: &str) -> Option<Str> {
    let cut = name.rfind(std::path::is_separator).map_or(0, |i| i + 1);
    let var = |key: &str| std::env::var(key).ok();
    let (head, name) = (files::os_dirname(&Str::from(name)), &name[cut..]);
    let mut places = if !head.is_empty() {
        vec![head.to_string()]
    } else {
        let path = var("PATH").unwrap_or_else(|| if cfg!(windows) { ".;C:\\bin" } else { "/bin:/usr/bin" }.to_string());
        if path.is_empty() {
            return None;
        }
        path.split(if cfg!(windows) { ';' } else { ':' }).map(String::from).collect()
    };
    let mut names = vec![name.to_string()];
    if cfg!(windows) {
        if head.is_empty() && var("NoDefaultCurrentDirectoryInExePath").is_none() {
            places.insert(0, ".".to_string());
        }
        let ends = var("PATHEXT").filter(|t| !t.is_empty()).unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC".to_string());
        let ends: Vec<&str> = ends.split(';').filter(|e| !e.is_empty()).map(|e| e.trim_end_matches('.')).collect();
        let upper = name.to_uppercase();
        if !ends.iter().any(|e| upper.ends_with(&e.to_uppercase())) {
            names.clear();
        }
        names.extend(ends.iter().map(|e| format!("{name}{e}")));
    }
    let mut seen = Vec::new();
    for place in places {
        let plain = normal(&place);
        if seen.contains(&plain) {
            continue;
        }
        seen.push(plain);
        for name in &names {
            let full = files::os_join(&[Str::from(place.as_str()), Str::from(name.as_str())]);
            if runs(StdPath::new(&*full)) {
                return Some(full);
            }
        }
    }
    None
}

#[cfg(unix)]
fn runs(file: &StdPath) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.metadata().is_ok_and(|m| !m.is_dir() && m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn runs(file: &StdPath) -> bool {
    file.metadata().is_ok_and(|m| !m.is_dir())
}

/// `os.path.normcase`
fn normal(name: &str) -> String {
    if cfg!(windows) { name.replace('/', "\\").to_lowercase() } else { name.to_string() }
}

/// `shutil.rmtree`
pub fn rmtree(name: &Str, ignore_errors: bool) -> Res<()> {
    let path = StdPath::new(&**name);
    let done = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() => Err(Exc::new("OSError", "Cannot call rmtree on a symbolic link")),
        Ok(_) => std::fs::remove_dir_all(path).map_err(|e| files::system_error(&e, name, None)),
        Err(e) => Err(files::system_error(&e, name, None)),
    };
    if ignore_errors { Ok(()) } else { done }
}

/// `tempfile.TemporaryDirectory`: gone with the last that holds it
#[derive(Clone)]
pub struct TempFolder(Rc<Folder>);
struct Folder(Str);

impl Drop for Folder {
    fn drop(&mut self) {
        if StdPath::new(&*self.0).exists() {
            must(rmtree(&self.0, false));
        }
    }
}

/// `tempfile.mkdtemp`
pub fn mkdtemp(suffix: Option<Str>, prefix: Option<Str>, dir: Option<Str>) -> Res<Str> {
    use std::hash::{BuildHasher, Hasher};
    let (suffix, prefix) = (suffix.unwrap_or_else(|| s("")), prefix.unwrap_or_else(|| s("tmp")));
    let dir = dir.unwrap_or_else(files::tempfile_gettempdir);
    loop {
        let mut n = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let letters: String = std::iter::repeat_with(|| {
            let letter = b"abcdefghijklmnopqrstuvwxyz0123456789_"[(n % 37) as usize];
            n /= 37;
            char::from(letter)
        }).take(8).collect();
        let name = files::os_join(&[dir.clone(), Str::from(format!("{prefix}{letters}{suffix}"))]);
        match std::fs::create_dir(&*name) {
            Ok(()) => return Ok(files::os_abspath(&name)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(files::system_error(&e, &name, None)),
        }
    }
}

impl TempFolder {
    pub fn new(suffix: Option<Str>, prefix: Option<Str>, dir: Option<Str>) -> Res<TempFolder> {
        Ok(TempFolder(Rc::new(Folder(mkdtemp(suffix, prefix, dir)?))))
    }
    pub fn name(&self) -> Str {
        self.0 .0.clone()
    }
    pub fn cleanup(&self) -> Res<()> {
        if StdPath::new(&*self.0 .0).exists() { rmtree(&self.0 .0, false) } else { Ok(()) }
    }
}

/// Removes the folder however the block of a `with` is left
pub struct Cleaner(pub TempFolder);
impl Drop for Cleaner {
    fn drop(&mut self) {
        must(self.0.cleanup());
    }
}

impl Object for TempFolder {
    fn class_name(&self) -> &'static str {
        "TemporaryDirectory"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["TemporaryDirectory"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<TemporaryDirectory {}>", str_repr(&self.0 .0))
    }
}

/// Whether a name fits a pattern with `*`, `?` and `[...]`
fn fits(name: &[char], pattern: &[char]) -> bool {
    let Some((first, rest)) = pattern.split_first() else { return name.is_empty() };
    match first {
        '*' => (0..=name.len()).any(|i| fits(&name[i..], rest)),
        '?' => !name.is_empty() && fits(&name[1..], rest),
        '[' => {
            let from = usize::from(rest.first() == Some(&'!'));
            // a `]` that comes first is one of the characters
            let Some(end) = (from + 1..rest.len()).find(|i| rest[*i] == ']') else {
                return name.first() == Some(&'[') && fits(&name[1..], rest);
            };
            let Some(c) = name.first() else { return false };
            let (mut i, mut hit) = (from, false);
            while i < end {
                if i + 2 < end && rest[i + 1] == '-' {
                    hit |= (rest[i]..=rest[i + 2]).contains(c);
                    i += 3;
                } else {
                    hit |= rest[i] == *c;
                    i += 1;
                }
            }
            hit != (from == 1) && fits(&name[1..], &rest[end + 1..])
        }
        c => name.first() == Some(c) && fits(&name[1..], rest),
    }
}

pub fn fnmatch(name: &str, pattern: &str) -> bool {
    fnmatchcase(&normal(name), &normal(pattern))
}
pub fn fnmatchcase(name: &str, pattern: &str) -> bool {
    let letters = |t: &str| t.chars().collect::<Vec<char>>();
    fits(&letters(name), &letters(pattern))
}
pub fn filter(names: impl Iterator<Item = Str>, pattern: &str) -> List<Str> {
    List::collect(names.filter(|n| fnmatch(n, pattern)))
}

/// What is in a folder, in the order the system gives it
fn inside(folder: &StdPath) -> Vec<std::fs::DirEntry> {
    std::fs::read_dir(folder).map_or(Vec::new(), |list| list.flatten().collect())
}

fn all_folders(from: &StdPath, out: &mut Vec<PathBuf>) {
    let found: Vec<PathBuf> = inside(from).iter().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| from.join(e.file_name())).collect();
    for folder in found.iter() {
        out.push(folder.clone());
    }
    for folder in found.iter() {
        all_folders(folder, out);
    }
}

fn select(from: &StdPath, parts: &[String], out: &mut Vec<PathBuf>) {
    let Some((part, rest)) = parts.split_first() else { return out.push(from.to_path_buf()) };
    match part.as_str() {
        "" => out.push(from.to_path_buf()),
        "**" => {
            let skip = rest.iter().take_while(|p| *p == "**").count();
            let mut starts = vec![from.to_path_buf()];
            all_folders(from, &mut starts);
            starts.iter().for_each(|f| select(f, &rest[skip..], out));
        }
        ".." => select(&from.join(".."), rest, out),
        _ => {
            for entry in inside(from) {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = from.join(&name);
                if (rest.is_empty() || path.is_dir()) && fnmatch(&name, part) {
                    select(&path, rest, out);
                }
            }
        }
    }
}

/// `Path.glob` and, with `deep`, `Path.rglob`
pub fn glob(folder: &files::Path, pattern: &str, deep: bool) -> Res<List<files::Path>> {
    if pattern.is_empty() && !deep {
        return Err(Exc::new("ValueError", "Unacceptable pattern: ''"));
    }
    let mut parts: Vec<String> = Vec::new();
    for c in StdPath::new(pattern).components() {
        match c {
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            Component::ParentDir => parts.push("..".to_string()),
            Component::CurDir => {}
            _ => return Err(Exc::new("NotImplementedError", "Non-relative patterns are unsupported")),
        }
    }
    if pattern.ends_with(std::path::is_separator) {
        parts.push(String::new());
    }
    if parts.is_empty() && !deep {
        return Err(Exc::new("IndexError", "tuple index out of range"));
    }
    if parts.iter().any(|p| p != "**" && p.contains("**")) {
        return Err(Exc::new("ValueError", "Invalid pattern: '**' can only be an entire path component"));
    }
    if deep {
        parts.insert(0, "**".to_string());
    }
    let mut out = Vec::new();
    if folder.is_dir() {
        let here = folder.text();
        select(StdPath::new(if here == "." { "" } else { &here }), &parts, &mut out);
    }
    let twice = parts.windows(2).filter(|w| w[0] == "**" && w[1] != "**").count() + usize::from(parts.last().is_some_and(|p| p == "**")) > 1;
    if twice {
        let mut seen = std::collections::HashSet::new();
        out.retain(|p| seen.insert(normal(&p.to_string_lossy())));
    }
    Ok(List::collect(out.into_iter().map(files::path)))
}

/// `pathlib.PurePosixPath`: a path with `/` on any system
#[derive(Clone, PartialEq)]
pub struct PosixPath {
    root: &'static str,
    parts: Vec<String>,
}

impl PosixPath {
    pub fn new(text: &str) -> PosixPath {
        let root = match text.len() - text.trim_start_matches('/').len() {
            0 => "",
            2 => "//",
            _ => "/",
        };
        PosixPath { root, parts: text.split('/').filter(|p| !p.is_empty() && *p != ".").map(String::from).collect() }
    }
    pub fn text(&self) -> String {
        if self.root.is_empty() && self.parts.is_empty() { ".".to_string() } else { format!("{}{}", self.root, self.parts.join("/")) }
    }
    pub fn as_posix(&self) -> Str {
        Str::from(self.text())
    }
    pub fn is_absolute(&self) -> bool {
        !self.root.is_empty()
    }
    pub fn parts(&self) -> Tup<Str> {
        let root = Some(self.root).filter(|r| !r.is_empty()).map(Str::from);
        Tup::new(root.into_iter().chain(self.parts.iter().map(|p| Str::from(p.as_str()))).collect())
    }
    pub fn name(&self) -> Str {
        self.parts.last().map_or(s(""), |p| Str::from(p.as_str()))
    }
    pub fn suffix(&self) -> Str {
        let name = self.name();
        name.rfind('.').filter(|i| *i > 0 && *i < name.len() - 1).map_or(s(""), |i| Str::from(&name[i..]))
    }
    pub fn stem(&self) -> Str {
        let name = self.name();
        Str::from(&name[..name.len() - self.suffix().len()])
    }
    pub fn parent(&self) -> PosixPath {
        PosixPath { root: self.root, parts: self.parts[..self.parts.len().saturating_sub(1)].to_vec() }
    }
    pub fn join(&self, other: &str) -> PosixPath {
        if other.starts_with('/') { PosixPath::new(other) } else { PosixPath::new(&format!("{}/{other}", self.text())) }
    }
}

impl Object for PosixPath {
    fn class_name(&self) -> &'static str {
        "PurePosixPath"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["PurePosixPath", "PurePath"]
    }
    fn address(&self) -> usize {
        self as *const PosixPath as usize
    }
    fn obj_repr(&self) -> String {
        format!("PurePosixPath({})", str_repr(&self.text()))
    }
    fn obj_str(&self) -> String {
        self.text()
    }
    fn obj_eq(&self, other: &PosixPath) -> bool {
        self == other
    }
    fn obj_hash(&self) -> u64 {
        self.as_posix().py_hash()
    }
    fn obj_cmp(&self, other: &PosixPath) -> Res<std::cmp::Ordering> {
        Ok((self.root, &self.parts).cmp(&(other.root, &other.parts)))
    }
}
