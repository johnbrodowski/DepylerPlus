//! Python's `threading`, `queue` and `socketserver`: which calls
//! `runtime/thread.rs` and `runtime/server.rs` answer
use super::builtins::Given;
use super::call::Arg;
use super::expr::typed;
use super::*;
use rustpython_parser::ast::{self, Expr, Ranged};

const THREAD: Ty = Ty::Native("thread");
const SERVER: Ty = Ty::Native("server");

fn address() -> Ty {
    Ty::Tuple(vec![Ty::Str, Ty::Int])
}

/// A name standing for a value worked out beforehand
fn stand_in(name: &str, like: &Expr) -> Expr {
    Expr::Name(ast::ExprName { range: like.range(), id: ast::Identifier::new(name), ctx: ast::ExprContext::Load })
}

impl Gen {
    /// The program can have more than one thread
    pub(super) fn threaded(&self) -> bool {
        let used = ["threading", "socketserver", "queue"];
        self.m.imports.values().any(|p| used.contains(&p.split('.').next().unwrap_or("")))
    }

    /// A class attribute of `socketserver`'s classes, set at module level
    pub(super) fn server_default(&self, target: X) -> bool {
        let found = self.path(target).unwrap_or_default();
        found == "socketserver.TCPServer.allow_reuse_address"
    }

