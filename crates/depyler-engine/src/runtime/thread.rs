// The threads of a converted program: `threading`, `queue`, and the turn-taking
// behind them. Only one thread runs converted code at a time, as under CPython's
// global lock. A thread must hold the turn to touch any value (their reference
// counts are not atomic), and hands it over only in `release`/`park`.
#![allow(unsafe_code)]
use super::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as Order};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- turns ----

struct Turn {
    /// The ticket the next thread to ask gets, and the one that may run now
    next: u64,
    serving: u64,
    /// Counts changes a sleeping thread may be waiting for
    changes: u64,
}

static TURN: Mutex<Turn> = Mutex::new(Turn { next: 0, serving: 0, changes: 0 });
static MOVED: Condvar = Condvar::new();
static CHANGED: Condvar = Condvar::new();
static WAITING: AtomicUsize = AtomicUsize::new(0);
/// Threads started that have not ended, and those of them that are not daemons
static RUNNING: AtomicUsize = AtomicUsize::new(0);
static FOREGROUND: AtomicUsize = AtomicUsize::new(0);
static IDENTS: AtomicU64 = AtomicU64::new(1);
static NAMES: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
    static CURRENT: RefCell<Option<Thread>> = const { RefCell::new(None) };
}

fn turn() -> MutexGuard<'static, Turn> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Wait for the turn. First come, first served
pub fn acquire() {
    let mut t = turn();
    let mine = t.next;
    t.next += 1;
    WAITING.fetch_add(1, Order::SeqCst);
    while t.serving != mine {
        t = MOVED.wait(t).unwrap_or_else(|e| e.into_inner());
    }
    WAITING.fetch_sub(1, Order::SeqCst);
    SINCE.with(|s| s.set(Some(Instant::now())));
}

fn release() {
    turn().serving += 1;
    MOVED.notify_all();
}

/// Run something that may block, letting other threads run meanwhile. `f` must
/// not touch any value of the program
pub fn blocking<T>(f: impl FnOnce() -> T) -> T {
    release();
    let out = f();
    acquire();
    out
}

/// Called in every loop, so that a thread that never blocks still lets others run
pub fn tick() {
    if WAITING.load(Order::Relaxed) == 0 {
        return;
    }
    if SINCE.with(|s| s.get()).is_some_and(|since| since.elapsed() >= Duration::from_millis(5)) {
        release();
        acquire();
    }
}

/// Whether no other thread could run
pub fn alone() -> bool {
    RUNNING.load(Order::SeqCst) == 0
}

fn changed() {
    turn().changes += 1;
    CHANGED.notify_all();
}

