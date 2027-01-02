// Python's `socket` and `select`, for TCP over IPv4. This file is written only
// into programs that use them, and it holds all of their `unsafe` code.
//
// To the operating system every socket is non-blocking. Python's blocking and
// its time limits are made here: a call that cannot finish yet waits in
// `sys::wait`, the one place that sleeps. Nothing is borrowed while it does, so
// threads that take turns can give theirs up there.
#![allow(unsafe_code)]
use super::thread;
use super::*;
use std::cell::Cell;
use std::net::{Ipv4Addr, ToSocketAddrs};
use std::time::{Duration, Instant};

pub use sys::{SOL_SOCKET, SOMAXCONN, SO_ERROR, SO_KEEPALIVE, SO_RCVBUF, SO_REUSEADDR, SO_SNDBUF};
pub const AF_INET: i64 = 2;
pub const SOCK_STREAM: i64 = 1;
pub const IPPROTO_TCP: i64 = 6;
pub const TCP_NODELAY: i64 = 1;
pub const SHUT_RD: i64 = 0;
pub const SHUT_WR: i64 = 1;
pub const SHUT_RDWR: i64 = 2;

/// Which of the three sets of `select` a socket is waited for in
const READ: usize = 0;
const WRITE: usize = 1;

#[cfg(windows)]
mod sys {
    use std::time::Duration;

    pub type Raw = usize;
    pub const NONE: Raw = usize::MAX;
    pub const SOL_SOCKET: i64 = 0xffff;
    pub const SO_REUSEADDR: i64 = 4;
    pub const SO_KEEPALIVE: i64 = 8;
    pub const SO_ERROR: i64 = 0x1007;
    pub const SO_SNDBUF: i64 = 0x1001;
    pub const SO_RCVBUF: i64 = 0x1002;
    pub const SOMAXCONN: i64 = 0x7fff_ffff;
    /// The family as it starts an address
    pub const INET: [u8; 2] = [2, 0];
    /// A call on a socket that has been closed
    pub const CLOSED: i32 = 10038;
    /// What `connect_ex` answers when its time runs out
    pub const LATE: i32 = 10035;
    /// A connection that is still being made
    pub const PENDING: [i32; 2] = [10036, 10037];

    #[link(name = "ws2_32")]
    extern "system" {
        fn WSAStartup(version: u16, data: *mut u64) -> i32;
        fn WSAGetLastError() -> i32;
        pub fn socket(family: i32, kind: i32, protocol: i32) -> Raw;
        fn closesocket(socket: Raw) -> i32;
        fn ioctlsocket(socket: Raw, command: i32, argument: *mut u32) -> i32;
        pub fn bind(socket: Raw, address: *const u8, length: i32) -> i32;
        pub fn connect(socket: Raw, address: *const u8, length: i32) -> i32;
        pub fn listen(socket: Raw, backlog: i32) -> i32;
        pub fn accept(socket: Raw, address: *mut u8, length: *mut i32) -> Raw;
        fn send(socket: Raw, data: *const u8, length: i32, flags: i32) -> i32;
        fn recv(socket: Raw, data: *mut u8, length: i32, flags: i32) -> i32;
        pub fn shutdown(socket: Raw, how: i32) -> i32;
        pub fn setsockopt(socket: Raw, level: i32, name: i32, value: *const u8, length: i32) -> i32;
        pub fn getsockopt(socket: Raw, level: i32, name: i32, value: *mut u8, length: *mut i32) -> i32;
        pub fn getsockname(socket: Raw, address: *mut u8, length: *mut i32) -> i32;
        pub fn getpeername(socket: Raw, address: *mut u8, length: *mut i32) -> i32;
        fn select(count: i32, read: *mut usize, write: *mut usize, except: *mut usize, time: *const [i32; 2]) -> i32;
    }
    extern "system" {
        fn GetComputerNameExW(format: i32, name: *mut u16, length: *mut u32) -> i32;
        fn SetHandleInformation(object: Raw, mask: u32, flags: u32) -> i32;
    }

