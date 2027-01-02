//! Python's `socket` and `select`: which calls `runtime/net.rs` answers
use super::builtins::Given;
use super::call::Arg;
use super::*;
use rustpython_parser::ast::Expr;

const SOCKET: Ty = Ty::Native("socket");

/// A `(host, port)` pair
fn address() -> Ty {
    Ty::Tuple(vec![Ty::Str, Ty::Int])
}

/// The built-in exception that `socket` and `select` have a second name for
pub(super) fn exception_name(path: &str) -> Option<&'static str> {
    Some(match path {
        "socket.timeout" => "TimeoutError",
        "argparse.ArgumentTypeError" => "ArgumentTypeError",
        "argparse.ArgumentError" => "ArgumentError",
        "socket.error" | "select.error" => "OSError",
        "socket.gaierror" => "socket.gaierror",
        "queue.Empty" => "queue.Empty",
        "queue.Full" => "queue.Full",
        "shutil.Error" => "shutil.Error",
        "shutil.SameFileError" => "shutil.SameFileError",
        "subprocess.SubprocessError" => "subprocess.SubprocessError",
        "subprocess.CalledProcessError" => "subprocess.CalledProcessError",
        "subprocess.TimeoutExpired" => "subprocess.TimeoutExpired",
        "sqlite3.Warning" => "sqlite3.Warning",
        "sqlite3.Error" => "sqlite3.Error",
        "sqlite3.InterfaceError" => "sqlite3.InterfaceError",
        "sqlite3.DatabaseError" => "sqlite3.DatabaseError",
        "sqlite3.DataError" => "sqlite3.DataError",
        "sqlite3.OperationalError" => "sqlite3.OperationalError",
        "sqlite3.IntegrityError" => "sqlite3.IntegrityError",
        "sqlite3.InternalError" => "sqlite3.InternalError",
        "sqlite3.ProgrammingError" => "sqlite3.ProgrammingError",
        "sqlite3.NotSupportedError" => "sqlite3.NotSupportedError",
        "urllib.error.URLError" | "urllib.request.URLError" => "urllib.error.URLError",
        "urllib.error.HTTPError" | "urllib.request.HTTPError" => "urllib.error.HTTPError",
        "urllib.error.ContentTooShortError" => "urllib.error.ContentTooShortError",
        "http.client.HTTPException" => "http.client.HTTPException",
        "http.client.InvalidURL" => "http.client.InvalidURL",
        "http.client.UnknownProtocol" => "http.client.UnknownProtocol",
        "http.client.IncompleteRead" => "http.client.IncompleteRead",
        "http.client.LineTooLong" => "http.client.LineTooLong",
        "http.client.BadStatusLine" => "http.client.BadStatusLine",
        "http.client.RemoteDisconnected" => "http.client.RemoteDisconnected",
        "ssl.SSLError" => "ssl.SSLError",
        "ssl.SSLEOFError" => "ssl.SSLEOFError",
        "ssl.SSLCertVerificationError" => "ssl.SSLCertVerificationError",
        _ => return None,
    })
}

/// What `type()` calls a class that `socket` or `select` names differently
pub(super) fn shown_name(path: &str) -> Option<&'static str> {
    if path == "socket.socket" {
        return Some("socket");
    }
    if let Some(class) = ["Row", "Connection", "Cursor"].into_iter().find(|c| path.strip_prefix("sqlite3.") == Some(c)) {
        return Some(class);
    }
    if let Some((_, class, _)) = super::web::CLASSES.iter().find(|(full, ..)| *full == path) {
        return Some(class);
    }
    exception_name(path).map(|name| name.rsplit('.').next().unwrap_or(name))
}

/// Why another of `socket`'s constants, such as `SOCK_DGRAM`, is refused
pub(super) fn not_offered(path: &str) -> Option<String> {
    let name = path.strip_prefix("socket.")?;
    let number = name.starts_with(|c: char| c.is_ascii_uppercase()) && !name.contains(|c: char| c.is_ascii_lowercase());
    (number && constant(path).is_none()).then(|| format!("{path}; only TCP over IPv4 is offered"))
}

/// The numbers of `socket`; the ones that differ by system are the system's
pub(super) fn constant(path: &str) -> Option<E> {
    let name = path.strip_prefix("socket.")?;
    let known = matches!(
        name,
        "AF_INET" | "SOCK_STREAM" | "IPPROTO_TCP" | "TCP_NODELAY" | "SHUT_RD" | "SHUT_WR" | "SHUT_RDWR" | "SOMAXCONN"
            | "SOL_SOCKET" | "SO_REUSEADDR" | "SO_KEEPALIVE" | "SO_ERROR" | "SO_SNDBUF" | "SO_RCVBUF"
    );
    known.then(|| E::atom(format!("py::net::{name}"), Ty::Int))
}

