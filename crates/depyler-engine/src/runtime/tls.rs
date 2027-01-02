// HTTPS: a connection kept secret by the security library the computer has.
// The certificate and the name in it are always checked; nothing turns that off
use super::*;
use std::ffi::c_void;
#[cfg(unix)]
use std::ffi::{c_char, c_int, c_long, c_ulong, CStr, CString};
#[cfg(windows)]
use std::io::Read;
use std::io::Write;
use std::net::TcpStream;
#[cfg(unix)]
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// `ssl.SSLError` and what is based on it
fn refused(class: &'static str, number: i64, name: &str, words: &str) -> Exc {
    let text = format!("[SSL: {name}] {words} (_ssl.c:1010)");
    Exc::with_args(class, vec![Value::Int(number), Value::Str(Str::from(text))])
}
fn bad_certificate(why: &str) -> Exc {
    refused("ssl.SSLCertVerificationError", 1, "CERTIFICATE_VERIFY_FAILED", &format!("certificate verify failed: {why}"))
}
fn ended_early() -> Exc {
    refused("ssl.SSLEOFError", 8, "UNEXPECTED_EOF_WHILE_READING", "EOF occurred in violation of protocol")
}
fn failed(error: &std::io::Error, late: &str) -> Exc {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    match error.raw_os_error() {
        _ if matches!(error.kind(), TimedOut | WouldBlock) => Exc::new("TimeoutError", late),
        Some(code) => net::failure(code),
        None => Exc::new("OSError", &error.to_string()),
    }
}
/// A limit holds for all of one step, however many pieces it comes in
#[derive(Clone, Copy)]
struct Until(Option<Instant>);
impl Until {
    fn new(limit: Option<Duration>) -> Until {
        Until(limit.and_then(|limit| Instant::now().checked_add(limit)))
    }
    fn left(self) -> std::io::Result<Option<Duration>> {
        let Some(end) = self.0 else { return Ok(None) };
        let left = end.saturating_duration_since(Instant::now());
        // Windows counts in thousandths, and takes none of them for no limit
        if left < Duration::from_millis(1) { Err(std::io::ErrorKind::TimedOut.into()) } else { Ok(Some(left)) }
    }
}
/// Send all of it before the time is over
pub fn send_all(mut stream: &TcpStream, mut data: &[u8], limit: Option<Duration>) -> std::io::Result<()> {
    let until = Until::new(limit);
    while !data.is_empty() {
        stream.set_write_timeout(until.left()?)?;
        match stream.write(data) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(count) => data = &data[count..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
/// Python refuses such a name before anything is sent
fn no_zero(host: &str) -> Res<()> {
    match host.contains('\0') {
        true => Err(Exc::new("TypeError", "argument must be encoded string without null bytes, not str")),
        false => Ok(()),
    }
}
const SHAKING: &str = "_ssl.c:993: The handshake operation timed out";
const READING: &str = "The read operation timed out";
const WRITING: &str = "The write operation timed out";

// --------------------------------------------------- Windows: Schannel ----

#[cfg(windows)]
#[derive(Clone, Copy)]
#[repr(C)]
struct Handle(usize, usize);

#[cfg(windows)]
#[derive(Clone, Copy)]
#[repr(C)]
struct Piece {
    size: u32,
    kind: u32,
    data: *mut c_void,
}

#[cfg(windows)]
#[repr(C)]
struct Pieces {
    version: u32,
    count: u32,
    all: *mut Piece,
}

#[cfg(windows)]
#[link(name = "secur32")]
extern "system" {
    fn AcquireCredentialsHandleW(
        who: *const u16, package: *const u16, usage: u32, logon: *const c_void, data: *const c_void, key: *const c_void,
        argument: *const c_void, made: *mut Handle, expiry: *mut i64,
    ) -> i32;
    fn FreeCredentialsHandle(held: *mut Handle) -> i32;
    fn InitializeSecurityContextW(
        credentials: *mut Handle, context: *mut Handle, target: *const u16, wanted: u32, reserved: u32, layout: u32,
        input: *mut Pieces, more: u32, made: *mut Handle, output: *mut Pieces, given: *mut u32, expiry: *mut i64,
    ) -> i32;
    fn DeleteSecurityContext(context: *mut Handle) -> i32;
    fn FreeContextBuffer(data: *mut c_void) -> i32;
    fn QueryContextAttributesW(context: *mut Handle, which: u32, into: *mut c_void) -> i32;
    fn EncryptMessage(context: *mut Handle, quality: u32, message: *mut Pieces, number: u32) -> i32;
    fn DecryptMessage(context: *mut Handle, message: *mut Pieces, number: u32, quality: *mut u32) -> i32;
}

/// How Windows is told what is wanted: TLS 1.2 or later, the certificate
/// checked, and none of the user's own certificates sent
#[cfg(windows)]
#[repr(C)]
struct Wanted {
    version: u32,
    format: u32,
    count: u32,
    certificates: *const c_void,
    roots: *const c_void,
    mappers: u32,
    mapping: *const c_void,
    lifespan: u32,
    flags: u32,
    parameters: u32,
    parameter: *const Protocols,
}
#[cfg(windows)]
#[repr(C)]
struct Protocols {
    names: u32,
    name: *const c_void,
    disabled: u32,
    ciphers: u32,
    cipher: *const c_void,
    flags: u32,
}
/// The same for versions of Windows that do not know `Wanted`
#[cfg(windows)]
#[repr(C)]
struct WantedBefore {
    version: u32,
    count: u32,
    certificates: *const c_void,
    roots: *const c_void,
    mappers: u32,
    mapping: *const c_void,
    algorithms: u32,
    algorithm: *const c_void,
    enabled: u32,
    weakest: u32,
    strongest: u32,
    lifespan: u32,
    flags: u32,
    format: u32,
}

#[cfg(windows)]
const DATA: u32 = 1;
#[cfg(windows)]
const TOKEN: u32 = 2;
#[cfg(windows)]
const EXTRA: u32 = 5;
#[cfg(windows)]
const EMPTY: Piece = Piece { size: 0, kind: 0, data: std::ptr::null_mut() };
#[cfg(windows)]
const NEED_MORE: i32 = 0x8009_0318u32 as i32;

#[cfg(windows)]
pub struct Secure {
    stream: TcpStream,
    limit: Option<Duration>,
    target: Vec<u16>,
    host: String,
    credentials: Handle,
    context: Option<Handle>,
    /// What arrived and is not opened yet
    sealed: Vec<u8>,
    /// What was opened and not taken yet
    open: Vec<u8>,
    at: usize,
    /// Bytes before, after and at most in each message sent
    sizes: [u32; 5],
    ended: bool,
}

#[cfg(windows)]
impl Drop for Secure {
    fn drop(&mut self) {
        // SAFETY: both were made by the calls in `new` and are let go of once
        unsafe {
            if let Some(mut context) = self.context.take() {
                DeleteSecurityContext(&mut context);
            }
            FreeCredentialsHandle(&mut self.credentials);
        }
    }
}

#[cfg(windows)]
fn credentials() -> Res<Handle> {
    const TLS_1_2_AND_1_3: u32 = 0x800 | 0x2000;
    // check by itself, use none of the user's certificates, no weak ciphers
    const FLAGS: u32 = 0x20 | 0x10 | 0x0040_0000;
    let null = std::ptr::null();
    let parameter = Protocols { names: 0, name: null, disabled: !TLS_1_2_AND_1_3, ciphers: 0, cipher: null, flags: 0 };
    let now = Wanted {
        version: 5, format: 0, count: 0, certificates: null, roots: null, mappers: 0, mapping: null, lifespan: 0, flags: FLAGS,
        parameters: 1, parameter: &parameter,
    };
    let before = WantedBefore {
        version: 4, count: 0, certificates: null, roots: null, mappers: 0, mapping: null, algorithms: 0, algorithm: null,
        enabled: 0x800, weakest: 0, strongest: 0, lifespan: 0, flags: FLAGS, format: 0,
    };
    let package: Vec<u16> = "Microsoft Unified Security Protocol Provider\0".encode_utf16().collect();
    let mut failed = 0;
    for wanted in [std::ptr::from_ref(&now).cast::<c_void>(), std::ptr::from_ref(&before).cast()] {
        let (mut made, mut expiry) = (Handle(0, 0), 0);
        // SAFETY: the name ends in a zero, and each structure is laid out as
        // `schannel.h` has it for the version it names; 2 is for a client
        failed = unsafe { AcquireCredentialsHandleW(null.cast(), package.as_ptr(), 2, null, wanted, null, null, &mut made, &mut expiry) };
        if failed == 0 {
            return Ok(made);
        }
    }
    cannot(&format!("https, as Windows refuses to start it (error 0x{failed:08X})"))
}

#[cfg(windows)]
impl Secure {
    pub fn new(stream: TcpStream, host: &str) -> Res<Secure> {
        no_zero(host)?;
        let mut made = Secure {
            limit: stream.read_timeout().ok().flatten(),
            stream,
            target: host.encode_utf16().chain([0]).collect(),
            host: host.to_string(),
            credentials: credentials()?,
            context: None,
            sealed: Vec::new(),
            open: Vec::new(),
            at: 0,
            sizes: [0; 5],
            ended: false,
        };
        made.shake(Until::new(made.limit))?;
        let Some(context) = &mut made.context else { return Err(ended_early()) };
        // SAFETY: the context is a finished one; 4 asks for five numbers
        let failed = unsafe { QueryContextAttributesW(context, 4, made.sizes.as_mut_ptr().cast()) };
        if failed != 0 || made.sizes[2] == 0 {
            return Err(made.explain(failed));
        }
        Ok(made)
    }
    /// What a number from Windows means, in OpenSSL's words where it has some
    fn explain(&self, code: i32) -> Exc {
        match code as u32 {
            0x8009_0325 | 0x800B_0109 | 0x800B_010A => bad_certificate("unable to get local issuer certificate"),
            0x8009_0322 | 0x800B_010F => {
                let what = if self.host.parse::<std::net::IpAddr>().is_ok() { "IP address" } else { "Hostname" };
                bad_certificate(&format!("{what} mismatch, certificate is not valid for '{}'.", self.host))
            }
            0x8009_0328 | 0x800B_0101 => bad_certificate("certificate has expired"),
            0x8009_0349 | 0x800B_0110 => bad_certificate("unsuitable certificate purpose"),
            0x8009_2010 | 0x800B_010C => bad_certificate("certificate revoked"),
            0x8009_0327 | 0x8009_6004 | 0x800B_0000..=0x800B_01FF => bad_certificate(&format!("Windows error 0x{:08X}", code)),
            0x8009_0308 => refused("ssl.SSLError", 1, "WRONG_VERSION_NUMBER", "wrong version number"),
            0x8009_0326 | 0x8009_0331 => refused("ssl.SSLError", 1, "SSLV3_ALERT_HANDSHAKE_FAILURE", "sslv3 alert handshake failure"),
            0x8009_0302 => refused("ssl.SSLError", 1, "UNSUPPORTED_PROTOCOL", "unsupported protocol"),
            _ => refused("ssl.SSLError", 1, "SSL_ERROR", &format!("Windows error 0x{code:08X}")),
        }
    }
    /// Read more of what the server sends; false at the end
    fn fill(&mut self, late: &str, until: Until) -> Res<bool> {
        until.left().and_then(|left| self.stream.set_read_timeout(left)).map_err(|e| failed(&e, late))?;
        let have = self.sealed.len();
        self.sealed.resize(have + 16640, 0);
        let got = loop {
            match thread::blocking(|| self.stream.read(&mut self.sealed[have..])) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                other => break other,
            }
        };
        self.sealed.truncate(have + *got.as_ref().unwrap_or(&0));
        got.map(|count| count > 0).map_err(|e| failed(&e, late))
    }
    /// Agree with the server on the keys, or go on agreeing later
    fn shake(&mut self, until: Until) -> Res<()> {
        // in order, each once, secret, room made by Windows, as a stream,
        // and more said about what goes wrong
        const ASKED: u32 = 0x8 | 0x4 | 0x10 | 0x100 | 0x8000 | 0x4000;
        const AGAIN: i32 = 0x0009_0312;
        const NO_CERTIFICATE: i32 = 0x0009_0320;
        let mut asked = ASKED;
        // asked to agree anew, the client is the one that speaks first
        let mut waiting = false;
        loop {
            if waiting && !self.fill(SHAKING, until)? {
                return Err(ended_early());
            }
            let first = self.context.is_none();
            let mut given = [Piece { size: self.sealed.len() as u32, kind: TOKEN, data: self.sealed.as_mut_ptr().cast() }, EMPTY];
            let mut input = Pieces { version: 0, count: 2, all: given.as_mut_ptr() };
            let mut told = [Piece { kind: TOKEN, ..EMPTY }, Piece { kind: 17, ..EMPTY }];
            let mut output = Pieces { version: 0, count: 2, all: told.as_mut_ptr() };
            let mut made = self.context.unwrap_or(Handle(0, 0));
            let (mut granted, mut expiry) = (0, 0);
            let old = self.context.as_mut().map_or(std::ptr::null_mut(), std::ptr::from_mut);
            let read = if first { std::ptr::null_mut() } else { std::ptr::from_mut(&mut input) };
            // SAFETY: every pointer is to something that outlives the call, the
            // sizes are those of the buffers, and the host name ends in a zero
            let code = unsafe {
                InitializeSecurityContextW(
                    &mut self.credentials, old, self.target.as_ptr(), asked, 0, 0, read, 0, &mut made, &mut output, &mut granted, &mut expiry,
                )
            };
            if first && code >= 0 {
                self.context = Some(made);
            }
            let mut reply = Vec::new();
            for piece in told.iter().filter(|piece| !piece.data.is_null()) {
                if piece.kind == TOKEN && (code >= 0 || code != NEED_MORE) {
                    // SAFETY: Windows made the piece and says how long it is
                    reply.extend_from_slice(unsafe { std::slice::from_raw_parts(piece.data.cast::<u8>(), piece.size as usize) });
                }
                // SAFETY: made by Windows, and not looked at again
                unsafe { FreeContextBuffer(piece.data) };
            }
            if code == NEED_MORE {
                waiting = true;
                continue;
            }
            if !reply.is_empty() {
                let sent = thread::blocking(|| send_all(&self.stream, &reply, until.left()?));
                if code >= 0 {
                    sent.map_err(|e| failed(&e, SHAKING))?;
                }
            }
            if code == NO_CERTIFICATE {
                // the server would like one of ours: go on without
                asked |= 0x80;
                waiting = false;
                continue;
            }
            if code != 0 && code != AGAIN {
                return Err(self.explain(code));
            }
            let left = if !first && given[1].kind == EXTRA { given[1].size as usize } else { 0 };
            let used = self.sealed.len() - left.min(self.sealed.len());
            self.sealed.drain(..used);
            if code == 0 {
                return Ok(());
            }
            waiting = self.sealed.is_empty();
        }
    }
    /// Open the next message, if all of it has arrived
    fn unseal(&mut self, until: Until) -> Res<bool> {
        let Some(context) = &mut self.context else { return Ok(false) };
        if self.sealed.is_empty() {
            return Ok(false);
        }
        let mut given = [Piece { size: self.sealed.len() as u32, kind: DATA, data: self.sealed.as_mut_ptr().cast() }, EMPTY, EMPTY, EMPTY];
        let mut message = Pieces { version: 0, count: 4, all: given.as_mut_ptr() };
        // SAFETY: the first piece is all of `sealed`, which Windows opens where it is
        let code = unsafe { DecryptMessage(context, &mut message, 0, std::ptr::null_mut()) };
        match code as u32 {
            _ if code == NEED_MORE => return Ok(false),
            0 | 0x0009_0321 => {}
            0x0009_0317 => {
                self.ended = true;
                return Ok(true);
            }
            _ => return Err(self.explain(code)),
        }
        self.open.clear();
        self.at = 0;
        for piece in given.iter().filter(|piece| piece.kind == DATA && piece.size > 0) {
            // SAFETY: Windows points into `sealed`, which has not been touched since
            self.open.extend_from_slice(unsafe { std::slice::from_raw_parts(piece.data.cast::<u8>(), piece.size as usize) });
        }
        let left = given.iter().find(|piece| piece.kind == EXTRA).map_or(0, |piece| piece.size as usize);
        let used = self.sealed.len() - left.min(self.sealed.len());
        self.sealed.drain(..used);
        if code != 0 {
            // the server has new keys to agree on, or tickets to hand out
            self.shake(until)?;
        }
        Ok(true)
    }
    pub fn take(&mut self, into: &mut [u8]) -> Res<usize> {
        let until = Until::new(self.limit);
        while self.at == self.open.len() && !self.ended {
            if !self.unseal(until)? && !self.fill(READING, until)? {
                self.ended = true;
            }
        }
        let count = into.len().min(self.open.len() - self.at);
        into[..count].copy_from_slice(&self.open[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
    pub fn send(&mut self, data: &[u8]) -> Res<()> {
        let [before, after, most, ..] = self.sizes.map(|size| size as usize);
        for part in data.chunks(most) {
            let mut all = vec![0; before + part.len() + after];
            all[before..before + part.len()].copy_from_slice(part);
            let (head, rest) = all.split_at_mut(before);
            let (body, tail) = rest.split_at_mut(part.len());
            let piece = |kind: u32, data: &mut [u8]| Piece { size: data.len() as u32, kind, data: data.as_mut_ptr().cast() };
            let mut given = [piece(7, head), piece(DATA, body), piece(6, tail), EMPTY];
            let mut message = Pieces { version: 0, count: 4, all: given.as_mut_ptr() };
            let Some(context) = &mut self.context else { return Err(ended_early()) };
            // SAFETY: the pieces lie one after the other in `all`, each as long as
            // Windows asked for
            let code = unsafe { EncryptMessage(context, 0, &mut message, 0) };
            if code != 0 {
                return Err(self.explain(code));
            }
            let size = before + part.len() + given[2].size as usize;
            thread::blocking(|| send_all(&self.stream, &all[..size], self.limit)).map_err(|e| failed(&e, WRITING))?;
        }
        Ok(())
    }
}

// ------------------------------------------------- elsewhere: OpenSSL ----

#[cfg(unix)]
fn symbol(name: &CStr) -> Option<*mut c_void> {
    extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    static LIBRARY: OnceLock<usize> = OnceLock::new();
    let library = *LIBRARY.get_or_init(|| {
        let names = [c"libssl.so.3", c"libssl.so.1.1"];
        // SAFETY: the names end in a zero; 2 is RTLD_NOW
        names.iter().map(|name| unsafe { dlopen(name.as_ptr(), 2) } as usize).find(|found| *found != 0).unwrap_or(0)
    });
    // SAFETY: the library stays loaded, and the name ends in a zero; what is
    // in the library that OpenSSL itself needs is found as well
    let found = if library == 0 { std::ptr::null_mut() } else { unsafe { dlsym(library as *mut c_void, name.as_ptr()) } };
    (!found.is_null()).then_some(found)
}

#[cfg(unix)]
macro_rules! library {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Library { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?),* }
        fn load() -> Option<Library> {
            Some(Library { $($name: {
                let name = CString::new(stringify!($name)).ok()?;
                // SAFETY: this is how OpenSSL declares the function of that name
                unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(symbol(&name)?) }
            }),* })
        }
    };
}
#[cfg(unix)]
library! {
    TLS_client_method() -> *const c_void;
    SSL_CTX_new(*const c_void) -> *mut c_void;
    SSL_CTX_free(*mut c_void);
    SSL_CTX_ctrl(*mut c_void, c_int, c_long, *mut c_void) -> c_long;
    SSL_CTX_set_default_verify_paths(*mut c_void) -> c_int;
    SSL_CTX_set_verify(*mut c_void, c_int, *const c_void);
    SSL_new(*mut c_void) -> *mut c_void;
    SSL_free(*mut c_void);
    SSL_set_fd(*mut c_void, c_int) -> c_int;
    SSL_ctrl(*mut c_void, c_int, c_long, *mut c_void) -> c_long;
    SSL_set1_host(*mut c_void, *const c_char) -> c_int;
    SSL_set_hostflags(*mut c_void, u32);
    SSL_get0_param(*mut c_void) -> *mut c_void;
    X509_VERIFY_PARAM_set1_ip_asc(*mut c_void, *const c_char) -> c_int;
    SSL_connect(*mut c_void) -> c_int;
    SSL_read(*mut c_void, *mut c_void, c_int) -> c_int;
    SSL_write(*mut c_void, *const c_void, c_int) -> c_int;
    SSL_get_error(*const c_void, c_int) -> c_int;
    SSL_get_verify_result(*const c_void) -> c_long;
    X509_verify_cert_error_string(c_long) -> *const c_char;
    ERR_clear_error();
    ERR_get_error() -> c_ulong;
    ERR_reason_error_string(c_ulong) -> *const c_char;
}

#[cfg(unix)]
fn library() -> &'static Library {
    static LOADED: OnceLock<Option<Library>> = OnceLock::new();
    match LOADED.get_or_init(load) {
        Some(library) => library,
        None => cannot("https where the computer has no OpenSSL library (libssl.so.3 or libssl.so.1.1)"),
    }
}

#[cfg(unix)]
fn words(text: *const c_char) -> String {
    // SAFETY: OpenSSL gives nothing, or text that ends in a zero and stays
    if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
}

#[cfg(unix)]
pub struct Secure {
    stream: TcpStream,
    limit: Option<Duration>,
    context: *mut c_void,
    ssl: *mut c_void,
    host: String,
    ended: bool,
}

#[cfg(unix)]
impl Drop for Secure {
    fn drop(&mut self) {
        let ssl = library();
        // SAFETY: both were made in `new` and are let go of once; neither minds nothing
        unsafe {
            (ssl.SSL_free)(self.ssl);
            (ssl.SSL_CTX_free)(self.context);
        }
    }
}

#[cfg(unix)]
impl Secure {
    pub fn new(stream: TcpStream, host: &str) -> Res<Secure> {
        use std::os::fd::AsRawFd;
        let ssl = library();
        no_zero(host)?;
        let name = CString::new(host).unwrap_or_default();
        let number = stream.as_raw_fd();
        let null = std::ptr::null_mut();
        let limit = stream.read_timeout().ok().flatten();
        // `again` does the waiting, so that the limit holds for all of a step
        stream.set_nonblocking(true).map_err(|e| failed(&e, SHAKING))?;
        let mut made = Secure { stream, limit, context: null, ssl: null, host: host.to_string(), ended: false };
        // SAFETY: these are called as OpenSSL has them, with what it made itself,
        // a socket that is open as long as `made`, and names that end in a zero;
        // should one of them fail, no connection is made
        let ready = unsafe {
            (ssl.ERR_clear_error)();
            made.context = (ssl.SSL_CTX_new)((ssl.TLS_client_method)());
            !made.context.is_null()
                // 123 sets the oldest version taken, which is TLS 1.2
                && (ssl.SSL_CTX_ctrl)(made.context, 123, 0x0303, null) == 1
                && (ssl.SSL_CTX_set_default_verify_paths)(made.context) == 1
                && {
                    // 1 ends the connection where the certificate is not good
                    (ssl.SSL_CTX_set_verify)(made.context, 1, std::ptr::null());
                    made.ssl = (ssl.SSL_new)(made.context);
                    !made.ssl.is_null()
                }
                && match host.parse::<std::net::IpAddr>() {
                    Ok(_) => (ssl.X509_VERIFY_PARAM_set1_ip_asc)((ssl.SSL_get0_param)(made.ssl), name.as_ptr()) == 1,
                    Err(_) => {
                        // no `*` for a part of a label, as Python has it
                        (ssl.SSL_set_hostflags)(made.ssl, 4);
                        // 55 tells the server which host is meant
                        (ssl.SSL_set1_host)(made.ssl, name.as_ptr()) == 1 && (ssl.SSL_ctrl)(made.ssl, 55, 0, name.as_ptr() as *mut c_void) == 1
                    }
                }
                && (ssl.SSL_set_fd)(made.ssl, number) == 1
        };
        if !ready {
            return Err(made.explain());
        }
        let held = made.ssl;
        // SAFETY: a connection that is ready and not used by anything else
        made.again(SHAKING, || unsafe { (ssl.SSL_connect)(held) })?;
        if made.ended {
            return Err(ended_early());
        }
        Ok(made)
    }
    /// What went wrong, in OpenSSL's own words
    fn explain(&self) -> Exc {
        let ssl = library();
        // SAFETY: the connection is either none or one that is open
        let (code, checked) = unsafe { ((ssl.ERR_get_error)(), if self.ssl.is_null() { 0 } else { (ssl.SSL_get_verify_result)(self.ssl) }) };
        // SAFETY: any number will do
        let reason = words(unsafe { (ssl.ERR_reason_error_string)(code) });
        if reason == "certificate verify failed" {
            return bad_certificate(&match checked {
                62 => format!("Hostname mismatch, certificate is not valid for '{}'.", self.host),
                64 => format!("IP address mismatch, certificate is not valid for '{}'.", self.host),
                // SAFETY: any number will do
                _ => words(unsafe { (ssl.X509_verify_cert_error_string)(checked) }),
            });
        }
        if reason.starts_with("unexpected eof") {
            return ended_early();
        }
        refused("ssl.SSLError", 1, &reason.to_uppercase().replace([' ', '-'], "_"), &reason)
    }
    /// Wait until the connection can be read or written
    fn wait(&self, writing: bool, until: Until) -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        #[repr(C)]
        struct Poll {
            file: c_int,
            wanted: i16,
            found: i16,
        }
        #[cfg(target_os = "macos")]
        type Count = u32;
        #[cfg(not(target_os = "macos"))]
        type Count = c_ulong;
        extern "C" {
            fn poll(files: *mut Poll, count: Count, milliseconds: c_int) -> c_int;
        }
        loop {
            let most = until.left()?.map_or(-1, |left| left.as_millis().min(1 << 30) as c_int);
            let mut one = Poll { file: self.stream.as_raw_fd(), wanted: if writing { 4 } else { 1 }, found: 0 };
            // SAFETY: one entry, as said, of a connection that is open
            match unsafe { poll(&mut one, 1, most) } {
                0 => {}
                1.. => return Ok(()),
                _ => {
                    let error = std::io::Error::last_os_error();
                    if error.kind() != std::io::ErrorKind::Interrupted {
                        return Err(error);
                    }
                }
            }
        }
    }
    /// Call until it is done; nothing at the end of the connection
    fn again(&mut self, late: &str, mut step: impl FnMut() -> c_int) -> Res<usize> {
        let ssl = library();
        let until = Until::new(self.limit);
        loop {
            let (done, kind, system) = thread::blocking(|| {
                // SAFETY: what OpenSSL remembers of errors is this thread's own
                unsafe { (ssl.ERR_clear_error)() };
                let done = step();
                let system = std::io::Error::last_os_error();
                // SAFETY: the connection the step was made on
                (done, unsafe { (ssl.SSL_get_error)(self.ssl, done) }, system)
            });
            match kind {
                0 => return Ok(done.max(0) as usize),
                // to be done again once there is something to read, or room to write
                2 | 3 => thread::blocking(|| self.wait(kind == 3, until)).map_err(|e| failed(&e, late))?,
                // the server has ended it
                6 => break,
                5 if system.raw_os_error().is_some_and(|code| code != 0) && done < 0 => return Err(failed(&system, late)),
                5 => break,
                _ => {
                    let error = self.explain();
                    if error.is("ssl.SSLEOFError") && late == READING {
                        break;
                    }
                    return Err(error);
                }
            }
        }
        self.ended = true;
        Ok(0)
    }
    pub fn take(&mut self, into: &mut [u8]) -> Res<usize> {
        if self.ended || into.is_empty() {
            return Ok(0);
        }
        let (ssl, held) = (library(), self.ssl);
        let (data, size) = (into.as_mut_ptr(), into.len().min(1 << 30) as c_int);
        // SAFETY: `into` has room for that many bytes
        self.again(READING, || unsafe { (ssl.SSL_read)(held, data.cast(), size) })
    }
    pub fn send(&mut self, data: &[u8]) -> Res<()> {
        let (ssl, held) = (library(), self.ssl);
        for part in data.chunks(1 << 30) {
            // SAFETY: `part` has that many bytes; all of it is sent or nothing
            self.again(WRITING, || unsafe { (ssl.SSL_write)(held, part.as_ptr().cast(), part.len() as c_int) })?;
            if self.ended {
                return Err(ended_early());
            }
        }
        Ok(())
    }
}