    pub fn start() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        // room for a `WSADATA`, which is about 400 bytes
        let mut data = [0u64; 64];
        // SAFETY: the buffer is larger than the structure that is written
        ONCE.call_once(|| unsafe {
            WSAStartup(0x0202, data.as_mut_ptr());
        });
    }
    pub fn last_error() -> i32 {
        // SAFETY: takes nothing and only reads this thread's error number
        unsafe { WSAGetLastError() }
    }
    pub fn close(socket: Raw) {
        // SAFETY: closing takes only the handle; a bad one is an error result
        unsafe {
            closesocket(socket);
        }
    }
    /// Make the socket non-blocking and keep it from child processes, as
    /// Python does. False when the system refused
    pub fn prepare(socket: Raw) -> bool {
        let mut on = 1u32;
        // SAFETY: FIONBIO reads one `u32`, which lives across the call, and 1
        // is HANDLE_FLAG_INHERIT, which is being cleared
        unsafe { ioctlsocket(socket, 0x8004_667E_u32 as i32, &mut on) == 0 && SetHandleInformation(socket, 1, 0) != 0 }
    }
    /// # Safety
    /// `data` must be valid for `length` bytes
    pub unsafe fn write(socket: Raw, data: *const u8, length: usize) -> isize {
        send(socket, data, length.min(i32::MAX as usize) as i32, 0) as isize
    }
    /// # Safety
    /// `data` must be valid for writing `length` bytes
    pub unsafe fn read(socket: Raw, data: *mut u8, length: usize) -> isize {
        recv(socket, data, length.min(i32::MAX as usize) as i32, 0) as isize
    }

    /// Leave in each set the sockets that are ready, waiting for one of them
    /// for at most `limit`. False when the system refused
    pub fn wait(sets: &mut [Vec<Raw>; 3], limit: Option<Duration>) -> bool {
        // an `fd_set` here is a count followed by that many sockets
        let mut made = sets.each_ref().map(|set| {
            let mut all = vec![set.len()];
            all.extend_from_slice(set);
            all
        });
        let [read, write, except] = &mut made;
        let pointer = |set: &mut Vec<usize>| if set.len() == 1 { std::ptr::null_mut() } else { set.as_mut_ptr() };
        let time = limit.map(|t| [t.as_secs().min(i32::MAX as u64) as i32, t.subsec_micros() as i32]);
        let time = time.as_ref().map_or(std::ptr::null(), |t| t as *const [i32; 2]);
        // SAFETY: each set holds as many sockets as its count says, and all of
        // them and the time live across the call
        let found = unsafe { select(0, pointer(read), pointer(write), pointer(except), time) };
        if found < 0 {
            return false;
        }
        for (set, made) in sets.iter_mut().zip(made) {
            set.clear();
            set.extend_from_slice(&made[1..1 + made[0] as u32 as usize]);
        }
        true
    }
    /// How many sockets Python's `select` takes on this system
    pub fn beyond_select(sets: [&[Raw]; 3]) -> Option<&'static str> {
        sets.iter().any(|s| s.len() > 512).then_some("too many file descriptors in select()")
    }

    pub fn host_name() -> Option<String> {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        // 5 is `ComputerNamePhysicalDnsHostname`, which Python asks for
        // SAFETY: `length` says how much room `name` has
        let made = unsafe { GetComputerNameExW(5, name.as_mut_ptr(), &mut length) };
        (made != 0).then(|| String::from_utf16_lossy(&name[..length as usize]))
    }
}

#[cfg(unix)]
mod sys {
    use std::time::Duration;

    pub type Raw = i32;
    pub const NONE: Raw = -1;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    mod number {
        pub const SOL_SOCKET: i64 = 1;
        pub const SO_REUSEADDR: i64 = 2;
        pub const SO_KEEPALIVE: i64 = 9;
        pub const SO_ERROR: i64 = 4;
        pub const SO_SNDBUF: i64 = 7;
        pub const SO_RCVBUF: i64 = 8;
        pub const SOMAXCONN: i64 = 4096;
        pub const INET: [u8; 2] = 2u16.to_ne_bytes();
        pub const PENDING: [i32; 2] = [115, 114];
        pub const O_NONBLOCK: i32 = 0o4000;
        pub const LATE: i32 = 11;
        pub type Count = std::ffi::c_ulong;
    }
    // macOS and the BSDs
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    mod number {
        pub const SOL_SOCKET: i64 = 0xffff;
        pub const SO_REUSEADDR: i64 = 4;
        pub const SO_KEEPALIVE: i64 = 8;
        pub const SO_ERROR: i64 = 0x1007;
        pub const SO_SNDBUF: i64 = 0x1001;
        pub const SO_RCVBUF: i64 = 0x1002;
        pub const SOMAXCONN: i64 = 128;
        // the length of the address comes before the family
        pub const INET: [u8; 2] = [16, 2];
        pub const PENDING: [i32; 2] = [36, 37];
        pub const O_NONBLOCK: i32 = 4;
        pub const LATE: i32 = 35;
        pub type Count = std::ffi::c_uint;
    }
    pub use number::{INET, PENDING, SOL_SOCKET, SOMAXCONN, SO_ERROR, SO_KEEPALIVE, SO_RCVBUF, SO_REUSEADDR, SO_SNDBUF};
    pub use number::LATE;
    use number::{Count, O_NONBLOCK};
    /// A call on a socket that has been closed
    pub const CLOSED: i32 = 9;

    #[repr(C)]
    struct Poll {
        socket: i32,
        events: i16,
        found: i16,
    }