/// Sleep until something changes or the time comes
fn park(end: Option<Instant>) {
    let mut t = turn();
    let seen = t.changes;
    t.serving += 1;
    MOVED.notify_all();
    while t.changes == seen {
        match end {
            None => t = CHANGED.wait(t).unwrap_or_else(|e| e.into_inner()),
            Some(end) => {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                t = CHANGED.wait_timeout(t, left).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
    }
    drop(t);
    acquire();
}

/// Tell sleeping threads to look again
pub fn announce() {
    changed();
}

/// Wait, however long it takes, for something another thread does
pub fn wait_for(ready: impl Fn() -> bool) {
    wait_until(None, ready);
}

/// Wait until `ready`, or until the time comes; says whether it was ready
fn wait_until(end: Option<Instant>, ready: impl Fn() -> bool) -> bool {
    loop {
        if ready() {
            return true;
        }
        if end.is_some_and(|end| Instant::now() >= end) {
            return false;
        }
        flush();
        park(end);
    }
}

fn after(seconds: Option<f64>) -> Option<Instant> {
    seconds.and_then(|s| Instant::now().checked_add(Duration::try_from_secs_f64(s.max(0.0)).ok()?))
}

// --------------------------------------------- what every thread shares ----

struct Carried<T>(T);
// SAFETY: what is carried is only touched by the thread that holds the turn, and
// taking and giving the turn orders those accesses
unsafe impl<T> Send for Carried<T> {}
unsafe impl<T> Sync for Carried<T> {}
impl<T> Carried<T> {
    fn open(self) -> T {
        self.0
    }
}

/// State that Python keeps once for the program, such as how `logging` is set up
pub struct Program<T: 'static>(std::sync::LazyLock<ProgramCell<T>, fn() -> ProgramCell<T>>);
pub struct ProgramCell<T>(T);
// SAFETY: as above, only the thread that holds the turn reaches it
unsafe impl<T> Send for ProgramCell<T> {}
unsafe impl<T> Sync for ProgramCell<T> {}
impl<T> ProgramCell<T> {
    pub const fn new(value: T) -> Self {
        ProgramCell(value)
    }
}
impl<T> Program<T> {
    pub const fn new(make: fn() -> ProgramCell<T>) -> Self {
        Program(std::sync::LazyLock::new(make))
    }
    pub fn with<R>(&'static self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.0 .0)
    }
}

type AtEnd = Box<dyn FnOnce() + Send>;
static AT_END: Mutex<Vec<AtEnd>> = Mutex::new(Vec::new());

/// Something to close when the program ends, as Python does
pub fn at_end(f: impl FnOnce() + Send + 'static) {
    AT_END.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(f));
}

/// A module-level variable of a program that has threads
pub struct Global<T>(super::Global<T>, AtomicBool);
// SAFETY: only the thread that holds the turn reaches it
unsafe impl<T> Sync for Global<T> {}

impl<T: Clone> Global<T> {
    pub const fn empty() -> Self {
        Global(super::Global::empty(), AtomicBool::new(false))
    }
}

impl<T: Clone + 'static> super::Place<T> for Global<T> {
    fn with_global<R>(&'static self, f: impl FnOnce(&super::Global<T>) -> R) -> R {
        f(&self.0)
    }
    fn keep(&'static self) {
        if !self.1.swap(true, Order::SeqCst) {
            at_end(move || self.0.clear());
        }
    }
}

/// The end of the main thread: wait for the others that are not daemons, then
/// close what the program still holds. The turn is never given back, so no
/// daemon thread runs again
pub fn finish() {
    wait_until(None, || FOREGROUND.load(Order::SeqCst) == 0);
    let kept = std::mem::take(&mut *AT_END.lock().unwrap_or_else(|e| e.into_inner()));
    kept.into_iter().for_each(|f| f());
    CURRENT.with(|c| c.borrow_mut().take());
}

// -------------------------------------------------------------- threads ----

type Work = Box<dyn FnOnce() -> Res<()>>;

struct State {
    ident: u64,
    name: RefCell<Str>,
    daemon: Cell<bool>,
    started: Cell<bool>,
    done: Cell<bool>,
    work: RefCell<Option<Work>>,
}

#[derive(Clone)]
pub struct Thread(Rc<State>);

/// `current_thread()`
pub fn current() -> Thread {
    CURRENT.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                let main = Thread::made(0, Str::from("MainThread"), false);
                main.0.started.set(true);
                main
            })
            .clone()
    })
}

pub fn active_count() -> i64 {
    RUNNING.load(Order::SeqCst) as i64 + 1
}

/// The thread of a `Thread` subclass, before its `__init__` says more
impl Default for Thread {
    fn default() -> Thread {
        let daemon = current().0.daemon.get();
        let name = Str::from(format!("Thread-{}", NAMES.fetch_add(1, Order::SeqCst)));
        Thread::made(IDENTS.fetch_add(1, Order::SeqCst), name, daemon)
    }
}

impl Thread {
    fn made(ident: u64, name: Str, daemon: bool) -> Thread {
        let (started, done) = (Cell::new(false), Cell::new(false));
        Thread(Rc::new(State { ident, name: RefCell::new(name), daemon: Cell::new(daemon), started, done, work: RefCell::new(None) }))
    }