    fn truth_or_true(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) => {
                let made = self.arg(a, &Ty::Bool)?;
                Ok(self.truth(&made))
            }
            None => Ok("true".to_string()),
        }
    }

    /// `name=`, a text of the thread's own
    fn name_arg(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) if !a.written().is_some_and(is_none) => Ok(format!("Some({})", self.arg_as(a, &Ty::Str)?.own())),
            _ => Ok("None".to_string()),
        }
    }

    /// `daemon=`, where `None` means the same as not saying
    fn daemon_arg(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) => Ok(self.arg_as(a, &opt(Ty::Bool))?.own()),
            None => Ok("None".to_string()),
        }
    }

    /// A function or constructor of `threading`, `queue` or `socketserver`
    pub(super) fn threading(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        let native = |code: String, kind: &'static str| E::atom(code, Ty::Native(kind));
        Ok(Some(match path {
            "threading.Thread" => return self.new_thread(g).map(Some),
            "threading.Lock" | "threading.RLock" => {
                self.slots(g, path, &[], 0)?;
                let which = if path.ends_with("RLock") { "reentrant" } else { "plain" };
                native(format!("py::thread::Lock::{which}()"), "lock")
            }
            "threading.Semaphore" | "threading.BoundedSemaphore" => {
                let slots = self.slots(g, path, &["value"], 1)?;
                let value = self.int_or(slots[0], "1")?;
                let bounded = path.contains("Bounded");
                native(self.up(&format!("py::thread::Lock::semaphore({value}, {bounded})")), "lock")
            }
            "threading.Event" => {
                self.slots(g, path, &[], 0)?;
                native("py::thread::Event::new()".to_string(), "event")
            }
            "threading.current_thread" => {
                self.slots(g, path, &[], 0)?;
                native("py::thread::current()".to_string(), "thread")
            }
            "threading.active_count" => {
                self.slots(g, path, &[], 0)?;
                E::atom("py::thread::active_count()", Ty::Int)
            }
            "threading.Thread.__init__" => {
                let Some(me) = g.at.first() else { return Ok(None) };
                let me = self.arg(me, &Ty::Unknown)?;
                let Ty::Class(c) = self.t.see(&me.ty) else { return Ok(None) };
                if self.class(c).library != Some("thread") || g.at.len() > 1 {
                    return Ok(None);
                }
                return self.thread_set_up(&me, g).map(Some);
            }
            "queue.Queue" => {
                let slots = self.slots(g, path, &["maxsize"], 1)?;
                let most = self.int_or(slots[0], "0")?;
                native(format!("py::thread::Queue::new({most})"), "queue")
            }
            "socketserver.TCPServer" | "socketserver.ThreadingTCPServer" => {
                let threading = path.ends_with("ThreadingTCPServer");
                let settings = ServerClass { threading, ..ServerClass::default() };
                return self.new_server(&settings, path, g).map(Some);
            }
            _ => return Ok(None),
        }))
    }

    /// `super().__init__(name=..., daemon=...)` in a `Thread` subclass
    pub(super) fn thread_set_up(&mut self, me: &E, g: &Given) -> R<E> {
        if g.at.iter().any(|a| a.star) || g.named.iter().any(|a| !matches!(a.name.as_deref(), Some("name" | "daemon"))) {
            return self.no(g.offset, "a Thread subclass that passes anything but name and daemon to Thread");
        }
        let name = self.name_arg(g.named("name"))?;
        let daemon = self.daemon_arg(g.named("daemon"))?;
        Ok(E::atom(format!("{}.__library().set_up({name}, {daemon})", me.head()), Ty::None))
    }

    /// `Thread(target=..., args=..., kwargs=...)`. The arguments are worked out
    /// now; the call to the target is written into the thread's closure
    fn new_thread(&mut self, g: &Given) -> R<E> {
        let names = ["group", "target", "name", "args", "kwargs", "daemon"];
        let slots = self.slots(g, "threading.Thread", &names, 5)?;
        let written = |a: Option<&Arg>| a.and_then(Arg::written).filter(|e| !is_none(e));
        if written(slots[0]).is_some() {
            return self.no(g.offset, "a thread group");
        }
        let name = self.name_arg(slots[2])?;
        let daemon = self.daemon_arg(slots[5])?;
        let target = written(slots[1]);
        let positional: Vec<X> = match written(slots[3]) {
            None => Vec::new(),
            Some(Expr::Tuple(t)) => t.elts.iter().collect(),
            Some(Expr::List(t)) => t.elts.iter().collect(),
            Some(e) => return self.no(at(e), "thread args that are not written out as a tuple"),
        };
        let mut keywords: Vec<(&'static str, X)> = Vec::new();
        match written(slots[4]) {
            None => {}
            Some(Expr::Dict(d)) => {
                for (k, v) in d.keys.iter().zip(&d.values) {
                    match k.as_ref().and_then(text) {
                        Some(k) => keywords.push((k, v)),
                        None => return self.no(g.offset, "thread kwargs whose names are not written out"),
                    }
                }
            }
            Some(e) => return self.no(at(e), "thread kwargs that are not written out as a dict"),
        }
        let Some(target) = target else {
            let code = format!("py::thread::Thread::new(|| Ok(()), \"\", {name}, {daemon})");
            return Ok(E::atom(code, THREAD));
        };

        let mut lets = String::new();
        let mut layer = HashMap::new();
        // what the target is, and what is kept from now for it
        let (shown, kept_self, function) = match target {
            Expr::Name(n) => {
                let id = n.id.as_str();
                let nested = self.owner(id).is_some_and(|f| self.m.funcs[f].nested.contains_key(id));
                let keep = self.is_variable(id) && !nested;
                (id.to_string(), keep.then_some(target), None)
            }
            Expr::Attribute(a) => {
                let module = self.path(target).is_some();
                let class = name_of(&a.value).is_some_and(|n| self.m.class_ids.contains_key(n));
                (a.attr.to_string(), (!module && !class).then_some(&*a.value), Some(a))
            }
            _ => return self.no(at(target), "a thread target that is not a function or a method"),
        };
        let mut func = target;
        let mut values: Vec<X> = positional.clone();
        values.extend(keywords.iter().map(|(_, v)| *v));
        if let Some(kept) = kept_self {
            values.insert(0, kept);
        }
        let mut names_now = Vec::new();
        for value in &values {
            let made = self.value(value)?;
            let code = self.temp("given");
            // named for the expression, so every pass gives it the same name
            let name = format!("__given{:x}", *value as *const Expr as usize);
            lets.push_str(&format!("let {code} = {};\n", made.own()));
            layer.insert(name.clone(), (code, made.ty));
            names_now.push(name);
        }
        let mut names_now = names_now.into_iter();
        if kept_self.is_some() {
            let name = names_now.next().unwrap_or_default();
            func = match function {
                Some(a) => {
                    let value = Box::new(stand_in(&name, &a.value));
                    self.made_up(target, Expr::Attribute(ast::ExprAttribute { value, ..a.clone() }))
                }
                None => self.made_up(target, stand_in(&name, target)),
            };
        }
        let args: Vec<Expr> = names_now.by_ref().take(positional.len()).zip(&positional).map(|(n, e)| stand_in(&n, e)).collect();
        let keywords: Vec<ast::Keyword> = names_now
            .zip(&keywords)
            .map(|(n, (key, e))| ast::Keyword { range: e.range(), arg: Some(ast::Identifier::new(*key)), value: stand_in(&n, e) })
            .collect();
        let call = ast::ExprCall { range: target.range(), func: Box::new(func.clone()), args, keywords };
        // the same tree for every pass, so that what is learned about it stays
        let call = self.made_up(func, Expr::Call(call));
        let captured = match func {
            Expr::Name(n) if kept_self.is_none() => vec![n.id.to_string()],
            Expr::Attribute(a) if kept_self.is_none() => crate::model::names_in(&a.value),
            _ => Vec::new(),
        };
        self.cx.layers.push(layer);
        let made = self.capture(&captured, |g| {
            // nothing around the constructor catches what the thread raises
            let frames = std::mem::take(&mut g.cx.frames);
            let body = g.in_closure(|g| g.value(call));
            g.cx.frames = frames;
            body
        });
        self.cx.layers.pop();
        let (body, clones) = made?;
        let code = format!(
            "{{\n{lets}{clones}py::thread::Thread::new(move || -> py::Res<()> {{\nlet _ = {};\nOk(())\n}}, {shown:?}, {name}, {daemon})\n}}",
            body.code
        );
        Ok(E::atom(code, THREAD))
    }

    /// An expression that is not in the program, made once for `origin`
    fn made_up(&mut self, origin: X, expr: Expr) -> X {
        let key = (origin as *const Expr as usize, std::mem::discriminant(&expr));
        self.made_up.entry(key).or_insert_with(|| Box::leak(Box::new(expr)))
    }

    /// Start a `Thread` subclass, whose `run` is found on the object
    pub(super) fn start_subclass(&mut self, obj: &E, class: usize, offset: u32) -> R<E> {
        let me = self.temp("running");
        let run = match self.method(class, "run") {
            Some(id) => {
                let frames = std::mem::take(&mut self.cx.frames);
                let made = self.in_closure(|g| {
                    let this = E::place(me.clone(), Ty::Class(class));
                    g.call_method(this, class, "run", id, Vec::new(), offset)
                });
                self.cx.frames = frames;
                format!("let _ = {};\n", made?.code)
            }
            None => String::new(),
        };
        let code = format!(
            "{{\nlet {me} = {};\nlet work = {me}.clone();\n{me}.__library().start_with(move || -> py::Res<()> {{\nlet {me} = work;\n{run}Ok(())\n}})\n}}",
            obj.own()
        );
        Ok(E::atom(self.up(&code), Ty::None))
    }

    /// A method of one of the values made above
    pub(super) fn threading_method(&mut self, obj: &E, kind: &str, name: &str, g: &Given) -> R<Option<E>> {
        let me = obj.head();
        let what = format!("{kind}.{name}");
        let none = |code: String| E::atom(code, Ty::None);
        let yes = |code: String| E::atom(code, Ty::Bool);
        Ok(Some(match (kind, name) {
            ("thread", "start") => {
                self.slots(g, &what, &[], 0)?;
                none(self.up(&format!("{me}.start()")))
            }
            ("thread", "join") => {
                let slots = self.slots(g, &what, &["timeout"], 1)?;
                let limit = self.seconds(slots[0])?;
                none(self.up(&format!("{me}.join({limit})")))
            }
            ("thread", "is_alive") | ("event", "is_set") | ("lock", "locked") | ("queue", "empty" | "full") => {
                self.slots(g, &what, &[], 0)?;
                yes(format!("{me}.{name}()"))
            }
            ("lock", "acquire") => {
                let slots = self.slots(g, &what, &["blocking", "timeout"], 2)?;
                let block = self.truth_or_true(slots[0])?;
                let limit = match slots[1] {
                    Some(a) => typed(&self.arg_as(a, &Ty::Float)?),
                    None => "-1.0".to_string(),
                };
                yes(self.up(&format!("{me}.acquire({block}, {limit})")))
            }
            ("lock", "release") => {
                self.slots(g, &what, &[], 0)?;
                none(self.up(&format!("{me}.release()")))
            }
            ("event", "set" | "clear") | ("queue", "join") => {
                self.slots(g, &what, &[], 0)?;
                none(format!("{me}.{name}()"))
            }
            ("event", "wait") => {
                let slots = self.slots(g, &what, &["timeout"], 1)?;
                let limit = self.seconds(slots[0])?;
                yes(format!("{me}.wait({limit})"))
            }
            ("queue", "qsize") => {
                self.slots(g, &what, &[], 0)?;
                E::atom(format!("{me}.qsize()"), Ty::Int)
            }
            ("queue", "task_done") => {
                self.slots(g, &what, &[], 0)?;
                none(self.up(&format!("{me}.task_done()")))
            }
            ("queue", "put" | "put_nowait") => {
                let most = if name == "put" { 3 } else { 1 };
                let names = ["item", "block", "timeout"];
                let slots = self.slots(g, &what, &names[..most], most)?;
                let item = self.arg_as(self.required(slots[0], g.offset)?, &Ty::Any)?.own();
                let block = if name == "put" { self.truth_or_true(slots.get(1).copied().flatten())? } else { "false".to_string() };
                let limit = self.seconds(slots.get(2).copied().flatten())?;
                none(self.up(&format!("{me}.put({item}, {block}, {limit})")))
            }
            ("queue", "get" | "get_nowait") => {
                let most = if name == "get" { 2 } else { 0 };
                let slots = self.slots(g, &what, &["block", "timeout"][..most], most)?;
                let block = if name == "get" { self.truth_or_true(slots[0])? } else { "false".to_string() };
                let limit = self.seconds(slots.get(1).copied().flatten())?;
                E::atom(self.up(&format!("{me}.get({block}, {limit})")), Ty::Any)
            }
            ("server", "serve_forever") => {
                let slots = self.slots(g, &what, &["poll_interval"], 1)?;
                let poll = match slots[0] {
                    Some(a) => typed(&self.arg_as(a, &Ty::Float)?),
                    None => "0.5".to_string(),
                };
                none(self.up(&format!("{me}.serve_forever({poll})")))
            }
            ("server", "shutdown") => {
                self.slots(g, &what, &[], 0)?;
                none(format!("{me}.shutdown()"))
            }
            ("server", "server_close") => {
                self.slots(g, &what, &[], 0)?;
                none(self.up(&format!("{me}.server_close()")))
            }
            ("stream", "readline" | "read") => {
                let slots = self.slots(g, &what, &["size"], 1)?;
                let size = self.int_or(slots[0], "-1")?;
                E::atom(self.up(&format!("{me}.{name}({size})")), Ty::Bytes)
            }
            ("stream", "write") => {
                let slots = self.slots(g, &what, &["data"], 1)?;
                let data = self.arg_as(self.required(slots[0], g.offset)?, &Ty::Bytes)?.by_ref();
                E::atom(self.up(&format!("{me}.write({data})")), Ty::Int)
            }
            // what is written goes out at once, and the server closes the socket
            ("stream", "flush" | "close") => {
                self.slots(g, &what, &[], 0)?;
                none("()".to_string())
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn threading_attribute(&mut self, obj: &E, kind: &str, name: &str) -> Option<E> {
        let me = obj.head();
        Some(match (kind, name) {
            ("thread", "name") => E::atom(format!("{me}.name()"), Ty::Str),
            ("thread", "daemon") | ("server", "daemon_threads") => E::atom(format!("{me}.{name}()"), Ty::Bool),
            ("server", "server_address") => E::atom(format!("{me}.server_address()"), address()),
            _ => return None,
        })
    }

    /// `thread.daemon = ...` and the like
    pub(super) fn set_threading(&mut self, me: &str, kind: &str, name: &str, value: E, offset: u32) -> R<String> {
        Ok(match (kind, name) {
            ("thread", "daemon") => {
                let value = self.coerce(value, &Ty::Bool)?;
                format!("{};", self.up(&format!("{me}.set_daemon({})", value.own())))
            }
            ("thread", "name") => {
                let value = self.coerce(value, &Ty::Str)?;
                format!("{me}.set_name({});", value.own())
            }
            ("server", "daemon_threads") => {
                let value = self.coerce(value, &Ty::Bool)?;
                format!("{me}.set_daemon_threads({});", value.own())
            }
            _ => return self.no(offset, format!("setting {name} on a {kind}")),
        })
    }

    /// What a request handler or a thread subclass gets from its library base
    pub(super) fn inherited_attribute(&mut self, obj: &E, class: usize, name: &str) -> Option<E> {
        let base = format!("{}.__library()", obj.head());
        match (self.class(class).library?, name) {
            ("thread", "name" | "daemon") => self.threading_attribute(&E::atom(base, THREAD), "thread", name),
            ("handler" | "stream", "request") => Some(E::atom(format!("{base}.request()"), Ty::Native("socket"))),
            ("handler" | "stream", "client_address") => Some(E::atom(format!("{base}.client_address()"), address())),
            ("handler" | "stream", "server") => Some(E::atom(format!("{base}.server()"), SERVER)),
            ("stream", "rfile" | "wfile") => Some(E::atom(format!("{base}.stream()"), Ty::Native("stream"))),
            _ => None,
        }
    }

    /// `TCPServer(address, Handler)`, or a subclass with settings of its own
    pub(super) fn new_server(&mut self, settings: &ServerClass, path: &str, g: &Given) -> R<E> {
        let slots = self.slots(g, path, &["server_address", "RequestHandlerClass"], 2)?;
        let to = self.required(slots[0], g.offset)?;
        let to = self.arg_as(to, &address())?.own();
        let handler = self.required(slots[1], g.offset)?.written().and_then(name_of);
        let found = handler.and_then(|n| self.m.class_ids.get(n).copied());
        let Some(class) = found.filter(|c| matches!(self.class(*c).library, Some("handler" | "stream"))) else {
            return self.no(g.offset, "a server whose handler is not a request handler class named here");
        };
        // the server calls these, on a handler it has just made
        let frames = std::mem::take(&mut self.cx.frames);
        let steps = self.in_closure(|gen| {
            let mut steps = Vec::new();
            for step in ["setup", "handle", "finish"] {
                steps.push(match gen.method(class, step) {
                    Some(id) => {
                        let this = E::place("handler", Ty::Class(class));
                        format!("let _ = {};\n", gen.call_method(this, class, step, id, Vec::new(), g.offset)?.code)
                    }
                    None => String::new(),
                });
            }
            Ok(steps)
        });
        self.cx.frames = frames;
        let steps = steps?;
        let (setup, handle, finish) = (&steps[0], &steps[1], &steps[2]);
        let kind = self.rust(&Ty::Class(class));
        self.constructed.insert(class);
        let reuse = settings.reuse_address.map_or("py::server::reuse_default()".to_string(), |r| r.to_string());
        let code = format!(
            "py::server::Server::open({to}, py::server::Settings {{ threading: {}, daemon_threads: {}, block_on_close: {}, reuse_address: {reuse}, queue_size: {} }}, |request, client, server| -> py::Res<()> {{\n\
let handler = {kind}::blank({class});\nhandler.__library().set_up(request, client, server);\n\
{setup}let done = (|| -> py::Res<()> {{\n{handle}Ok(())\n}})();\n{finish}done\n}})",
            settings.threading, settings.daemon_threads, settings.block_on_close, settings.queue_size
        );
        Ok(E::atom(self.up(&code), SERVER))
    }
}