    extern "C" {
        pub fn socket(family: i32, kind: i32, protocol: i32) -> Raw;
        #[link_name = "close"]
        fn close_file(socket: Raw) -> i32;
        fn fcntl(socket: Raw, command: i32, ...) -> i32;
        pub fn bind(socket: Raw, address: *const u8, length: i32) -> i32;
        pub fn connect(socket: Raw, address: *const u8, length: i32) -> i32;
        pub fn listen(socket: Raw, backlog: i32) -> i32;
        pub fn accept(socket: Raw, address: *mut u8, length: *mut i32) -> Raw;
        fn send(socket: Raw, data: *const u8, length: usize, flags: i32) -> isize;
        fn recv(socket: Raw, data: *mut u8, length: usize, flags: i32) -> isize;
        pub fn shutdown(socket: Raw, how: i32) -> i32;
        pub fn setsockopt(socket: Raw, level: i32, name: i32, value: *const u8, length: i32) -> i32;
        pub fn getsockopt(socket: Raw, level: i32, name: i32, value: *mut u8, length: *mut i32) -> i32;
        pub fn getsockname(socket: Raw, address: *mut u8, length: *mut i32) -> i32;
        pub fn getpeername(socket: Raw, address: *mut u8, length: *mut i32) -> i32;
        fn poll(sockets: *mut Poll, count: Count, milliseconds: i32) -> i32;
        fn gethostname(name: *mut u8, length: usize) -> i32;
    }

    pub fn start() {}
    pub fn last_error() -> i32 {
        std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
    }
    pub fn close(socket: Raw) {
        // SAFETY: closing takes only the descriptor; a bad one is an error result
        unsafe {
            close_file(socket);
        }
    }
    /// Make the socket non-blocking and keep it from child processes, as
    /// Python does. False when the system refused
    pub fn prepare(socket: Raw) -> bool {
        // SAFETY: F_SETFD (2), F_GETFL (3) and F_SETFL (4) take and give plain
        // numbers; FD_CLOEXEC is 1
        unsafe {
            let flags = fcntl(socket, 3);
            flags >= 0 && fcntl(socket, 4, flags | O_NONBLOCK) >= 0 && fcntl(socket, 2, 1i32) >= 0
        }
    }
    /// # Safety
    /// `data` must be valid for `length` bytes
    pub unsafe fn write(socket: Raw, data: *const u8, length: usize) -> isize {
        send(socket, data, length, 0)
    }
    /// # Safety
    /// `data` must be valid for writing `length` bytes
    pub unsafe fn read(socket: Raw, data: *mut u8, length: usize) -> isize {
        recv(socket, data, length, 0)
    }

    /// Leave in each set the sockets that are ready, waiting for one of them
    /// for at most `limit`. False when the system refused
    pub fn wait(sets: &mut [Vec<Raw>; 3], limit: Option<Duration>) -> bool {
        // POLLIN, POLLOUT and POLLPRI to ask with, and what counts as ready for
        // each, with errors (8) and hang-ups (16). A hang-up counts for writing
        // too: macOS may tell of a refused connection with nothing else, and
        // `poll` would keep returning at once if it were ignored
        let (asked, ready) = ([1i16, 4, 2], [1i16 | 8 | 16, 4 | 8 | 16, 2]);
        // one entry for each socket, however often it is listed: `poll` refuses
        // more entries than a process may have descriptors
        let mut all: Vec<Poll> = Vec::new();
        let mut places = std::collections::HashMap::new();
        for (set, events) in sets.iter().zip(asked) {
            for &socket in set {
                let at = *places.entry(socket).or_insert_with(|| {
                    all.push(Poll { socket, events: 0, found: 0 });
                    all.len() - 1
                });
                all[at].events |= events;
            }
        }
        let milliseconds = limit.map_or(-1, |t| ((t.as_micros() + 999) / 1000).min(i32::MAX as u128) as i32);
        // SAFETY: the count is the length of the array, which lives across the call
        if unsafe { poll(all.as_mut_ptr(), all.len() as Count, milliseconds) } < 0 {
            return false;
        }
        for (set, ready) in sets.iter_mut().zip(ready) {
            set.retain(|socket| all[places[socket]].found & ready != 0);
        }
        true
    }
    /// What Python's `select` refuses on this system
    pub fn beyond_select(sets: [&[Raw]; 3]) -> Option<&'static str> {
        sets.iter().any(|s| s.iter().any(|&f| f >= 1024)).then_some("filedescriptor out of range in select()")
    }

    pub fn host_name() -> Option<String> {
        let mut name = [0u8; 256];
        // SAFETY: the length is the room there is
        if unsafe { gethostname(name.as_mut_ptr(), name.len()) } != 0 {
            return None;
        }
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        Some(String::from_utf8_lossy(&name[..end]).into_owned())
    }
}

// ------------------------------------------------------------- failures ----

/// The system's words for an error number, as Python shows them
fn words(code: i32) -> String {
    let text = std::io::Error::from_raw_os_error(code).to_string();
    let text = text.rsplit_once(" (os error ").map_or(text.as_str(), |(words, _)| words);
    let text = if cfg!(windows) { text.trim_end_matches(|c: char| c <= ' ' || c == '.') } else { text };
    text.to_string()
}

/// `errno`: on Windows a few socket errors stand for the older numbers
fn errno(code: i32) -> i64 {
    let older = cfg!(windows) && matches!(code, 10004 | 10009 | 10013 | 10014 | 10022 | 10024);
    i64::from(if older { code - 10000 } else { code })
}

