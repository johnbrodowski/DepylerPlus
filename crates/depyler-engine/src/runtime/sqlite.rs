// `sqlite3`: databases, by way of the SQLite library the computer has
use super::*;
use std::cell::Cell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering as Order};
use std::sync::{Mutex, OnceLock};

// --------------------------------------------------- the system library ----

#[cfg(windows)]
fn symbol(name: &CStr) -> Option<*mut c_void> {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: usize, flags: u32) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    static LIBRARY: OnceLock<usize> = OnceLock::new();
    // looked for in the system's own folder only
    let library = *LIBRARY.get_or_init(|| {
        let name: Vec<u16> = "winsqlite3.dll\0".encode_utf16().collect();
        // SAFETY: the name ends in a zero
        unsafe { LoadLibraryExW(name.as_ptr(), 0, 0x800) as usize }
    });
    // SAFETY: the library stays loaded, and the name ends in a zero
    let found = if library == 0 { std::ptr::null_mut() } else { unsafe { GetProcAddress(library as *mut c_void, name.as_ptr()) } };
    (!found.is_null()).then_some(found)
}

#[cfg(unix)]
fn symbol(name: &CStr) -> Option<*mut c_void> {
    extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    static LIBRARY: OnceLock<usize> = OnceLock::new();
    let library = *LIBRARY.get_or_init(|| {
        let names = [c"libsqlite3.so.0", c"libsqlite3.so", c"libsqlite3.dylib", c"/usr/lib/libsqlite3.dylib"];
        // SAFETY: the names end in a zero; 2 is RTLD_NOW
        names.iter().map(|name| unsafe { dlopen(name.as_ptr(), 2) } as usize).find(|found| *found != 0).unwrap_or(0)
    });
    // SAFETY: the library stays loaded, and the name ends in a zero
    let found = if library == 0 { std::ptr::null_mut() } else { unsafe { dlsym(library as *mut c_void, name.as_ptr()) } };
    (!found.is_null()).then_some(found)
}

type Db = *mut c_void;
type Stmt = *mut c_void;

macro_rules! library {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Library { $($name: unsafe extern "system" fn($($arg),*) $(-> $ret)?),* }
        fn load() -> Option<Library> {
            Some(Library { $($name: {
                let name = CString::new(concat!("sqlite3_", stringify!($name))).ok()?;
                // SAFETY: this is how SQLite declares the function of that name
                unsafe { std::mem::transmute::<*mut c_void, unsafe extern "system" fn($($arg),*) $(-> $ret)?>(symbol(&name)?) }
            }),* })
        }
    };
}
library! {
    open_v2(*const c_char, *mut Db, c_int, *const c_char) -> c_int;
    close_v2(Db) -> c_int;
    busy_timeout(Db, c_int) -> c_int;
    errcode(Db) -> c_int;
    errmsg(Db) -> *const c_char;
    extended_errcode(Db) -> c_int;
    errstr(c_int) -> *const c_char;
    get_autocommit(Db) -> c_int;
    total_changes(Db) -> c_int;
    changes(Db) -> c_int;
    last_insert_rowid(Db) -> i64;
    next_stmt(Db, Stmt) -> Stmt;
    prepare_v2(Db, *const c_char, c_int, *mut Stmt, *mut *const c_char) -> c_int;
    step(Stmt) -> c_int;
    reset(Stmt) -> c_int;
    finalize(Stmt) -> c_int;
    stmt_readonly(Stmt) -> c_int;
    stmt_busy(Stmt) -> c_int;
    data_count(Stmt) -> c_int;
    bind_parameter_count(Stmt) -> c_int;
    bind_parameter_name(Stmt, c_int) -> *const c_char;
    bind_null(Stmt, c_int) -> c_int;
    bind_int64(Stmt, c_int, i64) -> c_int;
    bind_double(Stmt, c_int, f64) -> c_int;
    bind_text(Stmt, c_int, *const u8, c_int, isize) -> c_int;
    bind_blob(Stmt, c_int, *const u8, c_int, isize) -> c_int;
    column_count(Stmt) -> c_int;
    column_name(Stmt, c_int) -> *const c_char;
    column_type(Stmt, c_int) -> c_int;
    column_int64(Stmt, c_int) -> i64;
    column_double(Stmt, c_int) -> f64;
    column_text(Stmt, c_int) -> *const u8;
    column_blob(Stmt, c_int) -> *const u8;
    column_bytes(Stmt, c_int) -> c_int;
}

fn library() -> Res<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY.get_or_init(load).as_ref().ok_or_else(|| Exc::new("ImportError", "this computer has no SQLite library to load"))
}

const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
/// Tells SQLite to keep a copy of the text or bytes it is given
const COPY: isize = -1;

fn text_at(at: *const c_char) -> String {
    if at.is_null() {
        return String::new();
    }
    // SAFETY: SQLite's texts end in a zero
    unsafe { CStr::from_ptr(at) }.to_string_lossy().into_owned()
}