impl Gen {
    /// A time limit in seconds, or `None`
    pub(super) fn seconds(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) => Ok(self.arg_as(a, &opt(Ty::Float))?.own()),
            None => Ok("None".to_string()),
        }
    }

    fn address_arg(&mut self, a: &Arg) -> R<String> {
        Ok(self.arg_as(a, &address())?.own())
    }

    /// A function of the `socket` or `select` module
    pub(super) fn network(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match path {
            "socket.socket" => {
                let slots = self.slots(g, path, &["family", "type", "proto"], 3)?;
                let family = self.int_or(slots[0], "py::net::AF_INET")?;
                let kind = self.int_or(slots[1], "py::net::SOCK_STREAM")?;
                let proto = self.int_or(slots[2], "0")?;
                E::atom(self.up(&format!("py::net::Socket::open({family}, {kind}, {proto})")), SOCKET)
            }
            "socket.create_connection" => {
                let slots = self.slots(g, path, &["address", "timeout"], 2)?;
                let to = self.address_arg(self.required(slots[0], g.offset)?)?;
                let limit = self.seconds(slots[1])?;
                E::atom(self.up(&format!("py::net::create_connection({to}, {limit})")), SOCKET)
            }
            "socket.create_server" => {
                let slots = self.slots(g, path, &["address", "family", "backlog"], 1)?;
                let at = self.address_arg(self.required(slots[0], g.offset)?)?;
                let family = self.int_or(slots[1], "py::net::AF_INET")?;
                let backlog = self.maybe_int(slots[2])?;
                E::atom(self.up(&format!("py::net::create_server({at}, {family}, {backlog})")), SOCKET)
            }
            "socket.gethostname" => {
                self.slots(g, path, &[], 0)?;
                E::atom(self.up("py::net::gethostname()"), Ty::Str)
            }
            "socket.gethostbyname" if g.named.is_empty() => {
                let slots = self.slots(g, path, &["hostname"], 1)?;
                let host = self.text_arg(self.required(slots[0], g.offset)?)?;
                E::atom(self.up(&format!("py::net::gethostbyname({host})")), Ty::Str)
            }
            "select.select" => return self.select(g),
            _ => return Ok(None),
        }))
    }

    /// `select.select`: each list that comes back holds what its own held
    fn select(&mut self, g: &Given) -> R<Option<E>> {
        if !g.named.is_empty() || !(3..=4).contains(&g.at.len()) || g.at.iter().any(|a| a.star) {
            return Ok(None);
        }
        let mut lists = Vec::new();
        let mut kinds = Vec::new();
        for a in &g.at[..3] {
            let empty = match a.written() {
                Some(Expr::List(l)) => l.elts.is_empty(),
                Some(Expr::Tuple(t)) => t.elts.is_empty(),
                _ => false,
            };
            let (items, ty) = if empty { ("std::iter::empty::<py::net::Socket>()".to_string(), SOCKET) } else { self.iter_arg(a)? };
            let socket = match self.full(&ty) {
                Ty::Native("socket") | Ty::Any | Ty::Unknown => true,
                Ty::Opt(inner) => *inner == SOCKET,
                _ => false,
            };
            if !socket {
                return self.no(g.offset, format!("select() on a value of type {}", self.show(&ty)));
            }
            lists.push(format!("{items}.collect()"));
            kinds.push(self.t.see(&ty));
        }
        let limit = self.seconds(g.at.get(3))?;
        let code = self.up(&format!("py::net::select({}, {limit})", lists.join(", ")));
        Ok(Some(E::atom(code, Ty::Tuple(kinds.into_iter().map(list).collect()))))
    }

    /// A method of a socket. As in Python, none of them takes a named argument
    pub(super) fn socket_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let takes = match name {
            "accept" | "close" | "fileno" | "gettimeout" | "getblocking" | "getsockname" | "getpeername" => 0,
            "bind" | "connect" | "connect_ex" | "listen" | "recv" | "send" | "sendall" | "shutdown" | "settimeout" | "setblocking" => 1,
            "getsockopt" => 2,
            "setsockopt" => 3,
            _ => return Ok(None),
        };
        // only `listen` may be given less
        let least = if name == "listen" { 0 } else { takes };
        if !g.named.is_empty() || g.at.iter().any(|a| a.star) || g.at.len() > takes || g.at.len() < least {
            return self.no(g.offset, format!("these arguments for socket.{name}()"));
        }
        let me = obj.head();
        let mut args = Vec::new();
        for (i, a) in g.at.iter().enumerate() {
            args.push(match name {
                "bind" | "connect" | "connect_ex" => self.address_arg(a)?,
                "listen" => format!("Some({})", self.int_or(Some(a), "0")?),
                "send" | "sendall" => self.bytes_like(a)?.by_ref(),
                "settimeout" => self.seconds(Some(a))?,
                "setblocking" => {
                    let made = self.arg(a, &Ty::Bool)?;
                    self.truth(&made)
                }
                // `setsockopt` of packed bytes is not offered
                _ => self.int_or(g.at.get(i), "0")?,
            });
        }
        if name == "listen" && args.is_empty() {
            args.push("None".to_string());
        }
        let call = format!("{me}.{name}({})", args.join(", "));
        let ty = match name {
            "accept" => Ty::Tuple(vec![SOCKET, address()]),
            "getsockname" | "getpeername" => address(),
            "connect_ex" | "send" | "getsockopt" | "fileno" => Ty::Int,
            "recv" => Ty::Bytes,
            "gettimeout" => opt(Ty::Float),
            "getblocking" => Ty::Bool,
            _ => Ty::None,
        };
        // these cannot fail
        let sure = matches!(name, "close" | "fileno" | "gettimeout" | "getblocking");
        Ok(Some(E::atom(if sure { call } else { self.up(&call) }, ty)))
    }
}