/// The exception CPython raises for an error number from a socket call
pub fn failure(code: i32) -> Exc {
    let text = Value::Str(Str::from(words(code)));
    let number = Value::Int(errno(code));
    let args = if cfg!(windows) { vec![number, text, Value::None, Value::Int(code.into()), Value::None] } else { vec![number, text] };
    Exc::with_args("OSError", args)
}

fn last() -> Exc {
    failure(sys::last_error())
}

fn checked(result: i32) -> Res<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(last())
    }
}

pub fn timed_out() -> Exc {
    Exc::new("TimeoutError", "timed out")
}

/// The call could not finish at once
fn would_block(code: i32) -> bool {
    std::io::Error::from_raw_os_error(code).kind() == std::io::ErrorKind::WouldBlock
}

/// `socket.gaierror`
pub fn unknown_host(error: &std::io::Error) -> Exc {
    let (code, text) = match error.raw_os_error() {
        Some(code) => (i64::from(code), "getaddrinfo failed".to_string()),
        None => {
            let text = error.to_string();
            let text = text.strip_prefix("failed to lookup address information: ").unwrap_or(&text).to_string();
            let code = match text.as_str() {
                "Temporary failure in name resolution" => -3,
                "No address associated with hostname" => -5,
                _ => -2,
            };
            (code, text)
        }
    };
    Exc::with_args("socket.gaierror", vec![Value::Int(code), Value::Str(Str::from(text))])
}

// ------------------------------------------------------------ addresses ----

/// The IPv4 addresses a host name stands for, at least one
fn resolve(host: &str) -> Res<Vec<Ipv4Addr>> {
    match host {
        "" => return Ok(vec![Ipv4Addr::UNSPECIFIED]),
        "<broadcast>" => return Ok(vec![Ipv4Addr::BROADCAST]),
        _ => {}
    }
    if let Ok(ip) = host.parse() {
        return Ok(vec![ip]);
    }
    sys::start();
    let found: Vec<_> = (host, 0u16).to_socket_addrs().map_err(|e| unknown_host(&e))?.collect();
    let usable: Vec<Ipv4Addr> = found
        .iter()
        .filter_map(|a| match a.ip() {
            std::net::IpAddr::V4(ip) => Some(ip),
            _ => None,
        })
        .collect();
    if usable.is_empty() {
        if !found.is_empty() {
            cannot("a host that has only IPv6 addresses");
        }
        return Err(unknown_host(&std::io::Error::other("Name or service not known")));
    }
    Ok(usable)
}

/// A `sockaddr_in`, aligned as the system expects
#[repr(C, align(4))]
struct Address([u8; 16]);

fn port_of(port: i64, call: &str) -> Res<u16> {
    u16::try_from(port).map_err(|_| Exc::new("OverflowError", &format!("{call}(): port must be 0-65535.")))
}

fn sockaddr(ip: Ipv4Addr, port: u16) -> Address {
    let mut out = [0u8; 16];
    out[..2].copy_from_slice(&sys::INET);
    out[2..4].copy_from_slice(&port.to_be_bytes());
    out[4..8].copy_from_slice(&ip.octets());
    Address(out)
}

/// `sockaddr_in` for a `(host, port)` pair
fn address(to: &(Str, i64), call: &str) -> Res<Address> {
    let ip = resolve(&to.0)?[0];
    Ok(sockaddr(ip, port_of(to.1, call)?))
}

/// The `(host, port)` pair a `sockaddr_in` holds
fn pair(Address(address): &Address) -> (Str, i64) {
    let ip = Ipv4Addr::new(address[4], address[5], address[6], address[7]);
    (Str::from(ip.to_string()), i64::from(u16::from_be_bytes([address[2], address[3]])))
}

pub fn gethostbyname(host: &Str) -> Res<Str> {
    Ok(Str::from(resolve(host)?[0].to_string()))
}

pub fn gethostname() -> Res<Str> {
    sys::start();
    sys::host_name().map(Str::from).ok_or_else(last)
}

// -------------------------------------------------------------- sockets ----

struct Sock {
    /// `sys::NONE` once closed
    raw: Cell<sys::Raw>,
    family: i64,
    kind: i64,
    proto: i64,
    /// Seconds a call may wait: none for ever, 0 not at all
    limit: Cell<Option<f64>>,
}

impl Sock {
    fn close(&self) {
        let raw = self.raw.replace(sys::NONE);
        if raw != sys::NONE {
            sys::close(raw);
        }
    }
}

impl std::ops::Drop for Sock {
    fn drop(&mut self) {
        self.close();
    }
}

/// A socket, shared the way Python shares objects and closed with its last user
#[derive(Clone)]
pub struct Socket(Rc<Sock>);

/// Closes the socket of a `with` block on the way out
pub struct Closer(pub Socket);