/// What SQLite says went wrong, as the exception Python makes of it
fn failure(api: &Library, db: Db, code: c_int) -> Exc {
    // SAFETY: `db` is open, or null where opening it ran out of memory
    let (last, words) = unsafe {
        let last = if db.is_null() { code } else { (api.errcode)(db) };
        if last & 0xff == OK || db.is_null() { (code, text_at((api.errstr)(code))) } else { (last, text_at((api.errmsg)(db))) }
    };
    let class = match last & 0xff {
        2 | 12 => "sqlite3.InternalError",
        1 | 3..=6 | 8..=10 | 13..=17 => "sqlite3.OperationalError",
        18 => "sqlite3.DataError",
        19 | 20 => "sqlite3.IntegrityError",
        21 | 25 => "sqlite3.InterfaceError",
        _ => "sqlite3.DatabaseError",
    };
    // SAFETY: as above
    let full = if db.is_null() || last != unsafe { (api.errcode)(db) } { last } else { unsafe { (api.extended_errcode)(db) } };
    let name = ERRORS.iter().find(|(code, _)| *code == full).map_or("unknown".to_string(), |(_, name)| format!("SQLITE_{name}"));
    Exc::with_parts(class, vec![Value::Str(Str::from(words))], (Value::Int(full as i64), Value::Str(Str::from(name))))
}

/// What SQLite calls its errors, without the `SQLITE_` in front
const ERRORS: &[(c_int, &str)] = &[
    (1, "ERROR"), (2, "INTERNAL"), (3, "PERM"), (4, "ABORT"), (5, "BUSY"), (6, "LOCKED"), (7, "NOMEM"), (8, "READONLY"),
    (9, "INTERRUPT"), (10, "IOERR"), (11, "CORRUPT"), (12, "NOTFOUND"), (13, "FULL"), (14, "CANTOPEN"), (15, "PROTOCOL"),
    (16, "EMPTY"), (17, "SCHEMA"), (18, "TOOBIG"), (19, "CONSTRAINT"), (20, "MISMATCH"), (21, "MISUSE"), (22, "NOLFS"),
    (23, "AUTH"), (24, "FORMAT"), (25, "RANGE"), (26, "NOTADB"), (27, "NOTICE"), (28, "WARNING"), (257, "ERROR_MISSING_COLLSEQ"),
    (261, "BUSY_RECOVERY"), (262, "LOCKED_SHAREDCACHE"), (264, "READONLY_RECOVERY"), (266, "IOERR_READ"), (267, "CORRUPT_VTAB"),
    (270, "CANTOPEN_NOTEMPDIR"), (275, "CONSTRAINT_CHECK"), (279, "AUTH_USER"), (283, "NOTICE_RECOVER_WAL"),
    (284, "WARNING_AUTOINDEX"), (513, "ERROR_RETRY"), (516, "ABORT_ROLLBACK"), (517, "BUSY_SNAPSHOT"), (518, "LOCKED_VTAB"),
    (520, "READONLY_CANTLOCK"), (522, "IOERR_SHORT_READ"), (523, "CORRUPT_SEQUENCE"), (526, "CANTOPEN_ISDIR"),
    (531, "CONSTRAINT_COMMITHOOK"), (539, "NOTICE_RECOVER_ROLLBACK"), (769, "ERROR_SNAPSHOT"), (773, "BUSY_TIMEOUT"),
    (776, "READONLY_ROLLBACK"), (778, "IOERR_WRITE"), (779, "CORRUPT_INDEX"), (782, "CANTOPEN_FULLPATH"),
    (787, "CONSTRAINT_FOREIGNKEY"), (1032, "READONLY_DBMOVED"), (1034, "IOERR_FSYNC"), (1038, "CANTOPEN_CONVPATH"),
    (1043, "CONSTRAINT_FUNCTION"), (1288, "READONLY_CANTINIT"), (1290, "IOERR_DIR_FSYNC"), (1294, "CANTOPEN_DIRTYWAL"),
    (1299, "CONSTRAINT_NOTNULL"), (1544, "READONLY_DIRECTORY"), (1546, "IOERR_TRUNCATE"), (1550, "CANTOPEN_SYMLINK"),
    (1555, "CONSTRAINT_PRIMARYKEY"), (1802, "IOERR_FSTAT"), (1811, "CONSTRAINT_TRIGGER"), (2058, "IOERR_UNLOCK"),
    (2067, "CONSTRAINT_UNIQUE"), (2314, "IOERR_RDLOCK"), (2323, "CONSTRAINT_VTAB"), (2570, "IOERR_DELETE"),
    (2579, "CONSTRAINT_ROWID"), (2826, "IOERR_BLOCKED"), (2835, "CONSTRAINT_PINNED"), (3082, "IOERR_NOMEM"),
    (3338, "IOERR_ACCESS"), (3594, "IOERR_CHECKRESERVEDLOCK"), (3850, "IOERR_LOCK"), (4106, "IOERR_CLOSE"),
    (4362, "IOERR_DIR_CLOSE"), (4618, "IOERR_SHMOPEN"), (4874, "IOERR_SHMSIZE"), (5130, "IOERR_SHMLOCK"), (5386, "IOERR_SHMMAP"),
    (5642, "IOERR_SEEK"), (5898, "IOERR_DELETE_NOENT"), (6154, "IOERR_MMAP"), (6410, "IOERR_GETTEMPPATH"),
    (6666, "IOERR_CONVPATH"), (6922, "IOERR_VNODE"), (7178, "IOERR_AUTH"), (7434, "IOERR_BEGIN_ATOMIC"),
    (7690, "IOERR_COMMIT_ATOMIC"), (7946, "IOERR_ROLLBACK_ATOMIC"), (8202, "IOERR_DATA"), (8458, "IOERR_CORRUPTFS"),
];

/// The text given to `execute` and the like
pub fn statement(method: &str, sql: &Value) -> Res<Str> {
    if let Value::Str(text) = sql {
        return Ok(text.clone());
    }
    let place = if method == "executescript" { "argument" } else { "argument 1" };
    let kind = match sql {
        Value::None => "None".to_string(),
        Value::Obj(v) => v.class_name().to_string(),
        _ => sql.type_repr(),
    };
    Err(Exc::new("TypeError", &format!("{method}() {place} must be str, not {kind}")))
}

