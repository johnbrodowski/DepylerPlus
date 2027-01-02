// What a program asks about the computer and the Python on it, and `mimetypes`
use super::*;
use std::collections::HashMap;
use std::path::Path as StdPath;

/// `sys.executable`. A converted program runs without Python, so this is the
/// Python that the command line would start, or nothing where there is none
pub fn executable() -> Str {
    let names: &[&str] = if cfg!(windows) { &["python.exe"] } else { &["python3", "python"] };
    let places = std::env::var_os("PATH").unwrap_or_default();
    for name in names {
        for place in std::env::split_paths(&places) {
            let full = place.join(name);
            // the one Windows puts there itself only opens its shop
            let shop = cfg!(windows) && place.ends_with("Microsoft\\WindowsApps");
            if place.is_absolute() && !shop && full.is_file() {
                return Str::from(full.to_string_lossy().into_owned());
            }
        }
    }
    s("")
}

/// `platform.machine()`
pub fn machine() -> Str {
    s(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "AMD64",
        ("windows", "aarch64") => "ARM64",
        ("macos", "aarch64") => "arm64",
        (_, "x86") => "i686",
        (_, other) => other,
    })
}

/// `os.access`
#[cfg(unix)]
pub fn access(name: &Str, mode: i64) -> bool {
    extern "C" {
        fn access(name: *const std::ffi::c_char, mode: i32) -> i32;
    }
    std::ffi::CString::new(name.as_bytes()).is_ok_and(|name| unsafe { access(name.as_ptr(), mode as i32) } == 0)
}
#[cfg(not(unix))]
pub fn access(name: &Str, mode: i64) -> bool {
    std::fs::metadata(&**name).is_ok_and(|m| mode & 2 == 0 || m.is_dir() || !m.permissions().readonly())
}

/// `os.chdir`
pub fn chdir(name: &Str) -> Res<()> {
    std::env::set_current_dir(&**name).map_err(|e| files::system_error(&e, name, None))
}

/// `os.execv` and `os.execve`: another program in place of this one
#[cfg(unix)]
pub fn exec(name: &Str, args: List<Str>, env: Option<Dict<Str, Str>>) -> Res<()> {
    use std::os::unix::process::CommandExt;
    let args: Vec<Str> = args.iter().collect();
    let Some((first, rest)) = args.split_first() else {
        return Err(Exc::new("ValueError", "execv() arg 2 must not be empty"));
    };
    // looked up as a file, never in PATH
    let file = if name.contains('/') { name.to_string() } else { format!("./{name}") };
    let mut command = std::process::Command::new(file);
    command.arg0(&**first).args(rest.iter().map(|a| a.to_string()));
    if let Some(env) = env {
        command.env_clear().envs(env.items().map(|(k, v)| (k.to_string(), v.to_string())));
    }
    Err(files::system_error(&command.exec(), name, None))
}
#[cfg(not(unix))]
pub fn exec(_: &Str, _: List<Str>, _: Option<Dict<Str, Str>>) -> Res<()> {
    cannot("os.execv on this system")
}