impl std::ops::Drop for Closer {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// What Python refuses as a number of seconds
fn in_range(limit: Option<f64>, negative: &str) -> Res<()> {
    let Some(seconds) = limit else { return Ok(()) };
    if seconds.is_nan() {
        return Err(Exc::new("ValueError", "Invalid value NaN (not a number)"));
    }
    // Python counts time in 64 bits of nanoseconds
    if seconds.abs() > 9.223_372_036e9 {
        return Err(Exc::new("OverflowError", "timestamp out of range for platform time_t"));
    }
    if seconds < 0.0 {
        return Err(Exc::new("ValueError", negative));
    }
    Ok(())
}

/// When a wait that starts now has to give up
/// How long to wait in one go: not so long, while other threads run, that a
/// socket one of them closes goes unnoticed
fn slice(limit: Option<Duration>) -> Option<Duration> {
    if thread::alone() {
        return limit;
    }
    let most = Duration::from_millis(50);
    Some(limit.map_or(most, |l| l.min(most)))
}

/// `sys::wait`, letting other threads run meanwhile. It is given only handles
fn waited(sets: &mut [Vec<sys::Raw>; 3], limit: Option<Duration>) -> Res<()> {
    // the error number is read before anything else can change it
    let failed = thread::blocking(|| (!sys::wait(sets, limit)).then(sys::last_error));
    failed.map_or(Ok(()), |code| Err(failure(code)))
}

fn deadline(limit: Option<f64>) -> Option<Instant> {
    limit.map(|seconds| Instant::now() + Duration::from_secs_f64(seconds))
}

fn left(end: Option<Instant>) -> Option<Duration> {
    end.map(|end| end.saturating_duration_since(Instant::now()))
}

impl Socket {
    /// `socket.socket(family, type, proto)`
    pub fn open(family: i64, kind: i64, proto: i64) -> Res<Socket> {
        if family != AF_INET || kind != SOCK_STREAM || !matches!(proto, 0 | IPPROTO_TCP) {
            cannot("a socket other than TCP over IPv4");
        }
        sys::start();
        // SAFETY: takes three numbers; failure is the returned value
        let raw = unsafe { sys::socket(family as i32, kind as i32, proto as i32) };
        if raw == sys::NONE {
            return Err(last());
        }
        Socket::adopt(raw, proto)
    }

    fn adopt(raw: sys::Raw, proto: i64) -> Res<Socket> {
        // made first, so that a failure here still closes it
        let made = Socket(Rc::new(Sock { raw: Cell::new(raw), family: AF_INET, kind: SOCK_STREAM, proto, limit: Cell::new(None) }));
        if !sys::prepare(raw) {
            return Err(last());
        }
        Ok(made)
    }

    fn raw(&self) -> sys::Raw {
        self.0.raw.get()
    }
    /// The socket is closed: the error any call on it gives
    fn open_still(&self) -> Res<()> {
        if self.raw() == sys::NONE {
            return Err(failure(sys::CLOSED));
        }
        Ok(())
    }

    /// Wait until the socket can be read from, or written to
    fn ready(&self, which: usize, end: Option<Instant>) -> Res<()> {
        loop {
            // another thread may have closed it
            self.open_still()?;
            let mut sets = [Vec::new(), Vec::new(), Vec::new()];
            sets[which].push(self.raw());
            let slice = slice(left(end));
            if let Err(error) = waited(&mut sets, slice) {
                self.open_still()?;
                return Err(error);
            }
            if !sets[which].is_empty() {
                return Ok(());
            }
            if slice == left(end) || left(end) == Some(Duration::ZERO) {
                return Err(timed_out());
            }
        }
    }

    /// Make a call, waiting as the socket's time limit allows until it can finish
    fn attempt<T>(&self, which: usize, end: Option<Instant>, mut call: impl FnMut(sys::Raw) -> Option<T>) -> Res<T> {
        let limit = self.0.limit.get();
        // As CPython does: with a time limit, wait until the socket is ready
        // before each call, and give up once the time has passed
        let timed = limit.is_some_and(|seconds| seconds > 0.0) && self.raw() != sys::NONE;
        let mut again = false;
        loop {
            if timed {
                if again && left(end) == Some(Duration::ZERO) {
                    return Err(timed_out());
                }
                self.ready(which, end)?;
            }
            if let Some(made) = call(self.raw()) {
                return Ok(made);
            }
            let code = sys::last_error();
            if !would_block(code) || limit == Some(0.0) {
                return Err(failure(code));
            }
            if limit.is_none() {
                self.ready(which, end)?;
            }
            again = true;
        }
    }

    pub fn bind(&self, to: (Str, i64)) -> Res<()> {
        let to = address(&to, "bind")?;
        // SAFETY: the length is that of the address
        checked(unsafe { sys::bind(self.raw(), to.0.as_ptr(), 16) })
    }

    pub fn listen(&self, backlog: Option<i64>) -> Res<()> {
        let backlog = backlog.unwrap_or(SOMAXCONN.min(128)).clamp(0, i64::from(i32::MAX));
        // SAFETY: takes two numbers
        checked(unsafe { sys::listen(self.raw(), backlog as i32) })
    }