fn misused(text: &str) -> Exc {
    Exc::new("sqlite3.ProgrammingError", text)
}

/// The databases that are open, for closing them when the program ends
static OPEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// Set once that is done: nothing may be given to SQLite any more
static ENDED: AtomicBool = AtomicBool::new(false);

fn open_list() -> std::sync::MutexGuard<'static, Vec<usize>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What is still open when the program ends is closed, so that changes that
/// were never committed are undone
fn close_all() {
    ENDED.store(true, Order::SeqCst);
    let Ok(api) = library() else { return };
    for db in std::mem::take(&mut *open_list()) {
        let db = db as Db;
        // SAFETY: each is still open, and nothing uses it or its statements
        // after `ENDED`
        unsafe {
            loop {
                let stmt = (api.next_stmt)(db, std::ptr::null_mut());
                if stmt.is_null() {
                    break;
                }
                (api.finalize)(stmt);
            }
            (api.close_v2)(db);
        }
    }
}

// ---------------------------------------------------------- connections ----

type RowMaker = Rc<dyn Fn(Cursor, Value) -> Res<Value>>;

/// What `row_factory` makes of each row
#[derive(Clone)]
pub enum Factory {
    Plain,
    Row,
    Call(RowMaker),
}

/// A statement that is ready to run, and whether it changes data
#[derive(Clone)]
struct Made {
    stmt: Stmt,
    changes: bool,
}

struct Conn {
    api: &'static Library,
    /// Null once closed
    db: Cell<Db>,
    factory: RefCell<Factory>,
    /// How transactions begin; `None` when the program begins its own
    isolation: Cell<Option<&'static str>>,
    /// The thread that may use it, unless any may
    thread: Option<std::thread::ThreadId>,
    /// Statements that are not in use, by their text
    spare: RefCell<std::collections::HashMap<String, Made>>,
}

impl Conn {
    fn drop_spare(&self) {
        for (_, made) in self.spare.borrow_mut().drain() {
            // SAFETY: nothing else has a statement that is in this table
            unsafe { (self.api.finalize)(made.stmt) };
        }
    }
    fn shut(&self) {
        let db = self.db.replace(std::ptr::null_mut());
        if db.is_null() || ENDED.load(Order::SeqCst) {
            return;
        }
        self.drop_spare();
        open_list().retain(|open| *open != db as usize);
        // SAFETY: it was open; SQLite waits for the statements still in use
        unsafe { (self.api.close_v2)(db) };
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.shut();
    }
}

/// `sqlite3.Connection`
#[derive(Clone)]
pub struct Connection(Rc<Conn>);

fn isolation(level: Option<Str>) -> Res<Option<&'static str>> {
    let Some(level) = level else { return Ok(None) };
    if level.as_bytes().contains(&0) {
        return Err(Exc::new("ValueError", "embedded null character"));
    }
    let known = ["", "DEFERRED", "IMMEDIATE", "EXCLUSIVE"];
    match known.into_iter().find(|k| k.eq_ignore_ascii_case(&level)) {
        Some(known) => Ok(Some(known)),
        None => Err(Exc::new("ValueError", "isolation_level string must be '', 'DEFERRED', 'IMMEDIATE', or 'EXCLUSIVE'")),
    }
}

/// `sqlite3.connect`
pub fn connect(name: &Str, timeout: f64, level: Option<Str>, same_thread: bool, uri: bool) -> Res<Connection> {
    let level = isolation(level)?;
    let api = library()?;
    let name = CString::new(name.as_bytes()).map_err(|_| Exc::new("ValueError", "embedded null character"))?;
    // to read and write, making the file where there is none
    let flags = 2 | 4 | if uri { 0x40 } else { 0 };
    let mut db: Db = std::ptr::null_mut();
    let code = thread::blocking(|| {
        // SAFETY: the name ends in a zero, and `db` is there to be filled in
        unsafe { (api.open_v2)(name.as_ptr(), &mut db, flags, std::ptr::null()) }
    });
    if code != OK {
        let exc = failure(api, db, code);
        // SAFETY: one that could not be opened still has to be closed
        unsafe { (api.close_v2)(db) };
        return Err(exc);
    }
    // SAFETY: it is open
    unsafe { (api.busy_timeout)(db, (timeout * 1000.0) as c_int) };
    open_list().push(db as usize);
    thread_local!(static READY: Cell<bool> = const { Cell::new(false) });
    if !READY.replace(true) {
        // the first in the list is the last to run
        AT_EXIT.with(|list| list.borrow_mut().insert(0, Box::new(|| Ok(close_all()))));
    }
    Ok(Connection(Rc::new(Conn {
        api,
        db: Cell::new(db),
        factory: RefCell::new(Factory::Plain),
        isolation: Cell::new(level),
        thread: same_thread.then(|| std::thread::current().id()),
        spare: RefCell::default(),
    })))
}

/// The start of an SQL text after blanks and comments, if there is any
fn begins(sql: &str) -> Option<&str> {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches([' ', '\t', '\x0c', '\n', '\r']);
        rest = match rest {
            "" => return None,
            _ if rest.starts_with("--") => rest.split_once('\n')?.1,
            _ if rest.starts_with("/*") => rest[2..].split_once("*/")?.1,
            _ => return Some(rest),
        }
    }
}