const TYPES: &[(&str, &str)] = &[
    (".js", "text/javascript"), (".mjs", "text/javascript"), (".json", "application/json"),
    (".webmanifest", "application/manifest+json"), (".doc", "application/msword"), (".dot", "application/msword"),
    (".wiz", "application/msword"), (".nq", "application/n-quads"), (".nt", "application/n-triples"),
    (".bin", "application/octet-stream"), (".a", "application/octet-stream"), (".dll", "application/octet-stream"),
    (".exe", "application/octet-stream"), (".o", "application/octet-stream"), (".obj", "application/octet-stream"),
    (".so", "application/octet-stream"), (".oda", "application/oda"), (".pdf", "application/pdf"),
    (".p7c", "application/pkcs7-mime"), (".ps", "application/postscript"), (".ai", "application/postscript"),
    (".eps", "application/postscript"), (".trig", "application/trig"), (".m3u", "application/vnd.apple.mpegurl"),
    (".m3u8", "application/vnd.apple.mpegurl"), (".xls", "application/vnd.ms-excel"), (".xlb", "application/vnd.ms-excel"),
    (".ppt", "application/vnd.ms-powerpoint"), (".pot", "application/vnd.ms-powerpoint"),
    (".ppa", "application/vnd.ms-powerpoint"), (".pps", "application/vnd.ms-powerpoint"),
    (".pwz", "application/vnd.ms-powerpoint"), (".wasm", "application/wasm"), (".bcpio", "application/x-bcpio"),
    (".cpio", "application/x-cpio"), (".csh", "application/x-csh"), (".dvi", "application/x-dvi"),
    (".gtar", "application/x-gtar"), (".hdf", "application/x-hdf"), (".h5", "application/x-hdf5"),
    (".latex", "application/x-latex"), (".mif", "application/x-mif"), (".cdf", "application/x-netcdf"),
    (".nc", "application/x-netcdf"), (".p12", "application/x-pkcs12"), (".pfx", "application/x-pkcs12"),
    (".ram", "application/x-pn-realaudio"), (".pyc", "application/x-python-code"), (".pyo", "application/x-python-code"),
    (".sh", "application/x-sh"), (".shar", "application/x-shar"), (".swf", "application/x-shockwave-flash"),
    (".sv4cpio", "application/x-sv4cpio"), (".sv4crc", "application/x-sv4crc"), (".tar", "application/x-tar"),
    (".tcl", "application/x-tcl"), (".tex", "application/x-tex"), (".texi", "application/x-texinfo"),
    (".texinfo", "application/x-texinfo"), (".roff", "application/x-troff"), (".t", "application/x-troff"),
    (".tr", "application/x-troff"), (".man", "application/x-troff-man"), (".me", "application/x-troff-me"),
    (".ms", "application/x-troff-ms"), (".ustar", "application/x-ustar"), (".src", "application/x-wais-source"),
    (".xsl", "application/xml"), (".rdf", "application/xml"), (".wsdl", "application/xml"), (".xpdl", "application/xml"),
    (".zip", "application/zip"), (".3gp", "audio/3gpp"), (".3gpp", "audio/3gpp"), (".3g2", "audio/3gpp2"),
    (".3gpp2", "audio/3gpp2"), (".aac", "audio/aac"), (".adts", "audio/aac"), (".loas", "audio/aac"), (".ass", "audio/aac"),
    (".au", "audio/basic"), (".snd", "audio/basic"), (".mp3", "audio/mpeg"), (".mp2", "audio/mpeg"), (".opus", "audio/opus"),
    (".aif", "audio/x-aiff"), (".aifc", "audio/x-aiff"), (".aiff", "audio/x-aiff"), (".ra", "audio/x-pn-realaudio"),
    (".wav", "audio/x-wav"), (".avif", "image/avif"), (".bmp", "image/bmp"), (".gif", "image/gif"), (".ief", "image/ief"),
    (".jpg", "image/jpeg"), (".jpe", "image/jpeg"), (".jpeg", "image/jpeg"), (".heic", "image/heic"), (".heif", "image/heif"),
    (".png", "image/png"), (".svg", "image/svg+xml"), (".tiff", "image/tiff"), (".tif", "image/tiff"),
    (".ico", "image/vnd.microsoft.icon"), (".ras", "image/x-cmu-raster"), (".pnm", "image/x-portable-anymap"),
    (".pbm", "image/x-portable-bitmap"), (".pgm", "image/x-portable-graymap"), (".ppm", "image/x-portable-pixmap"),
    (".rgb", "image/x-rgb"), (".xbm", "image/x-xbitmap"), (".xpm", "image/x-xpixmap"), (".xwd", "image/x-xwindowdump"),
    (".eml", "message/rfc822"), (".mht", "message/rfc822"), (".mhtml", "message/rfc822"), (".nws", "message/rfc822"),
    (".css", "text/css"), (".csv", "text/csv"), (".html", "text/html"), (".htm", "text/html"), (".md", "text/markdown"),
    (".markdown", "text/markdown"), (".n3", "text/n3"), (".txt", "text/plain"), (".bat", "text/plain"), (".c", "text/plain"),
    (".h", "text/plain"), (".ksh", "text/plain"), (".pl", "text/plain"), (".srt", "text/plain"), (".rtx", "text/richtext"),
    (".tsv", "text/tab-separated-values"), (".vtt", "text/vtt"), (".py", "text/x-python"), (".rst", "text/x-rst"),
    (".etx", "text/x-setext"), (".sgm", "text/x-sgml"), (".sgml", "text/x-sgml"), (".vcf", "text/x-vcard"), (".xml", "text/xml"),
    (".mp4", "video/mp4"), (".mpeg", "video/mpeg"), (".m1v", "video/mpeg"), (".mpa", "video/mpeg"), (".mpe", "video/mpeg"),
    (".mpg", "video/mpeg"), (".mov", "video/quicktime"), (".qt", "video/quicktime"), (".webm", "video/webm"),
    (".avi", "video/x-msvideo"), (".movie", "video/x-sgi-movie"),
];
const COMMON_TYPES: &[(&str, &str)] = &[
    (".rtf", "application/rtf"), (".midi", "audio/midi"), (".mid", "audio/midi"), (".jpg", "image/jpg"), (".pict", "image/pict"),
    (".pct", "image/pict"), (".pic", "image/pict"), (".webp", "image/webp"), (".xul", "text/xul"),
];
const ENCODINGS: &[(&str, &str)] = &[
    (".gz", "gzip"), (".Z", "compress"), (".bz2", "bzip2"), (".xz", "xz"), (".br", "br"),
];
const SUFFIXES: &[(&str, &str)] = &[
    (".svgz", ".svg.gz"), (".tgz", ".tar.gz"), (".taz", ".tar.gz"), (".tz", ".tar.gz"), (".tbz2", ".tar.bz2"),
    (".txz", ".tar.xz"),
];
/// Where systems other than Windows keep more of them
const LISTS: &[&str] = &[
    "/etc/mime.types",
    "/etc/httpd/mime.types",
    "/etc/httpd/conf/mime.types",
    "/etc/apache/mime.types",
    "/etc/apache2/mime.types",
    "/usr/local/etc/httpd/conf/mime.types",
    "/usr/local/lib/netscape/mime.types",
    "/usr/local/etc/httpd/conf/mime.types",
    "/usr/local/etc/mime.types",
];