    pub fn accept(&self) -> Res<(Socket, (Str, i64))> {
        let (raw, from) = self.attempt(READ, deadline(self.0.limit.get()), |listener| {
            let (mut from, mut length) = (Address([0; 16]), 16);
            // SAFETY: `length` says how much room `from` has
            let raw = unsafe { sys::accept(listener, from.0.as_mut_ptr(), &mut length) };
            (raw != sys::NONE).then_some((raw, from))
        })?;
        Ok((Socket::adopt(raw, self.0.proto)?, pair(&from)))
    }

    /// Connect, answering with the error number, 0 when it worked. `strict`
    /// raises when the time limit passes, as `connect` does
    fn connecting(&self, to: &(Str, i64), strict: bool) -> Res<i32> {
        let to = address(to, if strict { "connect" } else { "connect_ex" })?;
        let raw = self.raw();
        // SAFETY: the length is that of the address
        if unsafe { sys::connect(raw, to.0.as_ptr(), 16) } == 0 {
            return Ok(0);
        }
        let code = sys::last_error();
        let limit = self.0.limit.get();
        if !(would_block(code) || sys::PENDING.contains(&code)) || limit == Some(0.0) {
            return Ok(code);
        }
        // a refused connection is told in the third set on Windows
        // other threads run meanwhile: the one that accepts may be among them
        let end = deadline(limit);
        loop {
            let mut sets = [Vec::new(), vec![raw], vec![raw]];
            let slice = slice(left(end));
            waited(&mut sets, slice)?;
            self.open_still()?;
            if sets.iter().any(|s| !s.is_empty()) {
                break;
            }
            if slice == left(end) || left(end) == Some(Duration::ZERO) {
                return if strict { Err(timed_out()) } else { Ok(sys::LATE) };
            }
        }
        let code = self.getsockopt(SOL_SOCKET, SO_ERROR)? as i32;
        if code != 0 && limit.is_none() && cfg!(any(target_os = "linux", target_os = "android")) {
            // Linux leaves a failed non-blocking connect half done. A blocking
            // one is undone, and connecting to family 0 (AF_UNSPEC) does that
            // SAFETY: the length is that of the address
            unsafe { sys::connect(raw, Address([0; 16]).0.as_ptr(), 16) };
        }
        Ok(code)
    }

    pub fn connect(&self, to: (Str, i64)) -> Res<()> {
        match self.connecting(&to, true)? {
            0 => Ok(()),
            code => Err(failure(code)),
        }
    }

    pub fn connect_ex(&self, to: (Str, i64)) -> Res<i64> {
        Ok(errno(self.connecting(&to, false)?))
    }

    fn send_some(&self, data: &[u8], end: Option<Instant>) -> Res<usize> {
        self.attempt(WRITE, end, |to| {
            // SAFETY: the length is that of the data
            let sent = unsafe { sys::write(to, data.as_ptr(), data.len()) };
            usize::try_from(sent).ok()
        })
    }

    /// One time limit covers the whole of the data, as in Python
    pub fn sendall(&self, data: &[u8]) -> Res<()> {
        let end = deadline(self.0.limit.get());
        let mut rest = data;
        loop {
            let sent = self.send_some(rest, end)?;
            rest = &rest[sent..];
            if rest.is_empty() {
                return Ok(());
            }
            let timed = self.0.limit.get().is_some_and(|seconds| seconds > 0.0);
            if timed && left(end) == Some(Duration::ZERO) {
                return Err(timed_out());
            }
        }
    }

    /// A blocking socket sends everything before it answers
    pub fn send(&self, data: &[u8]) -> Res<i64> {
        let limit = self.0.limit.get();
        if limit.is_none() {
            self.sendall(data)?;
            return Ok(data.len() as i64);
        }
        Ok(self.send_some(data, deadline(limit))? as i64)
    }

    pub fn recv(&self, most: i64) -> Res<Bytes> {
        let most = usize::try_from(most).map_err(|_| Exc::new("ValueError", "negative buffersize in recv"))?;
        if most == 0 {
            return Ok(Bytes::from(Vec::new()));
        }
        // TCP may hand over less than is asked for, so this much room will do
        let mut data = vec![0u8; most.min(1 << 20)];
        let got = self.attempt(READ, deadline(self.0.limit.get()), |from| {
            // SAFETY: the length is that of the buffer
            let got = unsafe { sys::read(from, data.as_mut_ptr(), data.len()) };
            usize::try_from(got).ok()
        })?;
        data.truncate(got);
        Ok(Bytes::from(data))
    }

    pub fn close(&self) {
        self.0.close();
    }

    pub fn shutdown(&self, how: i64) -> Res<()> {
        // SAFETY: takes two numbers
        checked(unsafe { sys::shutdown(self.raw(), how as i32) })
    }

    pub fn fileno(&self) -> i64 {
        match self.raw() {
            sys::NONE => -1,
            raw => raw as i64,
        }
    }

    pub fn family(&self) -> i64 {
        self.0.family
    }
    pub fn kind(&self) -> i64 {
        self.0.kind
    }
    pub fn proto(&self) -> i64 {
        self.0.proto
    }