    /// `Thread(target=..., name=..., daemon=...)`; `target` is the target's own name
    pub fn new(work: impl FnOnce() -> Res<()> + 'static, target: &str, name: Option<Str>, daemon: Option<bool>) -> Thread {
        let given = name.filter(|n| !n.is_empty());
        let daemon = daemon.unwrap_or_else(|| current().0.daemon.get());
        let name = given.unwrap_or_else(|| {
            let number = NAMES.fetch_add(1, Order::SeqCst);
            let of = if target.is_empty() { String::new() } else { format!(" ({target})") };
            Str::from(format!("Thread-{number}{of}"))
        });
        let thread = Thread::made(IDENTS.fetch_add(1, Order::SeqCst), name, daemon);
        *thread.0.work.borrow_mut() = Some(Box::new(work));
        thread
    }

    /// `super().__init__(name=..., daemon=...)`
    pub fn set_up(&self, name: Option<Str>, daemon: Option<bool>) {
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            self.set_name(name);
        }
        if let Some(daemon) = daemon {
            self.0.daemon.set(daemon);
        }
    }

    pub fn start(&self) -> Res<()> {
        let work = self.0.work.borrow_mut().take();
        self.begin(work.unwrap_or_else(|| Box::new(|| Ok(()))))
    }

    /// Start a subclass, whose `run` is only known now
    pub fn start_with(&self, work: impl FnOnce() -> Res<()> + 'static) -> Res<()> {
        self.begin(Box::new(work))
    }

    fn begin(&self, work: Work) -> Res<()> {
        if self.0.started.get() {
            return Err(Exc::new("RuntimeError", "threads can only be started once"));
        }
        self.0.started.set(true);
        let daemon = self.0.daemon.get();
        RUNNING.fetch_add(1, Order::SeqCst);
        if !daemon {
            FOREGROUND.fetch_add(1, Order::SeqCst);
        }
        let carried = Carried((self.clone(), work));
        let made = std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
            acquire();
            let run = std::panic::AssertUnwindSafe(|| {
                let (thread, work) = carried.open();
                CURRENT.with(|c| *c.borrow_mut() = Some(thread.clone()));
                if let Err(exc) = work() {
                    if !exc.is("SystemExit") {
                        flush();
                        let text = exc.py_str();
                        let sep = if text.is_empty() { "" } else { ": " };
                        let name = thread.name();
                        eprintln!("Exception in thread {name}:\nTraceback (most recent call last):\n{}{sep}{text}", exc.class());
                    }
                }
                // everything this thread still refers to is let go while it has the turn
                let _ = pending();
                forget_handled();
                CURRENT.with(|c| c.borrow_mut().take());
                flush();
                thread.0.done.set(true);
                if !thread.0.daemon.get() {
                    FOREGROUND.fetch_sub(1, Order::SeqCst);
                }
                RUNNING.fetch_sub(1, Order::SeqCst);
                drop(thread);
            });
            // a panic is the program stopping, not one thread
            if std::panic::catch_unwind(run).is_err() {
                std::process::exit(101);
            }
            changed();
            release();
        });
        made.map(drop).map_err(|_| Exc::new("RuntimeError", "can't start new thread"))
    }

    pub fn join(&self, limit: Option<f64>) -> Res<()> {
        if !self.0.started.get() {
            return Err(Exc::new("RuntimeError", "cannot join thread before it is started"));
        }
        if self.0.ident == current().0.ident {
            return Err(Exc::new("RuntimeError", "cannot join current thread"));
        }
        wait_until(after(limit), || self.0.done.get());
        Ok(())
    }

    /// `repr()`, as `Thread` writes it
    pub fn describe(&self, class: &str) -> String {
        let state = if !self.0.started.get() {
            "initial"
        } else if self.0.done.get() {
            "stopped"
        } else {
            "started"
        };
        let daemon = if self.daemon() { " daemon" } else { "" };
        let ident = if self.0.started.get() { format!(" {}", self.0.ident) } else { String::new() };
        format!("<{class}({}, {state}{daemon}{ident})>", self.name())
    }

    pub fn is_alive(&self) -> bool {
        self.0.started.get() && !self.0.done.get()
    }
    pub fn name(&self) -> Str {
        self.0.name.borrow().clone()
    }
    pub fn set_name(&self, name: Str) {
        let old = self.0.name.replace(name);
        drop(old);
    }
    pub fn daemon(&self) -> bool {
        self.0.daemon.get()
    }
    pub fn set_daemon(&self, daemon: bool) -> Res<()> {
        if self.0.started.get() {
            return Err(Exc::new("RuntimeError", "cannot set daemon status of active thread"));
        }
        self.0.daemon.set(daemon);
        Ok(())
    }
}