/// The types by file ending: Python's own, and over them the computer's
fn types() -> HashMap<String, String> {
    let mut all: HashMap<String, String> = TYPES.iter().map(|(end, kind)| (end.to_string(), kind.to_string())).collect();
    #[cfg(windows)]
    registry::read(&mut all);
    for text in LISTS.iter().filter_map(|name| std::fs::read_to_string(name).ok()) {
        for line in text.lines() {
            let mut words = line.split_whitespace().take_while(|w| !w.starts_with('#'));
            let Some(kind) = words.next() else { continue };
            all.extend(words.map(|end| (format!(".{end}"), kind.to_string())));
        }
    }
    all
}

/// The endings Windows itself knows a type for
#[cfg(windows)]
mod registry {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegEnumKeyExW(key: isize, index: u32, name: *mut u16, size: *mut u32, _: usize, _: usize, _: usize, _: usize) -> i32;
        fn RegGetValueW(key: isize, sub: *const u16, name: *const u16, flags: u32, kind: usize, data: *mut u16, size: *mut u32) -> i32;
    }
    /// HKEY_CLASSES_ROOT
    const CLASSES: isize = 0x8000_0000_u32 as i32 as isize;

    pub fn read(all: &mut std::collections::HashMap<String, String>) {
        let wanted: Vec<u16> = "Content Type\0".encode_utf16().collect();
        for index in 0.. {
            let (mut name, mut size) = ([0u16; 256], 256u32);
            if unsafe { RegEnumKeyExW(CLASSES, index, name.as_mut_ptr(), &mut size, 0, 0, 0, 0) } != 0 {
                return;
            }
            if name[0] != u16::from(b'.') {
                continue;
            }
            let (mut data, mut bytes) = ([0u16; 512], 1024u32);
            // only plain text, as it stands there
            let found = unsafe { RegGetValueW(CLASSES, name.as_ptr(), wanted.as_ptr(), 0x1000_0002, 0, data.as_mut_ptr(), &mut bytes) };
            let kind = String::from_utf16_lossy(data.split(|c| *c == 0).next().unwrap_or(&[]));
            if found == 0 && !kind.is_empty() {
                all.insert(String::from_utf16_lossy(&name[..size as usize]), kind);
            }
        }
    }
}

