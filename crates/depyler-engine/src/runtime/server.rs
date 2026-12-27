// `socketserver` over TCP: the server's loop, and what a request handler holds.
use super::net::{self, Socket};
use super::thread::{self, Thread};
use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Makes the handler for one request and runs it
type Handle = Rc<dyn Fn(Socket, (Str, i64), Server) -> Res<()>>;

struct State {
    socket: Socket,
    address: (Str, i64),
    handle: Handle,
    threading: bool,
    daemon_threads: Cell<bool>,
    block_on_close: bool,
    stop: Cell<bool>,
    stopped: Cell<bool>,
    threads: RefCell<Vec<Thread>>,
}

#[derive(Clone)]
pub struct Server(Rc<State>);

/// `TCPServer.allow_reuse_address`, which a program may set for all servers
static REUSE: AtomicBool = AtomicBool::new(false);
pub fn set_reuse_default(on: bool) {
    REUSE.store(on, Relaxed);
}
pub fn reuse_default() -> bool {
    REUSE.load(Relaxed)
}

/// The class settings of a server
pub struct Settings {
    pub threading: bool,
    pub daemon_threads: bool,
    pub block_on_close: bool,
    pub reuse_address: bool,
    pub queue_size: i64,
}

impl Server {
    pub fn open(at: (Str, i64), settings: Settings, handle: impl Fn(Socket, (Str, i64), Server) -> Res<()> + 'static) -> Res<Server> {
        let socket = Socket::open(net::AF_INET, net::SOCK_STREAM, 0)?;
        if settings.reuse_address {
            socket.setsockopt(net::SOL_SOCKET, net::SO_REUSEADDR, 1)?;
        }
        socket.bind(at)?;
        let address = socket.getsockname()?;
        socket.listen(Some(settings.queue_size))?;
        Ok(Server(Rc::new(State {
            socket,
            address,
            handle: Rc::new(handle),
            threading: settings.threading,
            daemon_threads: Cell::new(settings.daemon_threads),
            block_on_close: settings.block_on_close,
            stop: Cell::new(false),
            stopped: Cell::new(false),
            threads: RefCell::new(Vec::new()),
        })))
    }

    pub fn server_address(&self) -> (Str, i64) {
        self.0.address.clone()
    }
    pub fn daemon_threads(&self) -> bool {
        self.0.daemon_threads.get()
    }
    pub fn set_daemon_threads(&self, daemon: bool) {
        self.0.daemon_threads.set(daemon);
    }

    pub fn serve_forever(&self, poll: f64) -> Res<()> {
        self.0.stopped.set(false);
        let served = self.serve(poll);
        self.0.stop.set(false);
        self.0.stopped.set(true);
        thread::announce();
        served
    }

    fn serve(&self, poll: f64) -> Res<()> {
        while !self.0.stop.get() {
            let ready = net::select(vec![self.0.socket.clone()], Vec::<Socket>::new(), Vec::<Socket>::new(), Some(poll))?;
            thread::tick();
            if self.0.stop.get() {
                break;
            }
            if ready.0.iter().next().is_none() {
                continue;
            }
            let Ok((request, client)) = self.0.socket.accept() else { continue };
            if !self.0.threading {
                self.answer(request, client)?;
                continue;
            }
            let server = self.clone();
            let work = move || server.answer(request, client);
            let thread = Thread::new(work, "process_request_thread", None, Some(self.daemon_threads()));
            thread.start()?;
            let old = {
                let mut threads = self.0.threads.borrow_mut();
                let (live, over): (Vec<Thread>, Vec<Thread>) = threads.drain(..).partition(Thread::is_alive);
                *threads = live;
                if !thread.daemon() {
                    threads.push(thread);
                }
                over
            };
            drop(old);
        }
        Ok(())
    }