impl Object for Thread {
    fn class_name(&self) -> &'static str {
        "Thread"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Thread"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        self.describe(if self.0.ident == 0 { "_MainThread" } else { "Thread" })
    }
}

// ---------------------------------------------- locks, semaphores, events ----

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Reentrant,
    Counting,
    Bounded,
}

struct Held {
    kind: Kind,
    /// Times taken, or for a semaphore the places left
    count: Cell<i64>,
    most: i64,
    owner: Cell<u64>,
}

/// `Lock`, `RLock`, `Semaphore` and `BoundedSemaphore`
#[derive(Clone)]
pub struct Lock(Rc<Held>);

impl Lock {
    fn made(kind: Kind, count: i64) -> Lock {
        Lock(Rc::new(Held { kind, count: Cell::new(count), most: count, owner: Cell::new(0) }))
    }
    pub fn plain() -> Lock {
        Lock::made(Kind::Plain, 0)
    }
    pub fn reentrant() -> Lock {
        Lock::made(Kind::Reentrant, 0)
    }
    pub fn semaphore(value: i64, bounded: bool) -> Res<Lock> {
        if value < 0 {
            return Err(Exc::new("ValueError", "semaphore initial value must be >= 0"));
        }
        Ok(Lock::made(if bounded { Kind::Bounded } else { Kind::Counting }, value))
    }

    fn free(&self) -> bool {
        match self.0.kind {
            Kind::Plain => self.0.count.get() == 0,
            Kind::Reentrant => self.0.count.get() == 0 || self.0.owner.get() == current().0.ident,
            Kind::Counting | Kind::Bounded => self.0.count.get() > 0,
        }
    }

    /// `timeout` of -1 waits as long as it takes
    pub fn acquire(&self, block: bool, timeout: f64) -> Res<bool> {
        let forever = timeout == -1.0;
        if !block && !forever {
            return Err(Exc::new("ValueError", "can't specify a timeout for a non-blocking call"));
        }
        if !forever && timeout < 0.0 {
            return Err(Exc::new("ValueError", "timeout value must be a positive number"));
        }
        if !self.free() && (!block || !wait_until(after((!forever).then_some(timeout)), || self.free())) {
            return Ok(false);
        }
        match self.0.kind {
            Kind::Counting | Kind::Bounded => self.0.count.set(self.0.count.get() - 1),
            _ => {
                self.0.count.set(self.0.count.get() + 1);
                self.0.owner.set(current().0.ident);
            }
        }
        Ok(true)
    }

    pub fn release(&self) -> Res<()> {
        let count = self.0.count.get();
        let next = match self.0.kind {
            Kind::Plain if count == 0 => return Err(Exc::new("RuntimeError", "release unlocked lock")),
            Kind::Reentrant if count == 0 || self.0.owner.get() != current().0.ident => {
                return Err(Exc::new("RuntimeError", "cannot release un-acquired lock"))
            }
            Kind::Bounded if count >= self.0.most => return Err(Exc::new("ValueError", "Semaphore released too many times")),
            Kind::Plain | Kind::Reentrant => count - 1,
            Kind::Counting | Kind::Bounded => count + 1,
        };
        self.0.count.set(next);
        changed();
        Ok(())
    }