impl Connection {
    fn check_thread(&self) -> Res<()> {
        let here = std::thread::current().id();
        let Some(made) = self.0.thread.filter(|made| *made != here) else { return Ok(()) };
        let number = |id| format!("{id:?}").chars().filter(char::is_ascii_digit).collect::<String>();
        Err(misused(&format!(
            "SQLite objects created in a thread can only be used in that same thread. The object was created in thread id {} and this is thread id {}.",
            number(made),
            number(here)
        )))
    }
    /// The open database
    fn db(&self) -> Res<Db> {
        match self.0.db.get() {
            db if db.is_null() => Err(misused("Cannot operate on a closed database.")),
            db => Ok(db),
        }
    }
    fn ready(&self) -> Res<Db> {
        self.check_thread()?;
        self.db()
    }
    fn failed(&self, code: c_int) -> Exc {
        failure(self.0.api, self.0.db.get(), code)
    }
    /// Make the next statement of `sql` ready, and say where the rest begins
    fn prepare(&self, sql: &[u8]) -> Res<(Stmt, usize)> {
        let (db, api) = (self.db()?, self.0.api);
        let length = c_int::try_from(sql.len()).map_err(|_| Exc::new("sqlite3.DataError", "query string is too large"))?;
        let (mut stmt, mut tail): (Stmt, *const c_char) = (std::ptr::null_mut(), std::ptr::null());
        let code = thread::blocking(|| {
            // SAFETY: the text is as long as `length` says and the other two
            // are there to be filled in
            unsafe { (api.prepare_v2)(db, sql.as_ptr().cast(), length, &mut stmt, &mut tail) }
        });
        if code != OK {
            return Err(self.failed(code));
        }
        Ok((stmt, if tail.is_null() { sql.len() } else { tail as usize - sql.as_ptr() as usize }))
    }
    /// A statement for `sql`, made before or made now
    fn statement(&self, sql: &Str) -> Res<Made> {
        if let Some(made) = self.0.spare.borrow_mut().remove(&**sql) {
            return Ok(made);
        }
        if sql.as_bytes().contains(&0) {
            return Err(misused("the query contains a null character"));
        }
        let (stmt, end) = self.prepare(sql.as_bytes())?;
        if begins(&sql[end..]).is_some() {
            // SAFETY: it was just made
            unsafe { (self.0.api.finalize)(stmt) };
            return Err(misused("You can only execute one statement at a time."));
        }
        let start = begins(sql).unwrap_or("").as_bytes();
        let changes = ["insert", "update", "delete", "replace"]
            .iter()
            .any(|word| start.get(..word.len()).is_some_and(|first| first.eq_ignore_ascii_case(word.as_bytes())));
        Ok(Made { stmt, changes })
    }
    /// Put a statement away for the next time its text is used
    fn give_back(&self, sql: Str, made: Made) {
        if made.stmt.is_null() || ENDED.load(Order::SeqCst) {
            return;
        }
        // SAFETY: the one who had it is done with it
        unsafe { (self.0.api.reset)(made.stmt) };
        let mut spare = self.0.spare.borrow_mut();
        if self.0.db.get().is_null() || spare.len() >= 128 || spare.contains_key(&*sql) {
            // SAFETY: as above
            unsafe { (self.0.api.finalize)(made.stmt) };
        } else {
            spare.insert(sql.to_string(), made);
        }
    }
    fn step(&self, stmt: Stmt) -> c_int {
        let api = self.0.api;
        if stmt.is_null() {
            return DONE;
        }
        // SAFETY: the statement is in use by the caller, who has it locked
        thread::blocking(|| unsafe { (api.step)(stmt) })
    }
    /// Run one of the statements about transactions
    fn order(&self, sql: &str) -> Res<()> {
        let (stmt, _) = self.prepare(sql.as_bytes())?;
        self.step(stmt);
        // SAFETY: it was just made; this also gives the error of the step
        match unsafe { (self.0.api.finalize)(stmt) } {
            OK => Ok(()),
            code => Err(self.failed(code)),
        }
    }
    fn open_transaction(&self, db: Db) -> bool {
        // SAFETY: it is open
        unsafe { (self.0.api.get_autocommit)(db) == 0 }
    }

    pub fn in_transaction(&self) -> Res<bool> {
        Ok(self.open_transaction(self.db()?))
    }
    pub fn total_changes(&self) -> Res<i64> {
        // SAFETY: it is open
        Ok(unsafe { (self.0.api.total_changes)(self.db()?) } as i64)
    }
    pub fn commit(&self) -> Res<()> {
        let db = self.ready()?;
        if self.open_transaction(db) { self.order("COMMIT") } else { Ok(()) }
    }
    pub fn rollback(&self) -> Res<()> {
        let db = self.ready()?;
        if self.open_transaction(db) { self.order("ROLLBACK") } else { Ok(()) }
    }
    pub fn close(&self) -> Res<()> {
        self.check_thread()?;
        self.0.shut();
        Ok(())
    }
    /// The end of a `with` block that was left without an exception
    /// What `with` does first
    pub fn enter(&self) -> Res<()> {
        self.db().map(|_| ())
    }
    pub fn leave(&self) -> Res<()> {
        self.commit().or_else(|exc| {
            self.rollback()?;
            Err(exc)
        })
    }
    pub fn isolation_level(&self) -> Res<Option<Str>> {
        self.db()?;
        Ok(self.0.isolation.get().map(Str::from))
    }
    pub fn set_isolation_level(&self, level: Option<Str>) -> Res<()> {
        let level = isolation(level)?;
        if level.is_none() {
            self.0.isolation.set(None);
            return self.commit();
        }
        self.0.isolation.set(level);
        Ok(())
    }
    pub fn set_row_factory(&self, factory: Factory) {
        *self.0.factory.borrow_mut() = factory;
    }