    /// Handle one request, report what it raises, and close its connection
    fn answer(&self, request: Socket, client: (Str, i64)) -> Res<()> {
        let done = (self.0.handle)(request.clone(), client.clone(), self.clone());
        let mut leave = Ok(());
        if let Err(exc) = done {
            if exc.is("SystemExit") {
                leave = Err(exc);
            } else {
                flush();
                let line = "-".repeat(40);
                let text = exc.py_str();
                let sep = if text.is_empty() { "" } else { ": " };
                eprintln!(
                    "{line}\nException occurred during processing of request from ({}, {})\nTraceback (most recent call last):\n{}{sep}{text}\n{line}",
                    str_repr(&client.0),
                    client.1,
                    exc.class()
                );
            }
        }
        let _ = request.shutdown(net::SHUT_WR);
        request.close();
        leave
    }

    /// Stop `serve_forever`, and wait until it has stopped
    pub fn shutdown(&self) {
        self.0.stop.set(true);
        thread::wait_for(|| self.0.stopped.get());
    }

    pub fn server_close(&self) -> Res<()> {
        self.0.socket.close();
        let threads = std::mem::take(&mut *self.0.threads.borrow_mut());
        if self.0.block_on_close {
            for thread in threads {
                thread.join(None)?;
            }
        }
        Ok(())
    }
}

impl Object for Server {
    fn class_name(&self) -> &'static str {
        if self.0.threading { "ThreadingTCPServer" } else { "TCPServer" }
    }
    fn classes(&self) -> &'static [&'static str] {
        &[]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}

/// Closes the server at the end of a `with` block
pub struct Closer(pub Server);
impl Drop for Closer {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = self.0.server_close();
        }
    }
}

// ------------------------------------------------------------- handlers ----

/// `rfile` and `wfile` of a `StreamRequestHandler`
#[derive(Clone)]
pub struct Stream(Rc<(Socket, RefCell<Vec<u8>>)>);

impl Stream {
    fn new(socket: Socket) -> Stream {
        Stream(Rc::new((socket, RefCell::new(Vec::new()))))
    }

    /// Read more; false at the end of the stream
    fn fill(&self) -> Res<bool> {
        let more = self.0 .0.recv(8192)?;
        self.0 .1.borrow_mut().extend_from_slice(&more);
        Ok(!more.is_empty())
    }

    fn take(&self, count: usize) -> Bytes {
        let mut held = self.0 .1.borrow_mut();
        let count = count.min(held.len());
        Bytes::from(held.drain(..count).collect::<Vec<u8>>())
    }

    pub fn readline(&self, limit: i64) -> Res<Bytes> {
        let most = usize::try_from(limit).unwrap_or(usize::MAX);
        loop {
            let found = self.0 .1.borrow().iter().position(|b| *b == b'\n');
            if let Some(at) = found {
                return Ok(self.take((at + 1).min(most)));
            }
            if self.0 .1.borrow().len() >= most || !self.fill()? {
                return Ok(self.take(most));
            }
        }
    }

    pub fn read(&self, count: i64) -> Res<Bytes> {
        let most = usize::try_from(count).unwrap_or(usize::MAX);
        while self.0 .1.borrow().len() < most && self.fill()? {}
        Ok(self.take(most))
    }

    pub fn write(&self, data: &[u8]) -> Res<i64> {
        self.0 .0.sendall(data)?;
        Ok(data.len() as i64)
    }
}

impl Object for Stream {
    fn class_name(&self) -> &'static str {
        "SocketStream"
    }
    fn classes(&self) -> &'static [&'static str] {
        &[]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}

struct Request {
    socket: Socket,
    client: (Str, i64),
    server: Server,
    stream: Stream,
}

/// What `BaseRequestHandler.__init__` sets on the handler
#[derive(Default)]
pub struct Handler(std::cell::OnceCell<Request>);

impl Handler {
    pub fn set_up(&self, socket: Socket, client: (Str, i64), server: Server) {
        let stream = Stream::new(socket.clone());
        let _ = self.0.set(Request { socket, client, server, stream });
    }
    fn held(&self) -> &Request {
        self.0.get().expect("a request handler is only made by its server")
    }
    pub fn request(&self) -> Socket {
        self.held().socket.clone()
    }
    pub fn client_address(&self) -> (Str, i64) {
        self.held().client.clone()
    }
    pub fn server(&self) -> Server {
        self.held().server.clone()
    }
    pub fn stream(&self) -> Stream {
        self.held().stream.clone()
    }
}