    pub fn locked(&self) -> bool {
        self.0.count.get() > 0
    }
}

/// Releases at the end of a `with` block
pub struct Releaser(pub Lock);
impl Drop for Releaser {
    fn drop(&mut self) {
        let _ = self.0.release();
    }
}

impl Object for Lock {
    fn class_name(&self) -> &'static str {
        match self.0.kind {
            Kind::Plain => "lock",
            Kind::Reentrant => "RLock",
            Kind::Counting => "Semaphore",
            Kind::Bounded => "BoundedSemaphore",
        }
    }
    fn classes(&self) -> &'static [&'static str] {
        &[]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}

#[derive(Clone, Default)]
pub struct Event(Rc<Cell<bool>>);

impl Event {
    pub fn new() -> Event {
        Event::default()
    }
    pub fn set(&self) {
        self.0.set(true);
        changed();
    }
    pub fn clear(&self) {
        self.0.set(false);
    }
    pub fn is_set(&self) -> bool {
        self.0.get()
    }
    pub fn wait(&self, limit: Option<f64>) -> bool {
        wait_until(after(limit), || self.0.get())
    }
}

impl Object for Event {
    fn class_name(&self) -> &'static str {
        "Event"
    }
    fn classes(&self) -> &'static [&'static str] {
        &[]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}

// ---------------------------------------------------------------- queue ----

struct Items {
    most: i64,
    items: RefCell<VecDeque<Value>>,
    unfinished: Cell<i64>,
}

/// `queue.Queue`
#[derive(Clone)]
pub struct Queue(Rc<Items>);

fn limit_of(timeout: Option<f64>) -> Res<Option<Instant>> {
    if timeout.is_some_and(|t| t < 0.0) {
        return Err(Exc::new("ValueError", "'timeout' must be a non-negative number"));
    }
    Ok(after(timeout))
}

impl Queue {
    pub fn new(most: i64) -> Queue {
        Queue(Rc::new(Items { most, items: RefCell::new(VecDeque::new()), unfinished: Cell::new(0) }))
    }
    pub fn qsize(&self) -> i64 {
        self.0.items.borrow().len() as i64
    }
    pub fn empty(&self) -> bool {
        self.qsize() == 0
    }
    pub fn full(&self) -> bool {
        self.0.most > 0 && self.qsize() >= self.0.most
    }
    pub fn put(&self, item: Value, block: bool, timeout: Option<f64>) -> Res<()> {
        if self.full() {
            let end = if block { limit_of(timeout)? } else { None };
            if !block || !wait_until(end, || !self.full()) {
                return Err(Exc::with_args("queue.Full", Vec::new()));
            }
        }
        self.0.items.borrow_mut().push_back(item);
        self.0.unfinished.set(self.0.unfinished.get() + 1);
        changed();
        Ok(())
    }
    pub fn get(&self, block: bool, timeout: Option<f64>) -> Res<Value> {
        if self.empty() {
            let end = if block { limit_of(timeout)? } else { None };
            if !block || !wait_until(end, || !self.empty()) {
                return Err(Exc::with_args("queue.Empty", Vec::new()));
            }
        }
        let item = self.0.items.borrow_mut().pop_front();
        changed();
        item.ok_or_else(|| Exc::with_args("queue.Empty", Vec::new()))
    }
    pub fn task_done(&self) -> Res<()> {
        if self.0.unfinished.get() <= 0 {
            return Err(Exc::new("ValueError", "task_done() called too many times"));
        }
        self.0.unfinished.set(self.0.unfinished.get() - 1);
        changed();
        Ok(())
    }
    pub fn join(&self) {
        wait_until(None, || self.0.unfinished.get() == 0);
    }
}

impl Object for Queue {
    fn class_name(&self) -> &'static str {
        "Queue"
    }
    fn classes(&self) -> &'static [&'static str] {
        &[]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}