    pub fn settimeout(&self, limit: Option<f64>) -> Res<()> {
        in_range(limit, "Timeout value out of range")?;
        // on Windows a socket's limit has to fit in 32 bits of milliseconds
        if cfg!(windows) && limit.is_some_and(|seconds| (seconds * 1000.0).ceil() > f64::from(i32::MAX)) {
            return Err(Exc::new("OverflowError", "timeout doesn't fit into C timeval"));
        }
        self.open_still()?;
        self.0.limit.set(limit);
        Ok(())
    }
    pub fn gettimeout(&self) -> Option<f64> {
        self.0.limit.get()
    }
    pub fn setblocking(&self, blocking: bool) -> Res<()> {
        self.settimeout(if blocking { None } else { Some(0.0) })
    }
    pub fn getblocking(&self) -> bool {
        self.0.limit.get() != Some(0.0)
    }

    pub fn setsockopt(&self, level: i64, name: i64, value: i64) -> Res<()> {
        let value = i32::try_from(value).map_err(|_| Exc::new("OverflowError", "Python int too large to convert to C int"))?;
        // SAFETY: the length is that of the value
        checked(unsafe { sys::setsockopt(self.raw(), level as i32, name as i32, (&value as *const i32).cast(), 4) })
    }

    pub fn getsockopt(&self, level: i64, name: i64) -> Res<i64> {
        let (mut value, mut length) = (0i32, 4);
        // SAFETY: `length` says how much room `value` has
        checked(unsafe { sys::getsockopt(self.raw(), level as i32, name as i32, (&mut value as *mut i32).cast(), &mut length) })?;
        Ok(i64::from(value))
    }

    pub fn getsockname(&self) -> Res<(Str, i64)> {
        let (mut out, mut length) = (Address([0; 16]), 16);
        // SAFETY: `length` says how much room `out` has
        checked(unsafe { sys::getsockname(self.raw(), out.0.as_mut_ptr(), &mut length) })?;
        Ok(pair(&out))
    }

    pub fn getpeername(&self) -> Res<(Str, i64)> {
        let (mut out, mut length) = (Address([0; 16]), 16);
        // SAFETY: `length` says how much room `out` has
        checked(unsafe { sys::getpeername(self.raw(), out.0.as_mut_ptr(), &mut length) })?;
        Ok(pair(&out))
    }
}

impl Object for Socket {
    fn class_name(&self) -> &'static str {
        "socket"
    }
    fn qualified_name(&self) -> &'static str {
        "socket.socket"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["socket"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        let closed = if self.raw() == sys::NONE { " [closed]" } else { "" };
        let mut out = format!("<socket.socket{closed} fd={}, family={}, type={}, proto={}", self.fileno(), self.family(), self.kind(), self.proto());
        for (name, at) in [("laddr", self.getsockname()), ("raddr", self.getpeername())] {
            if let Ok((host, port)) = at {
                out.push_str(&format!(", {name}=({}, {port})", str_repr(&host)));
            }
        }
        out + ">"
    }
    /// A method of a socket whose type is only known at run time
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let (least, most) = match name {
            "accept" | "close" | "fileno" | "gettimeout" | "getblocking" | "getsockname" | "getpeername" => (0, 0),
            "listen" => (0, 1),
            "bind" | "connect" | "connect_ex" | "recv" | "send" | "sendall" | "shutdown" | "settimeout" | "setblocking" => (1, 1),
            "getsockopt" => (2, 2),
            "setsockopt" => (3, 3),
            _ => cannot(&format!("{name}() on a socket whose type is only known at run time")),
        };
        if args.len() < least || args.len() > most {
            cannot(&format!("these arguments for {name}() on a socket whose type is only known at run time"));
        }
        let none = Value::None;
        let arg = |at: usize| args.get(at).unwrap_or(&none);
        let number = |at: usize| i64::from_value(arg(at));
        let data = || Bytes::from_value(arg(0));
        let to = || <(Str, i64)>::from_value(arg(0));
        Ok(match name {
            "accept" => self.accept()?.to_value(),
            "bind" => self.bind(to()?)?.to_value(),
            "connect" => self.connect(to()?)?.to_value(),
            "connect_ex" => self.connect_ex(to()?)?.to_value(),
            "listen" => self.listen(if args.is_empty() { None } else { Some(number(0)?) })?.to_value(),
            "send" => self.send(&data()?)?.to_value(),
            "sendall" => self.sendall(&data()?)?.to_value(),
            "recv" => self.recv(number(0)?)?.to_value(),
            "shutdown" => self.shutdown(number(0)?)?.to_value(),
            "settimeout" => self.settimeout(Option::<f64>::from_value(arg(0))?)?.to_value(),
            "setblocking" => self.setblocking(arg(0).truthy())?.to_value(),
            "getsockopt" => self.getsockopt(number(0)?, number(1)?)?.to_value(),
            "setsockopt" => {
                if matches!(arg(2), Value::Bytes(_)) {
                    cannot("setsockopt() of packed bytes");
                }
                self.setsockopt(number(0)?, number(1)?, number(2)?)?.to_value()
            }
            "gettimeout" => self.gettimeout().to_value(),
            "getblocking" => self.getblocking().to_value(),
            "close" => {
                self.close();
                Value::None
            }
            "fileno" => self.fileno().to_value(),
            "getsockname" => self.getsockname()?.to_value(),
            _ => self.getpeername()?.to_value(),
        })
    }
    fn attr(&self, name: &str) -> Res<Value> {
        match name {
            "family" => Ok(Value::Int(self.family())),
            "type" => Ok(Value::Int(self.kind())),
            "proto" => Ok(Value::Int(self.proto())),
            _ => cannot(&format!("the attribute {name} of a socket whose type is only known at run time")),
        }
    }
}