    pub fn cursor(&self) -> Res<Cursor> {
        self.ready()?;
        Ok(Cursor(Rc::new(Cur {
            conn: self.clone(),
            sql: RefCell::new(None),
            names: RefCell::new(None),
            rowcount: Cell::new(-1),
            lastrowid: Cell::new(None),
            arraysize: Cell::new(1),
            factory: RefCell::new(self.0.factory.borrow().clone()),
            closed: Cell::new(false),
            locked: Cell::new(false),
        })))
    }
    pub fn execute(&self, sql: &Str, params: Option<Value>) -> Res<Cursor> {
        self.cursor()?.execute(sql, params)
    }
    pub fn executemany(&self, sql: &Str, params: Value) -> Res<Cursor> {
        self.cursor()?.executemany(sql, params)
    }
    pub fn executescript(&self, sql: &Str) -> Res<Cursor> {
        self.cursor()?.executescript(sql)
    }
}

/// Closes it when a `with closing(...)` block is left, however that happens
pub struct Closer(pub Connection);
impl Drop for Closer {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}
/// The same for a cursor
pub struct CursorCloser(pub Cursor);
impl Drop for CursorCloser {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

// -------------------------------------------------------------- cursors ----

struct Cur {
    conn: Connection,
    /// The statement that is running, and its text
    sql: RefCell<Option<(Str, Made)>>,
    /// The names of the columns of what was last run, if it has any
    names: RefCell<Option<Rc<Vec<Str>>>>,
    rowcount: Cell<i64>,
    lastrowid: Cell<Option<i64>>,
    arraysize: Cell<i64>,
    factory: RefCell<Factory>,
    closed: Cell<bool>,
    locked: Cell<bool>,
}

impl Cur {
    fn let_go(&self) {
        if let Some((sql, made)) = self.sql.take() {
            self.conn.give_back(sql, made);
        }
    }
}

impl Drop for Cur {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// Keeps a cursor from being used inside its own work
struct Locked<'a>(&'a Cell<bool>);
impl<'a> Locked<'a> {
    fn new(cell: &'a Cell<bool>) -> Self {
        cell.set(true);
        Locked(cell)
    }
}
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// `sqlite3.Cursor`
#[derive(Clone)]
pub struct Cursor(Rc<Cur>);

impl Cursor {
    fn check(&self) -> Res<Db> {
        if self.0.closed.get() {
            return Err(misused("Cannot operate on a closed cursor."));
        }
        if self.0.locked.get() {
            return Err(misused("Recursive use of cursors not allowed."));
        }
        self.0.conn.ready()
    }

    pub fn execute(&self, sql: &Str, params: Option<Value>) -> Res<Cursor> {
        let params = params.unwrap_or_else(|| Value::Tuple(Tup::new(Vec::new())));
        self.run(sql, Iter::new(std::iter::once(params)), false)
    }
    pub fn executemany(&self, sql: &Str, params: Value) -> Res<Cursor> {
        self.check()?;
        self.run(sql, params.walker()?, true)
    }

    fn run(&self, sql: &Str, each: Iter<Value>, many: bool) -> Res<Cursor> {
        let db = self.check()?;
        let done = {
            let _locked = Locked::new(&self.0.locked);
            self.0.names.replace(None);
            self.0.let_go();
            self.steps(db, sql, each, many)
        };
        if let Err(exc) = done {
            self.0.let_go();
            self.0.rowcount.set(-1);
            return Err(exc);
        }
        // SAFETY: the statement is the cursor's own
        let over = self.0.sql.borrow().as_ref().is_some_and(|(_, made)| made.stmt.is_null() || unsafe { (self.0.conn.0.api.stmt_busy)(made.stmt) } == 0);
        if over {
            self.0.let_go();
        }
        Ok(self.clone())
    }

    fn steps(&self, db: Db, sql: &Str, each: Iter<Value>, many: bool) -> Res<()> {
        let (conn, api) = (&self.0.conn, self.0.conn.0.api);
        let made = conn.statement(sql)?;
        let (stmt, changes) = (made.stmt, made.changes);
        self.0.sql.replace(Some((sql.clone(), made)));
        // SAFETY: the statement is the cursor's own
        if many && (stmt.is_null() || unsafe { (api.stmt_readonly)(stmt) } != 0) {
            return Err(misused("executemany() can only execute DML statements."));
        }
        self.0.rowcount.set(if changes { 0 } else { -1 });
        if let Some(level) = conn.0.isolation.get().filter(|_| changes && !conn.open_transaction(db)) {
            conn.order(&format!("BEGIN {level}"))?;
        }
        while let Some(params) = each.step()? {
            // making the values may have closed it
            conn.db()?;
            bind(conn, stmt, &params)?;
            let code = conn.step(stmt);
            if code != ROW && code != DONE {
                return Err(conn.failed(code));
            }
            // SAFETY: as above
            unsafe {
                if self.0.names.borrow().is_none() && !stmt.is_null() {
                    let names: Vec<Str> = (0..(api.column_count)(stmt)).map(|i| Str::from(text_at((api.column_name)(stmt, i)))).collect();
                    self.0.names.replace((!names.is_empty()).then(|| Rc::new(names)));
                }
                if code == DONE {
                    if changes {
                        self.0.rowcount.set(self.0.rowcount.get() + (api.changes)(db) as i64);
                    }
                    if !stmt.is_null() {
                        (api.reset)(stmt);
                    }
                }
            }
        }
        if !many && !stmt.is_null() {
            // SAFETY: the database is open
            self.0.lastrowid.set(Some(unsafe { (api.last_insert_rowid)(db) }));
        }
        Ok(())
    }