/// `posixpath.splitext`
fn split(name: &str) -> (String, String) {
    let base = name.rfind('/').map_or(0, |i| i + 1);
    let start = name.len() - name[base..].trim_start_matches('.').len();
    let cut = name[start..].rfind('.').map_or(name.len(), |i| start + i);
    (name[..cut].to_string(), name[cut..].to_string())
}

/// The path of a URL with a scheme, which one letter is not: that is a drive
fn path_of(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once(':')?;
    let fine = scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    if !fine || scheme.len() < 2 {
        return None;
    }
    let scheme = scheme.to_lowercase();
    let rest = match rest.strip_prefix("//") {
        Some(rest) => &rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..],
        None => rest,
    };
    let rest = rest.split('#').next().unwrap_or("");
    let rest = rest.split('?').next().unwrap_or("");
    // only these have `;parameters`, after the last slash
    let with = ["ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtspu", "rtsps", "sip", "sips", "mms", "sftp", "tel"];
    let last = rest.rfind('/').unwrap_or(0);
    let end = rest[last..].find(';').filter(|_| with.contains(&scheme.as_str())).map_or(rest.len(), |i| last + i);
    Some((scheme, rest[..end].to_string()))
}

/// `mimetypes.guess_type`
pub fn guess_type(name: &str, strict: bool) -> (Option<Str>, Option<Str>) {
    thread_local!(static KNOWN: HashMap<String, String> = types());
    let look = |table: &[(&str, &str)], end: &str| table.iter().find(|(k, _)| *k == end).map(|(_, v)| v.to_string());
    let name = match path_of(name) {
        Some((scheme, path)) if scheme == "data" => {
            let Some((head, _)) = path.split_once(',') else { return (None, None) };
            let kind = head.split(';').next().unwrap_or("");
            return (Some(Str::from(if kind.contains('=') || !kind.contains('/') { "text/plain" } else { kind })), None);
        }
        Some((_, path)) => path,
        None if cfg!(windows) && name.as_bytes().get(1) == Some(&b':') => name[2..].to_string(),
        None => name.to_string(),
    };
    let (mut base, mut end) = split(&name);
    while let Some(longer) = look(SUFFIXES, &end.to_lowercase()) {
        (base, end) = split(&format!("{base}{longer}"));
    }
    let packed = look(ENCODINGS, &end);
    if packed.is_some() {
        end = split(&base).1;
    }
    let end = end.to_lowercase();
    let known = KNOWN.with(|all| all.get(&end).cloned());
    let kind = known.or_else(|| look(COMMON_TYPES, &end).filter(|_| !strict));
    (kind.map(Str::from), packed.map(Str::from))
}

#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {
    /// RtlGenRandom, which the system offers under this name
    #[link_name = "SystemFunction036"]
    fn fill_by_chance(into: *mut u8, size: u32) -> u8;
}
#[cfg(windows)]
fn by_chance(into: &mut [u8]) -> bool {
    // SAFETY: each piece is writable for as many bytes as the call is told
    into.chunks_mut(1 << 20).all(|piece| unsafe { fill_by_chance(piece.as_mut_ptr(), piece.len() as u32) } != 0)
}
#[cfg(not(windows))]
fn by_chance(into: &mut [u8]) -> bool {
    std::fs::File::open("/dev/urandom").and_then(|mut source| std::io::Read::read_exact(&mut source, into)).is_ok()
}

/// `os.urandom`
pub fn urandom(count: i64) -> Res<Bytes> {
    let Ok(count) = usize::try_from(count) else { return Err(Exc::new("ValueError", "negative argument not allowed")) };
    let mut data = vec![0; count];
    if !by_chance(&mut data) {
        return Err(Exc::new("NotImplementedError", "the system has no source of random bytes"));
    }
    Ok(Bytes::from(data))
}