/// `socket.create_connection((host, port), timeout)`: each address of the host
/// is tried in turn, and the last failure is the one raised
pub fn create_connection(to: (Str, i64), limit: Option<f64>) -> Res<Socket> {
    let mut failed = None;
    for ip in resolve(&to.0)? {
        // the protocol number is the one the system's `getaddrinfo` answers with
        let made = Socket::open(AF_INET, SOCK_STREAM, if cfg!(windows) { 0 } else { IPPROTO_TCP })?;
        if limit.is_some() {
            made.settimeout(limit)?;
        }
        match made.connect((Str::from(ip.to_string()), to.1)) {
            Ok(()) => return Ok(made),
            Err(error) => failed = Some(error),
        }
    }
    // `resolve` gives at least one address, so there was a failure
    Err(failed.unwrap_or_else(timed_out))
}

/// `socket.create_server((host, port), family=..., backlog=...)`
pub fn create_server(at: (Str, i64), family: i64, backlog: Option<i64>) -> Res<Socket> {
    let made = Socket::open(family, SOCK_STREAM, 0)?;
    // Python leaves this out on Windows, where it means something else
    if cfg!(unix) {
        made.setsockopt(SOL_SOCKET, SO_REUSEADDR, 1)?;
    }
    if let Err(error) = made.bind(at.clone()) {
        let args = error.args();
        if !error.is("OSError") || args.0.len() < 2 {
            return Err(error);
        }
        let text = format!("{} (while attempting to bind on address ({}, {}))", args.0[1].py_str(), str_repr(&at.0), at.1);
        return Err(Exc::with_args(error.class(), vec![args.0[0].clone(), Value::Str(Str::from(text))]));
    }
    made.listen(backlog)?;
    Ok(made)
}

// --------------------------------------------------------------- select ----

/// What `select` can be given
pub trait Selectable: Py {
    fn socket(&self) -> Res<Socket>;
}

impl Selectable for Socket {
    fn socket(&self) -> Res<Socket> {
        Ok(self.clone())
    }
}

impl Selectable for Option<Socket> {
    fn socket(&self) -> Res<Socket> {
        self.clone().ok_or_else(|| Exc::new("TypeError", "argument must be an int, or have a fileno() method."))
    }
}

impl Selectable for Value {
    fn socket(&self) -> Res<Socket> {
        Ok(Socket::from_value(self).unwrap_or_else(|_| cannot("select() on anything but sockets")))
    }
}

/// The system's handle for each, which a closed socket no longer has
fn handles<T: Selectable>(items: &[T]) -> Res<Vec<sys::Raw>> {
    let one = |item: &T| match item.socket()?.raw() {
        sys::NONE => Err(Exc::new("ValueError", "file descriptor cannot be a negative integer (-1)")),
        raw => Ok(raw),
    };
    items.iter().map(one).collect()
}

/// The items whose sockets are ready, in the order they were given
fn chosen<T: Selectable>(items: Vec<T>, handles: &[sys::Raw], ready: &[sys::Raw]) -> List<T> {
    let ready: std::collections::HashSet<sys::Raw> = ready.iter().copied().collect();
    List::new(items.into_iter().zip(handles).filter(|(_, raw)| ready.contains(raw)).map(|(item, _)| item).collect())
}

/// `select.select`. The lists keep their sockets open while this waits
pub fn select<R: Selectable, W: Selectable, X: Selectable>(read: Vec<R>, write: Vec<W>, except: Vec<X>, limit: Option<f64>) -> Res<(List<R>, List<W>, List<X>)> {
    in_range(limit, "timeout must be non-negative")?;
    let (reading, writing, excepting) = (handles(&read)?, handles(&write)?, handles(&except)?);
    if let Some(refused) = sys::beyond_select([&reading, &writing, &excepting]) {
        return Err(Exc::new("ValueError", refused));
    }
    sys::start();
    let end = deadline(limit);
    let sets = loop {
        let mut sets = [reading.clone(), writing.clone(), excepting.clone()];
        let slice = slice(left(end));
        waited(&mut sets, slice)?;
        if sets.iter().any(|s| !s.is_empty()) || slice == left(end) || left(end) == Some(Duration::ZERO) {
            break sets;
        }
        // a socket another thread has closed must not be waited for again
        handles(&read)?;
        handles(&write)?;
        handles(&except)?;
    };
    Ok((chosen(read, &reading, &sets[0]), chosen(write, &writing, &sets[1]), chosen(except, &excepting, &sets[2])))
}