    pub fn executescript(&self, sql: &Str) -> Res<Cursor> {
        let db = self.check()?;
        if sql.as_bytes().contains(&0) {
            return Err(Exc::new("ValueError", "embedded null character"));
        }
        let conn = &self.0.conn;
        if conn.open_transaction(db) {
            conn.order("COMMIT")?;
        }
        let mut rest = sql.as_bytes();
        while !rest.is_empty() {
            let (stmt, end) = conn.prepare(rest)?;
            let mut code = ROW;
            while code == ROW {
                code = conn.step(stmt);
            }
            // SAFETY: it was just made; this also gives the error of the step
            let code = unsafe { (conn.0.api.finalize)(stmt) };
            if code != OK {
                return Err(conn.failed(code));
            }
            rest = &rest[end..];
        }
        Ok(self.clone())
    }

    /// The row the statement stands on
    fn current(&self, stmt: Stmt) -> Res<Value> {
        let api = self.0.conn.0.api;
        let mut row = Vec::new();
        // SAFETY: the statement is the cursor's own and stands on a row; what
        // SQLite hands out is copied before it is asked for anything else
        unsafe {
            for i in 0..(api.data_count)(stmt) {
                let bytes = |at: *const u8| match (api.column_bytes)(stmt, i) {
                    n if n > 0 && !at.is_null() => std::slice::from_raw_parts(at, n as usize).to_vec(),
                    _ => Vec::new(),
                };
                row.push(match (api.column_type)(stmt, i) {
                    1 => Value::Int((api.column_int64)(stmt, i)),
                    2 => Value::Float((api.column_double)(stmt, i)),
                    3 => match String::from_utf8(bytes((api.column_text)(stmt, i))) {
                        Ok(text) => Value::Str(Str::from(text)),
                        Err(bad) => {
                            let data = bad.into_bytes();
                            let shown = String::from_utf8_lossy(data.split(|b| *b == 0).next().unwrap_or(&[])).into_owned();
                            let name = text_at((api.column_name)(stmt, i));
                            let text = format!("Could not decode to UTF-8 column '{name}' with text '{shown}'");
                            return Err(Exc::new("sqlite3.OperationalError", &text));
                        }
                    },
                    4 => Value::Bytes(Bytes::from(bytes((api.column_blob)(stmt, i)))),
                    _ => Value::None,
                });
            }
        }
        Ok(Value::Tuple(Tup::new(row)))
    }

    /// The next row, or nothing at the end
    pub fn next_row(&self) -> Res<Option<Value>> {
        let db = self.check()?;
        let Some((stmt, changes)) = self.0.sql.borrow().as_ref().map(|(_, made)| (made.stmt, made.changes)) else { return Ok(None) };
        let (conn, api) = (&self.0.conn, self.0.conn.0.api);
        // SAFETY: the statement is the cursor's own
        if unsafe { (api.data_count)(stmt) } == 0 {
            self.0.let_go();
            return Ok(None);
        }
        let row = self.current(stmt)?;
        // named before the step, which may be the last
        let names = self.0.names.borrow().clone().unwrap_or_default();
        let code = {
            let _locked = Locked::new(&self.0.locked);
            conn.step(stmt)
        };
        match code {
            ROW => {}
            DONE => {
                if changes {
                    // SAFETY: the database is open
                    self.0.rowcount.set(unsafe { (api.changes)(db) } as i64);
                }
                self.0.let_go();
            }
            _ => {
                let exc = conn.failed(code);
                self.0.let_go();
                return Err(exc);
            }
        }
        let factory = self.0.factory.borrow().clone();
        Ok(Some(match (factory, row) {
            (Factory::Row, Value::Tuple(data)) => Row(Rc::new((names, data))).to_value(),
            (Factory::Call(make), row) => make(self.clone(), row)?,
            (_, row) => row,
        }))
    }
    pub fn rows(&self) -> Iter<Value> {
        let me = self.clone();
        Iter::from_fn(move || me.next_row())
    }
    pub fn fetchone(&self) -> Res<Value> {
        Ok(self.next_row()?.unwrap_or(Value::None))
    }
    pub fn fetchall(&self) -> Res<List<Value>> {
        self.fetchmany(Some(0))
    }
    /// At most `count` rows, or all of them where that is not above zero
    pub fn fetchmany(&self, count: Option<i64>) -> Res<List<Value>> {
        let count = count.unwrap_or(self.0.arraysize.get());
        let mut out = Vec::new();
        while let Some(row) = self.next_row()? {
            out.push(row);
            if out.len() as i64 == count {
                break;
            }
        }
        Ok(List::new(out))
    }
    pub fn close(&self) -> Res<()> {
        if self.0.locked.get() {
            return Err(misused("Recursive use of cursors not allowed."));
        }
        self.0.conn.ready()?;
        self.0.let_go();
        self.0.closed.set(true);
        Ok(())
    }

    pub fn connection(&self) -> Connection {
        self.0.conn.clone()
    }
    pub fn description(&self) -> Value {
        let Some(names) = self.0.names.borrow().clone() else { return Value::None };
        let one = |name: &Str| {
            let mut parts = vec![Value::None; 7];
            parts[0] = Value::Str(name.clone());
            Value::Tuple(Tup::new(parts))
        };
        Value::Tuple(Tup::new(names.iter().map(one).collect()))
    }
    pub fn rowcount(&self) -> i64 {
        self.0.rowcount.get()
    }
    pub fn lastrowid(&self) -> Value {
        self.0.lastrowid.get().map_or(Value::None, Value::Int)
    }
    pub fn arraysize(&self) -> i64 {
        self.0.arraysize.get()
    }
    pub fn set_arraysize(&self, size: i64) {
        self.0.arraysize.set(size);
    }
    pub fn set_row_factory(&self, factory: Factory) {
        *self.0.factory.borrow_mut() = factory;
    }
}

// ---------------------------------------------------------- what is given ----

/// Give a statement the values for its question marks or names
fn bind(conn: &Connection, stmt: Stmt, params: &Value) -> Res<()> {
    let api = conn.0.api;
    // SAFETY: the statement is the caller's own
    let wanted = if stmt.is_null() { 0 } else { unsafe { (api.bind_parameter_count)(stmt) } };
    let items: Vec<Value> = match params {
        Value::Dict(named) => {
            for at in 1..=wanted {
                // SAFETY: as above
                let name = text_at(unsafe { (api.bind_parameter_name)(stmt, at) });
                if name.is_empty() {
                    let text = format!("Binding {at} has no name, but you supplied a dictionary (which has only names).");
                    return Err(misused(&text));
                }
                let missing = |_| misused(&format!("You did not supply a value for binding parameter :{}.", &name[1..]));
                let value = named.at(&Value::Str(Str::from(&name[1..]))).map_err(missing)?;
                bind_one(conn, stmt, at, &value)?;
            }
            return Ok(());
        }
        Value::Tuple(_) | Value::List(_) | Value::Deque(_) | Value::Str(_) | Value::Bytes(_) => params.iter()?.collect(),
        _ if params.is_a("sqlite3.Row") => params.iter()?.collect(),
        // a class of the program may act as a list or a dictionary
        Value::Obj(v) if v.qualified_name().starts_with("__main__.") => cannot("an object as the parameters of an SQL statement"),
        _ => return Err(misused("parameters are of unsupported type")),
    };
    if items.len() != wanted as usize {
        return Err(misused(&format!(
            "Incorrect number of bindings supplied. The current statement uses {wanted}, and there are {} supplied.",
            items.len()
        )));
    }
    for (at, item) in (1..).zip(&items) {
        bind_one(conn, stmt, at, item)?;
    }
    Ok(())
}

fn bind_one(conn: &Connection, stmt: Stmt, at: c_int, value: &Value) -> Res<()> {
    let api = conn.0.api;
    let size = |n: usize, what: &str| c_int::try_from(n).map_err(|_| Exc::new("OverflowError", &format!("{what} longer than INT_MAX bytes")));
    // SAFETY: the statement is the caller's own, and SQLite copies what it is
    // given before this returns
    let code = unsafe {
        match value {
            Value::None => (api.bind_null)(stmt, at),
            Value::Bool(b) => (api.bind_int64)(stmt, at, *b as i64),
            Value::Int(i) => (api.bind_int64)(stmt, at, *i),
            Value::Float(f) => (api.bind_double)(stmt, at, *f),
            Value::Str(s) => (api.bind_text)(stmt, at, s.as_bytes().as_ptr(), size(s.as_bytes().len(), "string")?, COPY),
            Value::Bytes(b) => (api.bind_blob)(stmt, at, b.as_ptr(), size(b.len(), "BLOB")?, COPY),
            Value::Obj(v) if v.classes() == ["bytearray"] => {
                let data = ByteArray::from_value(value)?.bytes();
                (api.bind_blob)(stmt, at, data.as_ptr(), size(data.len(), "BLOB")?, COPY)
            }
            Value::Obj(v) if v.classes().contains(&"datetime") => {
                return bind_one(conn, stmt, at, &v.call("isoformat", vec![Value::Str(Str::from(" "))])?);
            }
            Value::Obj(v) if v.classes().contains(&"date") => return bind_one(conn, stmt, at, &v.call("isoformat", Vec::new())?),
            Value::Obj(v) if !matches!(v.class_name(), "timedelta" | "timezone") && v.call("as plain data", Vec::new()).is_ok() => {
                return bind_one(conn, stmt, at, &v.call("as plain data", Vec::new())?);
            }
            Value::Obj(_) if value.is_a("int") || value.is_a("str") || value.is_a("float") || value.is_a("bytes") => {
                cannot("an object based on a number or text as a value for an SQL statement")
            }
            _ => {
                let name = if let Value::Obj(v) = value { v.class_name().to_string() } else { value.type_repr() };
                let name = if matches!(name.as_str(), "timedelta" | "timezone") { format!("datetime.{name}") } else { name };
                return Err(misused(&format!("Error binding parameter {at}: type '{name}' is not supported")));
            }
        }
    };
    if code == OK { Ok(()) } else { Err(conn.failed(code)) }
}

// ----------------------------------------------------------------- rows ----

/// `sqlite3.Row`: the names of the columns, and the values
#[derive(Clone)]
pub struct Row(Rc<(Rc<Vec<Str>>, Tup<Value>)>);

impl Row {
    fn named(&self, name: &Str) -> Option<Value> {
        let same = |have: &&Str| ***have == **name || have.is_ascii() && name.is_ascii() && have.eq_ignore_ascii_case(name);
        let at = self.0 .0.iter().position(|have| same(&have))?;
        self.0 .1.at(at as i64).ok()
    }
}

impl Object for Row {
    fn class_name(&self) -> &'static str {
        "sqlite3.Row"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["sqlite3.Row"]
    }
    fn kinds(&self) -> Option<&'static [&'static str]> {
        Some(&["Iterable", "Sequence", "Sized", "Container", "Reversible", "Collection", "Hashable"])
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<sqlite3.Row object at 0x{:016X}>", self.address())
    }
    fn obj_str(&self) -> String {
        self.obj_repr()
    }
    fn obj_truthy(&self) -> bool {
        self.0 .1.truthy()
    }
    fn obj_eq(&self, other: &Row) -> bool {
        self.0 .0 == other.0 .0 && self.0 .1.py_eq(&other.0 .1)
    }
    fn obj_hash(&self) -> u64 {
        self.0 .0.iter().fold(self.0 .1.py_hash(), |all, name| all.rotate_left(5) ^ name.py_hash())
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        match (name, args.as_slice()) {
            ("as a tuple", _) => Ok(Value::Tuple(self.0 .1.clone())),
            ("as a dict", _) => {
                let dict = Dict::new(Vec::new());
                for name in self.0 .0.iter() {
                    dict.put(Value::Str(name.clone()), self.named(name).unwrap_or(Value::None));
                }
                Ok(Value::Dict(dict))
            }
            ("keys", []) => Ok(Value::List(List::new(self.0 .0.iter().cloned().map(Value::Str).collect()))),
            ("keys", _) => Err(Exc::new("TypeError", &format!("Row.keys() takes no arguments ({} given)", args.len()))),
            ("__getitem__", [Value::Str(name)]) => self.named(name).ok_or_else(|| Exc::new("IndexError", "No item with that key")),
            ("__getitem__", [Value::Int(at)]) => self.0 .1.at(*at),
            ("__getitem__", [Value::Bool(at)]) => self.0 .1.at(*at as i64),
            ("__getitem__", _) => Err(Exc::new("IndexError", "Index must be int or string")),
            _ => Err(no_attribute("sqlite3.Row", name)),
        }
    }
}

// ---------------------- connections and cursors of unknown type ----

fn first(name: &str, args: &[Value], least: usize, most: usize) -> Res<()> {
    if args.len() < least || args.len() > most {
        cannot(&format!("these arguments for {name}() on a value of unknown type"));
    }
    Ok(())
}

impl Object for Connection {
    fn class_name(&self) -> &'static str {
        "sqlite3.Connection"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["sqlite3.Connection"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<sqlite3.Connection object at 0x{:016X}>", self.address())
    }
    fn obj_str(&self) -> String {
        self.obj_repr()
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "in_transaction" => self.in_transaction()?.to_value(),
            "total_changes" => self.total_changes()?.to_value(),
            "isolation_level" => self.isolation_level()?.to_value(),
            _ => cannot(&format!("the attribute {name} of a database connection of unknown type")),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let sql = |args: &[Value]| statement(name, &args[0]);
        Ok(match name {
            "execute" => {
                first(name, &args, 1, 2)?;
                self.execute(&sql(&args)?, args.get(1).cloned())?.to_value()
            }
            "executemany" => {
                first(name, &args, 2, 2)?;
                self.executemany(&sql(&args)?, args[1].clone())?.to_value()
            }
            "executescript" => {
                first(name, &args, 1, 1)?;
                self.executescript(&sql(&args)?)?.to_value()
            }
            "cursor" | "commit" | "rollback" | "close" => {
                first(name, &args, 0, 0)?;
                match name {
                    "cursor" => return Ok(self.cursor()?.to_value()),
                    "commit" => self.commit()?,
                    "rollback" => self.rollback()?,
                    _ => self.close()?,
                }
                Value::None
            }
            _ => cannot(&format!("{name}() on a database connection of unknown type")),
        })
    }
}

impl Object for Cursor {
    fn class_name(&self) -> &'static str {
        "sqlite3.Cursor"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["sqlite3.Cursor"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<sqlite3.Cursor object at 0x{:016X}>", self.address())
    }
    fn obj_str(&self) -> String {
        self.obj_repr()
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "description" => self.description(),
            "rowcount" => Value::Int(self.rowcount()),
            "lastrowid" => self.lastrowid(),
            "arraysize" => Value::Int(self.arraysize()),
            "connection" => self.connection().to_value(),
            _ => cannot(&format!("the attribute {name} of a database cursor of unknown type")),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let sql = |args: &[Value]| statement(name, &args[0]);
        Ok(match name {
            "execute" => {
                first(name, &args, 1, 2)?;
                self.execute(&sql(&args)?, args.get(1).cloned())?.to_value()
            }
            "executemany" => {
                first(name, &args, 2, 2)?;
                self.executemany(&sql(&args)?, args[1].clone())?.to_value()
            }
            "executescript" => {
                first(name, &args, 1, 1)?;
                self.executescript(&sql(&args)?)?.to_value()
            }
            "fetchmany" => {
                first(name, &args, 0, 1)?;
                Value::List(self.fetchmany(args.first().map(i64::from_value).transpose()?)?)
            }
            "fetchone" | "fetchall" | "close" => {
                first(name, &args, 0, 0)?;
                match name {
                    "fetchone" => self.fetchone()?,
                    "fetchall" => Value::List(self.fetchall()?),
                    _ => {
                        self.close()?;
                        Value::None
                    }
                }
            }
            // a step of a loop over the rows; None at the end
            "next line" => match self.next_row()? {
                Some(Value::None) => cannot("a row_factory that gives None, in a loop over a cursor of unknown type"),
                row => row.unwrap_or(Value::None),
            },
            _ => cannot(&format!("{name}() on a database cursor of unknown type")),
        })
    }
}
