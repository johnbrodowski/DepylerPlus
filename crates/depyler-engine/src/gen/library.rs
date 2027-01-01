//! The parts of the standard library the engine knows, and the methods of the
//! built-in types
use super::builtins::Given;
use super::call::{Arg, ArgValue};
use super::expr::{typed, typed_ref};
use super::*;
use rustpython_parser::ast::Constant;

fn tuple(items: Vec<Ty>) -> Ty {
    Ty::Tuple(items)
}
fn set(t: Ty) -> Ty {
    Ty::Set(Box::new(t))
}
fn atom(code: impl Into<String>, ty: Ty) -> E {
    E::atom(code, ty)
}
const PATH: Ty = Ty::Native("path");
const FILE: Ty = Ty::Native("file");
const MATCH: Ty = Ty::Native("match");
const REGEX: Ty = Ty::Native("regex");

impl Gen {
    // ------------------------------------------------- argument helpers ----

    /// Argument `i` (or the one called `name`) as `&Str`
    pub(super) fn text_arg(&mut self, a: &Arg) -> R<String> {
        Ok(self.arg_as(a, &Ty::Str)?.by_ref())
    }
    /// A file name: a str, or a path kept where its type is not followed
    pub(super) fn file_name(&mut self, a: &Arg) -> R<String> {
        let made = self.arg(a, &Ty::Str)?;
        let made = self.unopt(made);
        match self.full(&made.ty) {
            Ty::Any => return Ok(format!("&{}", self.up(&format!("py::files::fs_name({})", made.by_ref())))),
            Ty::Native("path") => return Ok(format!("&py::Str::from({}.text())", made.head())),
            _ => {}
        }
        Ok(self.coerce(made, &Ty::Str)?.by_ref())
    }
    fn str_at(&mut self, g: &Given, i: usize) -> R<String> {
        self.text_arg(g.need(i)?)
    }
    fn int_at(&mut self, g: &Given, i: usize) -> R<String> {
        Ok(typed(&self.arg_as(g.need(i)?, &Ty::Int)?))
    }
    fn float_at(&mut self, g: &Given, i: usize) -> R<String> {
        Ok(self.arg_as(g.need(i)?, &Ty::Float)?.own())
    }
    fn any_at(&mut self, g: &Given, i: usize) -> R<E> {
        self.arg_as(g.need(i)?, &Ty::Any)
    }
    /// An argument of unknown type that is only read while the call runs
    fn read_at(&mut self, g: &Given, i: usize) -> R<E> {
        let made = self.arg(g.need(i)?, &Ty::Unknown)?;
        self.look(made)
    }
    fn flag(&mut self, g: &Given, name: &str, default: bool) -> R<String> {
        match g.named(name) {
            Some(a) => {
                let made = self.arg(a, &Ty::Bool)?;
                Ok(self.truth(&made))
            }
            None => Ok(default.to_string()),
        }
    }
    /// An optional whole number, `None` when left out
    pub(super) fn maybe_int(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) if !a.written().is_some_and(is_none) => {
                let made = self.arg(a, &Ty::Unknown)?;
                // one that may be `None` says so when the program runs
                if matches!(self.t.see(&made.ty), Ty::Opt(_) | Ty::None | Ty::Any) {
                    return Ok(typed(&self.coerce(made, &Ty::Opt(Box::new(Ty::Int)))?));
                }
                Ok(format!("Some({})", typed(&self.arg_as(a, &Ty::Int)?)))
            }
            _ => Ok("None".to_string()),
        }
    }
    pub(super) fn int_or(&mut self, a: Option<&Arg>, default: &str) -> R<String> {
        match a {
            Some(a) => Ok(typed(&self.arg_as(a, &Ty::Int)?)),
            None => Ok(default.to_string()),
        }
    }
    pub(super) fn maybe_str(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) if !a.written().is_some_and(is_none) => Ok(format!("Some({})", self.text_arg(a)?)),
            _ => Ok("None".to_string()),
        }
    }
    /// An argument stored into a container slot
    pub(super) fn item(&mut self, a: &Arg, slot: &Ty) -> R<E> {
        let hint = self.t.see(slot);
        let made = self.arg(a, &hint)?;
        self.put_made(made, slot)
    }
    fn value_of(&mut self, a: &Arg) -> R<String> {
        Ok(self.arg_as(a, &Ty::Any)?.own())
    }

    // -------------------------------------------------- module members ----

    pub fn library_value(&mut self, path: &str) -> Option<R<E>> {
        let float = |code: &str| Some(Ok(atom(code, Ty::Float)));
        let text = |s: &str| Some(Ok(E::text(s)));
        let int = |n: &str| Some(Ok(atom(n, Ty::Int)));
        const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
        const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        if self.in_layer(path) {
            return self.layer_value(path);
        }
        if let Some(made) = super::net::constant(path) {
            return Some(Ok(made));
        }
        match path {
            "logging.NOTSET" => int("0"),
            "logging.DEBUG" => int("10"),
            "logging.INFO" => int("20"),
            "logging.WARNING" | "logging.WARN" => int("30"),
            "logging.ERROR" => int("40"),
            "logging.CRITICAL" | "logging.FATAL" => int("50"),
            "math.pi" => float("std::f64::consts::PI"),
            "math.e" => float("std::f64::consts::E"),
            "math.tau" => float("std::f64::consts::TAU"),
            "math.inf" => float("f64::INFINITY"),
            "math.nan" => float("f64::NAN"),
            "sys.maxsize" => int("i64::MAX"),
            "re.IGNORECASE" | "re.I" => int("2"),
            "re.MULTILINE" | "re.M" => int("8"),
            "re.DOTALL" | "re.S" => int("16"),
            "string.ascii_lowercase" => text(LOWER),
            "string.ascii_uppercase" => text(UPPER),
            "string.ascii_letters" => text(&format!("{LOWER}{UPPER}")),
            "string.digits" => text("0123456789"),
            "string.punctuation" => text("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"),
            "string.whitespace" => text(" \t\n\r\x0b\x0c"),
            "os.name" => text(if cfg!(windows) { "nt" } else { "posix" }),
            "sys.platform" => text(match std::env::consts::OS {
                "windows" => "win32",
                "macos" => "darwin",
                other => other,
            }),
            "os.sep" => text(std::path::MAIN_SEPARATOR_STR),
            "os.SEEK_SET" => int("0"),
            "os.SEEK_CUR" => int("1"),
            "os.SEEK_END" => int("2"),
            "os.linesep" => text(if cfg!(windows) { "\r\n" } else { "\n" }),
            "sys.argv" => Some(Ok(atom("py::argv()", list(Ty::Str)))),
            "sys.stdout" => Some(Ok(atom("py::files::stdout()", FILE))),
            "sys.stderr" => Some(Ok(atom("py::files::stderr()", FILE))),
            "sys.stdin" => Some(Ok(atom("py::files::stdin()", FILE))),
            _ => self.operator_value(path),
        }
    }

    /// `operator.add` and friends kept as values
    fn operator_value(&mut self, path: &str) -> Option<R<E>> {
        let name = path.strip_prefix("operator.")?;
        let (op, result) = match name {
            "add" => ("+", None),
            "sub" => ("-", None),
            "mul" => ("*", None),
            "truediv" => ("/", None),
            "floordiv" => ("//", None),
            "mod" => ("%", None),
            "pow" => ("**", None),
            "lt" => ("lt", Some("py::lt(&a, &b)")),
            "le" => ("le", Some("py::le(&a, &b)")),
            "gt" => ("gt", Some("py::gt(&a, &b)")),
            "ge" => ("ge", Some("py::ge(&a, &b)")),
            "eq" => ("eq", Some("Ok(py::eq(&a, &b))")),
            "ne" => ("ne", Some("Ok(!py::eq(&a, &b))")),
            _ => return None,
        };
        let ret = if result.is_some() { Ty::Bool } else { Ty::Any };
        let body = result.map_or_else(|| format!("py::binary({op:?}, &a, &b)"), str::to_string);
        let ty = Ty::Func(vec![Ty::Any, Ty::Any], Box::new(ret));
        let shape = self.rust(&ty);
        Some(Ok(atom(format!("(std::rc::Rc::new(|a: py::Value, b: py::Value| {body}) as {shape})"), ty)))
    }

    // ------------------------------------------------ module functions ----

    pub fn library(&mut self, path: &str, args: Vec<Arg>, whole: X, want: &Ty) -> R<E> {
        let offset = at(whole);
        if self.in_layer(path) {
            return self.layer_call(path, args, offset);
        }
        let copy = |args: &[Arg]| -> Vec<Arg> {
            let one = |a: &Arg| Arg {
                value: match &a.value {
                    ArgValue::Written(e) => ArgValue::Written(e),
                    ArgValue::Done(e) => ArgValue::Done(e.clone()),
                },
                star: a.star,
                name: a.name.clone(),
                spread: a.spread,
            };
            args.iter().map(one).collect()
        };
        // `socket.timeout("...")` makes the built-in exception it is a name of
        if let Some(name) = super::net::exception_name(path).filter(|n| !n.contains('.')) {
            return self.library(name, args, whole, want);
        }
        if let Some(made) = self.builtin(path, copy(&args), whole, want)? {
            return Ok(made);
        }
        if let Some(rest) = path.strip_prefix("str.") {
            let mut args = copy(&args);
            if !args.is_empty() {
                let first = args.remove(0);
                let me = self.arg_as(&first, &Ty::Str)?;
                return self.library_method(me, Ty::Str, rest, args, whole, want);
            }
        }
        if let Some(rest) = path.strip_prefix("bytes.") {
            return self.bytes_class_call(rest, args, whole, want);
        }
        if matches!(path, "map" | "filter") {
            let names = crate::model::names_in(whole);
            return self.lazy_call(path, Given::new(args, offset), &names);
        }
        if matches!(path, "enumerate" | "zip" | "itertools.chain" | "itertools.islice" | "itertools.count") {
            // the sources are read through handles of their own
            return self.lazy_iter(whole);
        }
        if path == "range" {
            // a range can be walked again and again, so it is not an iterator
            let (items, ty) = self.iter(whole)?;
            return Ok(atom(format!("py::Tup::new({items}.collect::<Vec<_>>())"), Ty::VTuple(Box::new(ty))));
        }
        if path == "reversed" {
            let (items, ty) = self.iter(whole)?;
            return Ok(atom(format!("py::Iter::new({items})"), Ty::Iter(Box::new(ty))));
        }
        let g = Given::new(args, offset);
        let (module, name) = path.rsplit_once('.').unwrap_or(("", path));
        // the names in it are not known here, and leaving it out says nothing
        if g.named.iter().any(|a| a.spread) {
            return self.no(offset, format!("** in {name}()"));
        }
        let made = match module {
            "" => self.plain_function(name, &g)?,
            "math" => self.math(name, &g)?,
            "operator" => self.operator_call(name, &g)?,
            "time" => self.time(name, &g)?,
            "random" => self.random(name, &g, whole)?,
            "os" | "os.path" | "tempfile" => self.os(path, &g)?,
            "unittest" if name == "main" => Some(self.unittest_main()?),
            "sys" | "sys.stdout" | "sys.stderr" => self.system(path, &g)?,
            "json" => self.json(name, &g)?,
            "re" => self.re(name, &g, whole)?,
            "heapq" => self.heapq(name, &g)?,
            "pickle" => self.pickle(name, &g)?,
            "base64" | "hashlib" | "struct" | "bisect" | "textwrap" | "functools" | "warnings" | "logging" => {
                self.stdlib(module, name, &g, whole, want)?
            }
            "socket" | "select" => self.network(path, &g)?,
            "threading" | "threading.Thread" | "queue" | "socketserver" => self.threading(path, &g)?,
            _ => self.other_module(path, &g, whole)?,
        };
        match made {
            Some(made) => Ok(made),
            None => self.no(offset, format!("the library function {path}")),
        }
    }

    fn unittest_main(&mut self) -> R<E> {
        let mut steps = Vec::new();
        let mut count = 0usize;
        // unittest takes classes and tests in the order of their names
        let mut classes: Vec<usize> = (0..self.m.classes.len()).filter(|c| self.m.classes[*c].is_testcase).collect();
        classes.sort_by(|a, b| self.class(*a).name.cmp(&self.class(*b).name));
        for c in classes {
            let cname = self.rust(&Ty::Class(c));
            let setup = self.method(c, "setUp").map(|id| self.impl_fn(id));
            let teardown = self.method(c, "tearDown").map(|id| self.impl_fn(id));
            let names: std::collections::BTreeSet<&String> = self
                .lineage(c)
                .into_iter()
                .flat_map(|b| self.class(b).methods.iter().map(|(n, _)| n))
                .filter(|n| n.starts_with("test"))
                .collect();
            let tests: Vec<String> = names.into_iter().filter_map(|n| self.method(c, n)).map(|id| self.impl_fn(id)).collect();
            let new = self.new_fn(c);
            self.constructed.insert(c);
            for t in tests {
                count += 1;
                let obj = self.temp("tc");
                let mut call = format!("let {obj} = {cname}::{new}()?; ");
                if let Some(s) = &setup {
                    call.push_str(&format!("{obj}.{s}()?; "));
                }
                call.push_str(&format!("{obj}.{t}()?; "));
                if let Some(td) = &teardown {
                    call.push_str(&format!("{obj}.{td}()?; "));
                }
                steps.push(format!("{{ {call} }}"));
            }
        }
        let code = format!("{{ {} py::print(&format!(\"Ran {count} tests\\n\\nOK\\n\")); }}", steps.join(" "));
        Ok(atom(code, Ty::None))
    }

    fn heapq(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        if matches!(name, "nsmallest" | "nlargest") {
            if g.at.len() != 2 || g.get(2, "key").is_some() {
                return Ok(None);
            }
            let count = self.int_at(g, 0)?;
            let (items, ty) = self.iter_arg(g.need(1)?)?;
            let largest = name == "nlargest";
            return Ok(Some(atom(self.up(&format!("py::heap::best({items}.collect(), {count}, {largest})")), Ty::List(Box::new(ty)))));
        }
        if !matches!(name, "heapify" | "heappush" | "heappop" | "heapreplace" | "heappushpop") {
            return Ok(None);
        }
        let heap = self.arg(g.need(0)?, &Ty::Unknown)?;
        let item = match self.t.see(&heap.ty) {
            Ty::List(item) => *item,
            Ty::Unknown => return Ok(Some(E::unknown())),
            _ => return Ok(None),
        };
        let heap = heap.by_ref();
        Ok(Some(match name {
            "heapify" => atom(self.up(&format!("py::heap::heapify({heap})")), Ty::None),
            "heappop" => atom(self.up(&format!("py::heap::pop({heap})")), self.t.see(&item)),
            _ => {
                // work out the value first: it may read the same list
                let value = self.item(g.need(1)?, &item)?;
                let v = self.temp("v");
                let call = match name {
                    "heappush" => "push",
                    "heapreplace" => "replace",
                    _ => "push_pop",
                };
                let code = self.up(&format!("py::heap::{call}({heap}, {v})"));
                let ty = if name == "heappush" { Ty::None } else { self.t.see(&item) };
                atom(format!("{{ let {v} = {}; {code} }}", typed(&value)), ty)
            }
        }))
    }

    fn plain_function(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match name {
            "input" => {
                let prompt = match g.at.first() {
                    Some(a) => self.text_arg(a)?,
                    None => "\"\"".to_string(),
                };
                atom(self.up(&format!("py::input({prompt})")), Ty::Str)
            }
            "ord" => {
                let c = self.str_at(g, 0)?;
                atom(self.up(&format!("py::ord({c})")), Ty::Int)
            }
            "chr" => {
                let n = self.int_at(g, 0)?;
                atom(self.up(&format!("py::chr({n})")), Ty::Str)
            }
            "hash" => {
                let e = self.arg(g.need(0)?, &Ty::Unknown)?;
                match self.t.see(&e.ty) {
                    Ty::Class(c) => {
                        if let Some(id) = self.method(c, "__hash__") {
                            let made = self.call_method(e, c, "__hash__", id, Vec::new(), g.offset)?;
                            let made = self.coerce(made, &Ty::Int)?;
                            return Ok(Some(atom(format!("py::own_hash({})", typed(&made)), Ty::Int)));
                        }
                        atom(format!("py::hash({})", typed_ref(&e)), Ty::Int)
                    }
                    Ty::Any => {
                        self.dyn_calls.insert("__hash__".to_string());
                        atom(self.up(&format!("py::hash_any({})", typed_ref(&e))), Ty::Int)
                    }
                    _ => atom(format!("py::hash({})", typed_ref(&e)), Ty::Int),
                }
            }
            _ => return Ok(None),
        }))
    }

    fn math(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match name {
            "floor" | "ceil" | "trunc" => {
                let e = self.arg(g.need(0)?, &Ty::Float)?;
                if self.full(&e.ty) == Ty::Int {
                    return Ok(Some(e));
                }
                let x = self.coerce(e, &Ty::Float)?;
                atom(self.up(&format!("py::int_from_float(({}).{name}())", typed(&x))), Ty::Int)
            }
            "sqrt" | "log2" | "log10" => {
                let x = self.float_at(g, 0)?;
                atom(self.up(&format!("py::extra::{name}({x})")), Ty::Float)
            }
            "log" => {
                let x = self.float_at(g, 0)?;
                let code = match g.at.get(1) {
                    Some(a) => format!("py::extra::log_base({x}, {})", self.arg_as(a, &Ty::Float)?.own()),
                    None => format!("py::extra::log({x})"),
                };
                atom(self.up(&code), Ty::Float)
            }
            "exp" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" => {
                let x = self.float_at(g, 0)?;
                atom(format!("f64::{name}({x})"), Ty::Float)
            }
            "fabs" => {
                let x = self.float_at(g, 0)?;
                atom(format!("f64::abs({x})"), Ty::Float)
            }
            "atan2" | "hypot" => {
                let (a, b) = (self.float_at(g, 0)?, self.float_at(g, 1)?);
                atom(format!("f64::{name}({a}, {b})"), Ty::Float)
            }
            "pow" => {
                let (a, b) = (self.float_at(g, 0)?, self.float_at(g, 1)?);
                atom(format!("f64::powf({a}, {b})"), Ty::Float)
            }
            "radians" | "degrees" => {
                let x = self.float_at(g, 0)?;
                let method = if name == "radians" { "to_radians" } else { "to_degrees" };
                atom(format!("f64::{method}({x})"), Ty::Float)
            }
            "isfinite" | "isnan" | "isinf" => {
                let x = self.float_at(g, 0)?;
                let method = match name {
                    "isfinite" => "is_finite",
                    "isnan" => "is_nan",
                    _ => "is_infinite",
                };
                atom(format!("f64::{method}({x})"), Ty::Bool)
            }
            "isqrt" | "factorial" => {
                let n = self.int_at(g, 0)?;
                atom(self.up(&format!("py::extra::{name}({n})")), Ty::Int)
            }
            "gcd" => {
                let (a, b) = (self.int_at(g, 0)?, self.int_at(g, 1)?);
                atom(format!("py::extra::gcd({a}, {b})"), Ty::Int)
            }
            "isclose" => {
                let (a, b) = (self.float_at(g, 0)?, self.float_at(g, 1)?);
                let rel = match g.named("rel_tol") {
                    Some(t) => self.arg_as(t, &Ty::Float)?.own(),
                    None => "1e-9".to_string(),
                };
                let abs = match g.named("abs_tol") {
                    Some(t) => self.arg_as(t, &Ty::Float)?.own(),
                    None => "0.0".to_string(),
                };
                atom(format!("py::extra::isclose({a}, {b}, {rel}, {abs})"), Ty::Bool)
            }
            _ => return Ok(None),
        }))
    }

    fn operator_call(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        let op = match name {
            "add" => "+",
            "sub" => "-",
            "mul" => "*",
            "truediv" => "/",
            "floordiv" => "//",
            "mod" => "%",
            "pow" => "**",
            _ => return Ok(None),
        };
        let a = self.arg(g.need(0)?, &Ty::Unknown)?;
        let b = self.arg(g.need(1)?, &Ty::Unknown)?;
        Ok(Some(self.binop(op, a, b, g.offset)?))
    }

    fn time(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match name {
            "time" => atom("py::extra::time()", Ty::Float),
            "perf_counter" | "monotonic" => atom("py::extra::perf_counter()", Ty::Float),
            "sleep" => {
                let x = self.float_at(g, 0)?;
                atom(format!("py::extra::sleep({x})"), Ty::None)
            }
            _ => return Ok(None),
        }))
    }

    fn random(&mut self, name: &str, g: &Given, whole: X) -> R<Option<E>> {
        Ok(Some(match name {
            "random" => atom("py::extra::random()", Ty::Float),
            "uniform" => {
                let (a, b) = (self.float_at(g, 0)?, self.float_at(g, 1)?);
                atom(format!("({a} + ({b} - {a}) * py::extra::random())"), Ty::Float)
            }
            "randint" => {
                let (a, b) = (self.int_at(g, 0)?, self.int_at(g, 1)?);
                atom(self.up(&format!("py::extra::randrange({a}, {b} + 1)")), Ty::Int)
            }
            "randrange" => {
                let a = self.int_at(g, 0)?;
                let (low, high) = match g.at.get(1) {
                    Some(_) => (a, self.int_at(g, 1)?),
                    None => ("0".to_string(), a),
                };
                atom(self.up(&format!("py::extra::randrange({low}, {high})")), Ty::Int)
            }
            "choice" => {
                let (items, ty) = self.iter_arg(g.need(0)?)?;
                atom(self.up(&format!("py::extra::choice({items})")), ty)
            }
            "shuffle" => {
                let e = self.arg(g.need(0)?, &Ty::Unknown)?;
                if !matches!(self.t.see(&e.ty), Ty::List(_) | Ty::Unknown) {
                    return self.no(g.offset, "shuffling this value");
                }
                atom(format!("py::extra::shuffle({})", e.by_ref()), Ty::None)
            }
            "sample" => {
                let (items, ty) = self.iter_arg(g.need(0)?)?;
                let k = self.int_at(g, 1)?;
                let part = self.t.site(whole as *const Expr as usize, 0);
                let part = self.t.merge(&part, &ty);
                atom(self.up(&format!("py::extra::sample({items}, {k})")), list(part))
            }
            _ => return Ok(None),
        }))
    }

    fn os(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        let one = |gen: &mut Gen| gen.file_name(g.need(0)?);
        Ok(Some(match path {
            "os.path.join" => {
                let parts = g.at.iter().map(|a| Ok(format!("({}).clone()", self.file_name(a)?))).collect::<R<Vec<String>>>()?;
                atom(format!("py::files::os_join(&[{}])", parts.join(", ")), Ty::Str)
            }
            "os.path.abspath" | "os.path.dirname" | "os.path.basename" => {
                let short = path.rsplit('.').next().unwrap_or("");
                let name = one(self)?;
                atom(format!("py::files::os_{short}({name})"), Ty::Str)
            }
            "os.path.splitext" => {
                let name = one(self)?;
                atom(format!("py::files::os_splitext({name})"), tuple(vec![Ty::Str, Ty::Str]))
            }
            "os.path.exists" | "os.path.isfile" | "os.path.isdir" => {
                let method = match path {
                    "os.path.exists" => "exists",
                    "os.path.isfile" => "is_file",
                    _ => "is_dir",
                };
                let name = one(self)?;
                // the empty name is no file, though `Path("")` is the current folder
                atom(format!("{{ let n = {name}; !n.is_empty() && py::files::path(&**n).{method}() }}"), Ty::Bool)
            }
            "os.remove" | "os.unlink" => {
                let name = one(self)?;
                atom(self.up(&format!("py::files::os_remove({name})")), Ty::None)
            }
            "os.link" | "os.rename" | "os.replace" => {
                let slots = self.slots(g, path, &["src", "dst"], 2)?;
                let from = self.file_name(self.required(slots[0], g.offset)?)?;
                let to = self.file_name(self.required(slots[1], g.offset)?)?;
                let call = match path {
                    "os.link" => format!("py::files::os_link({from}, {to})"),
                    _ => format!("py::files::os_rename({from}, {to}, {})", path == "os.replace"),
                };
                atom(self.up(&call), Ty::None)
            }
            "os.mkdir" | "os.rmdir" => {
                if g.at.len() + g.named.len() > 1 {
                    return self.no(g.offset, format!("these arguments for {path}()"));
                }
                let (short, name) = (path.replace('.', "_"), one(self)?);
                atom(self.up(&format!("py::files::{short}({name})")), Ty::None)
            }
            "os.path.getsize" | "os.path.getmtime" => {
                let name = one(self)?;
                let (what, ty) = if path == "os.path.getsize" { ("size", Ty::Int) } else { ("modified", Ty::Float) };
                atom(format!("{}.{what}()", self.up(&format!("py::files::os_stat({name})"))), ty)
            }
            "os.stat" => {
                let name = one(self)?;
                atom(self.up(&format!("py::files::os_stat({name})")), Ty::Native("stat"))
            }
            "os.fstat" => {
                let number = self.int_at(g, 0)?;
                atom(self.up(&format!("py::files::os_fstat({number})")), Ty::Native("stat"))
            }
            "os.makedirs" => {
                let name = one(self)?;
                let ok = self.flag(g, "exist_ok", false)?;
                atom(self.up(&format!("py::files::os_makedirs({name}, {ok})")), Ty::None)
            }
            "os.listdir" => {
                let name = match g.at.first() {
                    Some(a) => self.file_name(a)?,
                    None => "&py::s(\".\")".to_string(),
                };
                atom(self.up(&format!("py::files::os_listdir({name})")), list(Ty::Str))
            }
            "os.getcwd" => atom("py::files::os_getcwd()", Ty::Str),
            "tempfile.gettempdir" => atom("py::files::tempfile_gettempdir()", Ty::Str),
            "os.getenv" | "os.environ.get" => {
                let name = self.str_at(g, 0)?;
                let got = format!("py::files::os_getenv({name})");
                match g.at.get(1) {
                    None => atom(got, opt(Ty::Str)),
                    Some(d) => {
                        let other = self.arg(d, &Ty::Str)?;
                        self.or_else(got, &Ty::Str, other)?
                    }
                }
            }
            _ => return Ok(None),
        }))
    }

    fn system(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match path {
            "sys.stdout.write" | "sys.stderr.write" => {
                let text = self.str_at(g, 0)?;
                let how = if path.contains("stderr") { "print_err" } else { "print" };
                atom(format!("{{ py::{how}({text}); ({text}).length() }}"), Ty::Int)
            }
            "sys.stdout.flush" | "sys.stderr.flush" => atom("py::flush()", Ty::None),
            "sys.setrecursionlimit" => {
                self.any_at(g, 0)?;
                atom("()", Ty::None)
            }
            _ => return Ok(None),
        }))
    }

    /// What follows the value, and the file, in `dumps` and `dump`
    fn json_options(&mut self, g: &Given) -> R<String> {
        // one left out without a word would change what is written
        if let Some(name) = g.named.iter().filter_map(|a| a.name.as_deref()).find(|n| matches!(*n, "allow_nan" | "cls" | "skipkeys")) {
            return self.no(g.offset, format!("{name}= in json.dumps"));
        }
        let indent = self.maybe_int(g.named("indent"))?;
        let sort = self.flag(g, "sort_keys", false)?;
        let ascii = self.flag(g, "ensure_ascii", true)?;
        let separators = match g.named("separators").filter(|a| !a.written().is_some_and(is_none)) {
            Some(a) => typed(&self.arg_as(a, &Ty::Opt(Box::new(tuple(vec![Ty::Str, Ty::Str]))))?),
            None => "None".to_string(),
        };
        let default = match g.named("default").filter(|a| !a.written().is_some_and(is_none)) {
            Some(a) => {
                let (make, ty) = self.inline(a, &[Ty::Any], &Ty::Any)?;
                let (f, v) = (self.temp("make"), self.temp("v"));
                let given = self.in_closure(|g| g.coerce(atom(format!("{f}({v})?"), ty), &Ty::Any))?;
                format!("Some({{ let mut {f} = {make}; &mut move |{v}: py::Value| -> py::Res<py::Value> {{ Ok({}) }} }})", given.own())
            }
            None => "None".to_string(),
        };
        Ok(format!("{indent}, {sort}, {ascii}, {separators}, {default}"))
    }

    fn json(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match name {
            "dumps" => {
                let value = self.read_at(g, 0)?;
                let options = self.json_options(g)?;
                atom(self.up(&format!("py::json::dumps({}, {options})", value.by_ref())), Ty::Str)
            }
            "dump" => {
                let value = self.read_at(g, 0)?;
                let file = self.arg_as(g.need(1)?, &FILE)?;
                let options = self.json_options(g)?;
                atom(self.up(&format!("py::json::dump({}, {}, {options})", value.by_ref(), file.by_ref())), Ty::None)
            }
            "load" => {
                let file = self.arg(g.need(0)?, &FILE)?;
                let file = if self.full(&file.ty) == Ty::Native("binary file") { file } else { self.coerce(file, &FILE)? };
                atom(self.up(&format!("py::json::load({})", file.by_ref())), Ty::Any)
            }
            "loads" => {
                let text = self.str_at(g, 0)?;
                atom(self.up(&format!("py::json::loads({text})")), Ty::Any)
            }
            _ => return Ok(None),
        }))
    }

    fn pickle(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match name {
            "dump" => {
                let value = self.read_at(g, 0)?;
                let file = self.arg_as(g.need(1)?, &Ty::Native("binary file"))?;
                atom(self.up(&format!("py::extra::pickle_dump({}, {})", value.by_ref(), file.by_ref())), Ty::None)
            }
            "load" => {
                let file = self.arg_as(g.need(0)?, &Ty::Native("binary file"))?;
                atom(self.up(&format!("py::extra::pickle_load({})", file.by_ref())), Ty::Any)
            }
            _ => return Ok(None),
        }))
    }

    /// Refuse more than `positional` arguments by position, any name that is not
    /// one of `names`, and an argument given both ways. The names are positions
    /// `first` onwards
    pub(super) fn check_taken(&self, g: &Given, what: &str, positional: usize, first: usize, names: &[&str]) -> R<()> {
        let named = g.named.iter().all(|a| {
            let at = a.name.as_deref().and_then(|n| names.iter().position(|known| *known == n));
            at.is_some_and(|i| g.at.len() <= first + i)
        });
        if g.at.len() <= positional && named && !g.at.iter().any(|a| a.star) {
            return Ok(());
        }
        self.no(g.offset, format!("these arguments for {what}()"))
    }

    /// Refuse a pattern written out in the source that the matcher cannot follow
    fn check_pattern(&mut self, g: &Given) -> R<()> {
        let found = match g.need(0)?.written() {
            Some(Expr::Constant(c)) => match &c.value {
                Constant::Str(pattern) => crate::runtime::regex::unsupported(pattern, false),
                Constant::Bytes(pattern) => {
                    let widened: String = pattern.iter().map(|c| *c as char).collect();
                    crate::runtime::regex::unsupported(&widened, true).map(|what| format!("{what} (a bytes pattern)"))
                }
                _ => None,
            },
            _ => None,
        };
        match found {
            Some(what) => self.no(g.offset, what),
            None => Ok(()),
        }
    }

    /// `re.search(pattern, text)` is the compiled pattern's method
    fn re(&mut self, name: &str, g: &Given, whole: X) -> R<Option<E>> {
        // where the flags come, and the other argument that may be named
        let (flags_at, extra): (usize, &str) = match name {
            "compile" => (1, "flags"),
            "split" => (3, "maxsplit"),
            "sub" => (4, "count"),
            _ => (2, "flags"),
        };
        if matches!(name, "compile" | "split" | "sub" | "search" | "match" | "fullmatch" | "findall" | "finditer") {
            self.check_call(g, &format!("re.{name}"), flags_at + 1, &["flags", extra])?;
        }
        self.check_pattern(g)?;
        let pattern = self.arg(g.need(0)?, &Ty::Unknown)?;
        let pattern = self.unopt(pattern);
        if self.full(&pattern.ty) == Ty::Any && matches!(name, "split" | "findall") {
            let text = self.arg(g.need(1)?, &Ty::Unknown)?;
            match self.full(&text.ty) {
                Ty::Unknown => return Ok(Some(E::unknown())),
                Ty::Str => {}
                _ => {
                    let text = self.coerce(text, &Ty::Any)?;
                    let limit = self.int_or(g.get(2, "maxsplit").filter(|_| name == "split"), "0")?;
                    let flags = self.int_or(g.get(flags_at, "flags"), "0")?;
                    let code = format!("py::regex::with_any({name:?}, {}, {}, {limit}, {flags})", pattern.by_ref(), text.by_ref());
                    return Ok(Some(atom(self.up(&code), list(Ty::Any))));
                }
            }
        }
        let pattern = match self.full(&pattern.ty) {
            Ty::Unknown => return Ok(Some(E::unknown())),
            Ty::Bytes => return Ok(Some(self.bytes_re(name, pattern, g, whole)?)),
            // known only while running, when it may turn out to be bytes
            Ty::Any => format!("&{}", self.up(&format!("py::regex::text_pattern({})", pattern.by_ref()))),
            _ => self.coerce(pattern, &Ty::Str)?.by_ref(),
        };
        let flags = self.int_or(g.get(flags_at, "flags"), "0")?;
        let compiled = atom(self.up(&format!("py::regex::compile({pattern}, {flags})")), REGEX);
        if name == "compile" {
            return Ok(Some(compiled));
        }
        if name == "escape" {
            return Ok(None);
        }
        let groups = g.at.first().and_then(Arg::written).and_then(text).map(|p| capture_count(p));
        let named = g.named.iter().filter(|a| a.name.as_deref() != Some("flags"));
        let rest: Vec<Arg> = g
            .at
            .iter()
            .skip(1)
            .take(flags_at - 1)
            .chain(named)
            .map(|a| Arg {
                value: match &a.value {
                    ArgValue::Written(e) => ArgValue::Written(e),
                    ArgValue::Done(e) => ArgValue::Done(e.clone()),
                },
                star: a.star,
                name: a.name.clone(),
                spread: a.spread,
            })
            .collect();
        if name == "findall" && groups.is_some_and(|n| n > 1) {
            let text = self.text_arg(&rest[0])?;
            let ty = list(Ty::VTuple(Box::new(Ty::Str)));
            return Ok(Some(atom(format!("{}.findall_groups({text})", compiled.head()), ty)));
        }
        Ok(Some(self.library_method(compiled, REGEX, name, rest, whole, &Ty::Unknown)?))
    }

    /// `defaultdict(factory)`: a dictionary that fills in what it is asked for
    fn defaultdict(&mut self, g: &Given, site: usize) -> R<E> {
        let k = self.t.site(site, 0);
        let v = self.t.site(site, 1);
        let ty = dict(k.clone(), v.clone());
        if g.at.len() > 1 || !g.named.is_empty() {
            return self.no(g.offset, "defaultdict with entries to start from");
        }
        let types = format!("py::Dict::<{}, {}>", self.rust(&k), self.rust(&v));
        let nothing = atom(format!("{types}::defaulting_nothing()"), ty.clone());
        let Some(first) = g.at.first() else { return Ok(nothing) };
        let Some(factory) = first.written().filter(|_| !first.star) else {
            return self.no(g.offset, "this factory for defaultdict");
        };
        if is_none(factory) {
            return Ok(nothing);
        }
        let name = match factory {
            Expr::Name(n) => Some(n.id.as_str()),
            _ => None,
        };
        let defined = |g: &Gen, n: &str| g.is_variable(n) || g.m.top_funcs.contains_key(n) || g.m.class_ids.contains_key(n) || g.m.funcs[0].names.contains_key(n);
        if let Some(kind @ ("int" | "float" | "str" | "bool" | "list" | "dict" | "set" | "tuple")) = name.filter(|n| !defined(self, n)) {
            let Some(made) = self.builtin(kind, Vec::new(), factory, &v)? else {
                return self.no(g.offset, "this factory for defaultdict");
            };
            let made = self.put_made(made, &v)?;
            let shown = format!("<class '{kind}'>");
            return Ok(atom(format!("{types}::defaulting({shown:?}, || Ok({}))", typed(&made)), ty));
        }
        let full = self.path(factory);
        if full.as_deref() == Some("collections.Counter") {
            let made = self.counter(&Given::new(Vec::new(), g.offset), factory as *const Expr as usize)?;
            let made = self.put_made(made, &v)?;
            return Ok(atom(format!("{types}::defaulting(\"<class 'collections.Counter'>\", || Ok({}))", typed(&made)), ty));
        }
        let deque = full.as_deref() == Some("collections.deque");
        let shown = match name {
            _ if deque => "<class 'collections.deque'>".to_string(),
            Some(n) if self.m.class_ids.contains_key(n) => format!("<class '__main__.{n}'>"),
            Some(n) if self.m.top_funcs.contains_key(n) => format!("<function {n} at 0x000000000000>"),
            _ => "<function <lambda> at 0x000000000000>".to_string(),
        };
        let f = self.expr(factory, &Ty::Func(Vec::new(), Box::new(v.clone())))?;
        let local = self.temp("make");
        let made = self.call_value(E::atom(local.clone(), f.ty.clone()), Vec::new(), g.offset)?;
        let made = self.put_made(made, &v)?;
        let code = format!("{{ let {local} = {}; {types}::defaulting({shown:?}, move || Ok({})) }}", f.own(), typed(&made));
        Ok(atom(code, ty))
    }

    /// `Counter(...)`
    fn counter(&mut self, g: &Given, site: usize) -> R<E> {
        let k = self.t.site(site, 0);
        let ty = self.t.counter(k.clone(), site);
        let Ty::Dict(_, v) = &ty else { return Ok(E::unknown()) };
        if !matches!(self.full(v), Ty::Int | Ty::Any) {
            return self.no(g.offset, "a Counter holding anything but numbers");
        }
        let zero = self.coerce(atom("0i64", Ty::Int), v)?;
        let made = format!("py::Dict::<{}, {}>::counting({})", self.rust(&k), self.rust(v), typed(&zero));
        if g.at.is_empty() && g.named.is_empty() {
            return Ok(atom(made, ty));
        }
        let out = self.temp("counter");
        let steps = self.count_into(&out, &ty, "+", "Counter()", g)?;
        Ok(atom(format!("{{ let {out} = {made}; {steps}{out} }}"), ty))
    }

    /// Add what is given to the `Counter` in the variable `out`, or take it away
    fn count_into(&mut self, out: &str, ty: &Ty, op: &str, what: &str, g: &Given) -> R<String> {
        let Ty::Dict(k, v) = ty else { return Ok(String::new()) };
        if g.at.len() > 1 || g.at.iter().any(|a| a.star) {
            return self.no(g.offset, format!("these arguments for {what}"));
        }
        let mut steps = String::new();
        if let Some(a) = g.at.first().filter(|a| !a.written().is_some_and(is_none)) {
            let from = self.arg(a, &Ty::Unknown)?;
            let call = match self.t.see(&from.ty) {
                Ty::Unknown => return Ok(steps),
                // the counts are copied: what they come from need not be a Counter
                Ty::Dict(..) => {
                    let copy = atom(format!("py::Dict::collect({}.items())", from.head()), self.t.fresh(&self.t.see(&from.ty)));
                    format!("count_all({op:?}, {}.items())", self.coerce(copy, ty)?.head())
                }
                Ty::Any => {
                    self.t.flow(&Ty::Any, k);
                    format!("count_value({op:?}, {}, {})", from.by_ref(), self.item_closure(&Ty::Any, k)?)
                }
                Ty::Opt(_) => return self.no(g.offset, format!("{what} of a value that may be None")),
                _ => {
                    steps.push_str(&self.count_loop(out, k, op, a)?);
                    String::new()
                }
            };
            if !call.is_empty() {
                steps.push_str(&format!("{}; ", self.up(&format!("{out}.{call}"))));
            }
        }
        for a in &g.named {
            let Some(name) = &a.name else { return self.no(g.offset, format!("** in {what}")) };
            let key = self.put_made(E::text(name), k)?;
            let count = self.item(a, v)?;
            steps.push_str(&format!("{}; ", self.up(&format!("{out}.count_all({op:?}, std::iter::once(({}, {})))", typed(&key), typed(&count)))));
        }
        Ok(steps)
    }

    /// Count each item as it comes, which a generator may look at
    fn count_loop(&mut self, out: &str, k: &Ty, op: &str, a: &Arg) -> R<String> {
        let start = format!("{}; ", self.up(&format!("{out}.count_each({op:?}, std::iter::empty())")));
        if let Some(Expr::GeneratorExp(x)) = a.written() {
            let body = self.loops(&x.generators, "", &mut |g| {
                let key = g.put(&x.elt, k)?;
                Ok(format!("{};", g.up(&format!("{out}.count_one({op:?}, {})", typed(&key)))))
            })?;
            return Ok(format!("{start}{body} "));
        }
        if a.written().is_some_and(|e| matches!(e, Expr::List(_) | Expr::ListComp(_))) {
            let keys = self.iter_arg_as(a, k)?;
            return Ok(format!("{start}{}; ", self.up(&format!("{out}.count_each({op:?}, {keys})"))));
        }
        self.header = true;
        let (items, ty) = self.iter_arg(a)?;
        let v = self.temp("item");
        let key = self.put_made(E::atom(v.clone(), ty), k)?;
        let body = self.up(&format!("{out}.count_one({op:?}, {})", typed(&key)));
        Ok(format!("{start}for {v} in {items} {{ {body}; }}{} ", self.check_generator()))
    }

    /// Pairs given to `update` of a dict that only may be a `Counter`, and
    /// whose keys are not pairs
    fn gives_entries(&mut self, k: &Ty, g: &Given) -> R<bool> {
        let (Some(a), false) = (g.at.first(), matches!(self.full(k), Ty::Unknown | Ty::Any | Ty::Tuple(_) | Ty::VTuple(_))) else { return Ok(false) };
        let from = self.arg(a, &Ty::Unknown)?;
        Ok(match self.t.see(&from.ty) {
            Ty::List(t) | Ty::Set(t) | Ty::Iter(t) | Ty::VTuple(t) | Ty::Deque(t) => matches!(self.t.see(&t), Ty::Tuple(two) if two.len() == 2),
            _ => false,
        })
    }

    /// What a `Counter` has, or does differently from other dicts
    fn counter_method(&mut self, obj: &E, ty: &Ty, name: &str, g: &Given) -> R<Option<E>> {
        let Ty::Dict(k, v) = ty else { return Ok(None) };
        let c = obj.head();
        let most = match name {
            "update" if g.named.is_empty() && self.gives_entries(k, g)? => return Ok(None),
            "update" | "subtract" => {
                let out = self.temp("counter");
                let steps = self.count_into(&out, ty, if name == "update" { "+" } else { "-" }, &format!("Counter.{name}"), g)?;
                return Ok(Some(atom(format!("{{ let {out} = {}; {steps}}}", obj.own()), Ty::None)));
            }
            "most_common" => 1,
            "elements" | "total" | "copy" => 0,
            _ => return Ok(None),
        };
        self.check_taken(g, &format!("Counter.{name}"), most, 0, &["n"][..most])?;
        Ok(Some(match name {
            "most_common" => {
                let n = self.maybe_int(g.get(0, "n"))?;
                atom(self.up(&format!("{c}.most_common({n})")), list(tuple(vec![self.t.see(k), self.t.see(v)])))
            }
            "elements" => atom(self.up(&format!("{c}.elements()")), Ty::Iter(Box::new(self.t.see(k)))),
            "total" => atom(self.up(&format!("{c}.total()")), self.t.see(v)),
            _ => atom(format!("{c}.copy()"), ty.clone()),
        }))
    }

    fn other_module(&mut self, path: &str, g: &Given, whole: X) -> R<Option<E>> {
        let site = whole as *const Expr as usize;
        Ok(Some(match path {
            "argparse.ArgumentParser" => self.argument_parser(g)?,
            "collections.ChainMap" => {
                let k = self.t.site(site, 0);
                let v = self.t.site(site, 1);
                let dty = dict(k.clone(), v.clone());
                let out = self.temp("cm");
                let mut steps = vec![format!("let {out} = py::Dict::<{}, {}>::new(vec![]);", self.rust(&k), self.rust(&v))];
                for a in g.at.iter().rev() {
                    let m = self.arg_as(a, &dty)?;
                    steps.push(format!("{out}.update({}.items());", m.head()));
                }
                atom(format!("{{ {} {out} }}", steps.join(" ")), dty)
            }
            "collections.defaultdict" => self.defaultdict(g, site)?,
            "collections.Counter" => self.counter(g, site)?,
            "collections.deque" => {
                let part = self.t.site(site, 0);
                let items = match g.get(0, "iterable") {
                    Some(a) => self.iter_arg_as(a, &part)?,
                    None => format!("std::iter::empty::<{}>()", self.rust(&part)),
                };
                let limit = self.maybe_int(g.get(1, "maxlen"))?;
                atom(format!("py::Deque::new({items}, {limit})"), Ty::Deque(Box::new(part)))
            }
            "shlex.split" => {
                let text = self.str_at(g, 0)?;
                atom(self.up(&format!("py::extra::shlex_split({text})")), list(Ty::Str))
            }
            "pathlib.Path" | "pathlib.PurePath" => {
                let Some((first, rest)) = g.at.split_first() else { return Ok(Some(atom("py::files::path(\".\")", PATH))) };
                let start = self.arg(first, &Ty::Str)?;
                let mut code = match self.t.see(&start.ty) {
                    Ty::Native("path") => start.own(),
                    Ty::Any => format!("py::files::path(&*{})", self.up(&format!("py::files::fs_name({})", start.by_ref()))),
                    _ => format!("py::files::path(&**{})", self.coerce(start, &Ty::Str)?.by_ref()),
                };
                for part in rest {
                    code = format!("{code}.join(&**{})", self.file_name(part)?);
                }
                atom(code, PATH)
            }
            "csv.writer" => {
                let file = self.arg_as(g.need(0)?, &FILE)?;
                let delimiter = match g.named("delimiter") {
                    Some(a) => self.arg_as(a, &Ty::Str)?.own(),
                    None => "py::s(\",\")".to_string(),
                };
                atom(format!("py::extra::CsvWriter({}, {delimiter})", file.own()), Ty::Native("csvwriter"))
            }
            "csv.reader" => {
                let file = self.arg_as(g.need(0)?, &FILE)?;
                let delimiter = match g.named("delimiter") {
                    Some(a) => self.text_arg(a)?,
                    None => "&py::s(\",\")".to_string(),
                };
                atom(self.up(&format!("py::extra::csv_rows({}, {delimiter})", file.by_ref())), list(list(Ty::Str)))
            }
            "datetime.datetime.strptime" => {
                let (text, format) = (self.str_at(g, 0)?, self.str_at(g, 1)?);
                atom(self.up(&format!("py::extra::DateTime::strptime({text}, {format})")), Ty::Native("datetime"))
            }
            "datetime.datetime" | "datetime.date" => {
                let mut parts = Vec::new();
                for i in 0..g.at.len() {
                    parts.push(self.int_at(g, i)?);
                }
                let (name, size) = if path == "datetime.date" { ("new_date", 3) } else { ("new", 6) };
                if parts.len() < 3 || parts.len() > size {
                    return Ok(None);
                }
                parts.resize(size, "0".to_string());
                atom(self.up(&format!("py::extra::DateTime::{name}({})", parts.join(", "))), Ty::Native("datetime"))
            }
            "copy.copy" => {
                let e = self.arg(g.need(0)?, &Ty::Unknown)?;
                match self.t.see(&e.ty) {
                    Ty::List(_) | Ty::Dict(..) | Ty::Set(_) | Ty::Deque(_) => atom(format!("{}.copy()", e.head()), e.ty),
                    Ty::Int | Ty::Float | Ty::Str | Ty::Bytes | Ty::Bool | Ty::None | Ty::Unknown => e,
                    _ => return Ok(None),
                }
            }
            _ => return Ok(None),
        }))
    }

    // ------------------------------------------- methods of built-ins ----

    /// `p.parents`, which is walked and sliced as a tuple, as one
    pub(super) fn as_sequence(&self, e: E) -> E {
        match self.t.see(&e.ty) {
            Ty::Native("path parents") => atom(format!("{}.all()", e.head()), Ty::VTuple(Box::new(PATH))),
            _ => e,
        }
    }

    pub fn library_attribute(&mut self, obj: &E, ty: &Ty, name: &str) -> Option<E> {
        let head = obj.head();
        Some(match (ty, name) {
            (Ty::Native("path"), "name" | "stem" | "suffix") => atom(format!("{head}.{name}()"), Ty::Str),
            (Ty::Native("file" | "binary file"), "name" | "mode") => atom(format!("{head}.{name}()"), Ty::Str),
            (Ty::Native("file" | "binary file"), "closed") => atom(format!("{head}.closed()"), Ty::Bool),
            (Ty::Native("stat"), "st_size") => atom(format!("{head}.size()"), Ty::Int),
            (Ty::Native("stat"), "st_mtime") => atom(format!("{head}.modified()"), Ty::Float),
            (Ty::Native("path"), "parents") => atom(format!("{head}.parents()"), Ty::Native("path parents")),
            (Ty::Native("path"), "parent") => atom(format!("{head}.parent()"), PATH),
            (Ty::Native("datetime"), "year" | "month" | "day" | "hour" | "minute" | "second") => atom(format!("{head}.{name}"), Ty::Int),
            (Ty::Native("namespace"), _) => atom(self.up(&format!("{head}.get({name:?})")), Ty::Any),
            (Ty::Native("socket"), "family" | "proto") => atom(format!("{head}.{name}()"), Ty::Int),
            (Ty::Native("socket"), "type") => atom(format!("{head}.kind()"), Ty::Int),
            (Ty::Native(kind @ ("thread" | "server")), _) => return self.threading_attribute(obj, kind, name),
            (Ty::Native("hash"), "name") => atom(format!("{head}.name()"), Ty::Str),
            (Ty::Native("hash"), "digest_size" | "block_size") => atom(format!("{head}.{name}()"), Ty::Int),
            (Ty::Native("logger"), "name") => atom(format!("{head}.name()"), Ty::Str),
            (Ty::Native("logger"), "level") => atom(format!("{head}.level()"), Ty::Int),
            (Ty::Native("match"), "lastgroup") => atom(format!("{head}.lastgroup()"), opt(Ty::Str)),
            _ => return None,
        })
    }

    pub fn library_method(&mut self, obj: E, ty: Ty, name: &str, args: Vec<Arg>, whole: X, want: &Ty) -> R<E> {
        let offset = at(whole);
        let g = Given::new(args, offset);
        if self.t.may_count(&ty) {
            if let Some(made) = self.counter_method(&obj, &ty, name, &g)? {
                return Ok(made);
            }
        }
        if let Some((kind, most, names)) = signature(&ty, name) {
            // the names stand for the last of the positional arguments
            self.check_taken(&g, &format!("{kind}.{name}"), most, most.saturating_sub(names.len()), names)?;
        }
        if g.named.iter().any(|a| a.spread) {
            return self.no(g.offset, format!("** in {name}()"));
        }
        let made = match &ty {
            Ty::Str => self.str_method(&obj, name, &g)?,
            Ty::Bytes => self.bytes_method(&obj, name, &g)?,
            Ty::Native("bytes regex") => self.bytes_regex_method(&obj, name, &g)?,
            Ty::List(t) => self.list_method(&obj, t, name, &g)?,
            Ty::Deque(t) => self.deque_method(&obj, t, name, &g)?,
            Ty::Dict(k, v) => self.dict_method(&obj, k, v, name, &g)?,
            Ty::Set(t) => self.set_method(&obj, t, name, &g)?,
            Ty::Tuple(_) | Ty::VTuple(_) => self.tuple_method(&obj, name, &g)?,
            Ty::Native("file") => self.file_method(&obj, name, &g)?,
            Ty::Native("bytearray") => self.bytearray_method(&obj, name, &g)?,
            Ty::Native("binary file") => self.binary_file_method(&obj, name, &g)?,
            Ty::Native("hash") => self.hash_method(&obj, name, &g)?,
            Ty::Native("path") => self.path_method(&obj, name, &g)?,
            Ty::Native("match") => self.match_method(&obj, name, &g)?,
            Ty::Native("regex") => self.regex_method(&obj, name, &g)?,
            Ty::Native("csvwriter") => self.csv_method(&obj, name, &g)?,
            Ty::Native("datetime") => self.date_method(&obj, name, &g)?,
            Ty::Native("argparser") => self.argparser_method(&obj, name, &g)?,
            Ty::Native("logger") => self.logger_method(&obj, name, &g)?,
            Ty::Native("socket") => self.socket_method(&obj, name, &g)?,
            Ty::Native(kind @ ("thread" | "lock" | "event" | "queue" | "server" | "stream")) => self.threading_method(&obj, kind, name, &g)?,
            Ty::Float if name == "is_integer" => Some(atom(format!("({}.fract() == 0.0)", obj.head()), Ty::Bool)),
            _ => None,
        };
        let _ = want;
        match made {
            Some(made) => Ok(made),
            None => self.no(offset, format!("the method {name} of {}", self.show(&ty))),
        }
    }

    fn bytearray_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let code = match name {
            "append" => {
                let byte = self.arg_as(g.need(0)?, &Ty::Int)?;
                self.up(&format!("{}.append({})", obj.head(), byte.own()))
            }
            "extend" => {
                let data = self.bytes_like(g.need(0)?)?;
                format!("{{ let a = {}.clone(); let v = {}; a.extend(&v) }}", obj.head(), data.own())
            }
            _ => return Ok(None),
        };
        Ok(Some(atom(code, Ty::None)))
    }

    fn str_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let s = obj.head();
        let text = |code: String| atom(code, Ty::Str);
        Ok(Some(match name {
            "lower" | "upper" | "capitalize" | "swapcase" | "title" => text(format!("{s}.{name}()")),
            "casefold" => text(format!("{s}.lower()")),
            "encode" => self.str_encoding(&s, g)?,
            "strip" | "lstrip" | "rstrip" => {
                let chars = self.maybe_str(g.at.first())?;
                text(format!("{s}.{name}({chars})"))
            }
            "removeprefix" | "removesuffix" => {
                let part = self.str_at(g, 0)?;
                text(format!("{s}.{name}({part})"))
            }
            "split" | "rsplit" => {
                let sep = self.maybe_str(g.get(0, "sep"))?;
                let limit = self.int_or(g.get(1, "maxsplit"), "-1")?;
                atom(self.up(&format!("{s}.{name}({sep}, {limit})")), list(Ty::Str))
            }
            "splitlines" => {
                let keep = match g.get(0, "keepends") {
                    Some(a) => {
                        let flag = self.arg(a, &Ty::Bool)?;
                        self.truth(&flag)
                    }
                    None => "false".to_string(),
                };
                atom(format!("{s}.splitlines({keep})"), list(Ty::Str))
            }
            "partition" | "rpartition" => {
                let sep = self.str_at(g, 0)?;
                atom(format!("{s}.{name}({sep})"), tuple(vec![Ty::Str; 3]))
            }
            "join" => {
                let items = self.iter_arg_as(g.need(0)?, &Ty::Str)?;
                text(format!("{s}.join({items})"))
            }
            "replace" => {
                let (old, new) = (self.str_at(g, 0)?, self.str_at(g, 1)?);
                let limit = self.int_or(g.get(2, "count"), "-1")?;
                text(format!("{s}.swap({old}, {new}, {limit})"))
            }
            "startswith" | "endswith" => {
                let end = name == "endswith";
                let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
                let bounded = g.at.len() > 1;
                let test = |text: &str, part: &str| match (bounded, end) {
                    (false, false) => format!("{text}.starts({part})"),
                    (false, true) => format!("{text}.ends({part})"),
                    (true, _) => format!("{text}.affixed({part}, from, to, {end})"),
                };
                let bounds = if bounded { format!("let (from, to) = ({start}, {stop}); ") } else { String::new() };
                if let Some(Expr::Tuple(t)) = g.need(0)?.written() {
                    let v = self.temp("v");
                    let mut tests = Vec::new();
                    for e in &t.elts {
                        let part = self.as_type(e, &Ty::Str)?.by_ref();
                        tests.push(test(&v, &part));
                    }
                    let all = if tests.is_empty() { "false".to_string() } else { tests.join(" || ") };
                    return Ok(Some(atom(format!("{{ let {v} = &{s}; {bounds}{all} }}"), Ty::Bool)));
                }
                let part = self.str_at(g, 0)?;
                let test = test(&s, &part);
                atom(if bounded { format!("{{ {bounds}{test} }}") } else { test }, Ty::Bool)
            }
            "find" | "rfind" | "index" | "rindex" => {
                let part = self.str_at(g, 0)?;
                let last = name.starts_with('r');
                let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
                if name.ends_with("index") {
                    atom(self.up(&format!("{s}.index_of({part}, {start}, {stop}, {last})")), Ty::Int)
                } else {
                    atom(format!("{s}.position({part}, {start}, {stop}, {last})"), Ty::Int)
                }
            }
            "count" => {
                let part = self.str_at(g, 0)?;
                let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
                atom(format!("{s}.count_of({part}, {start}, {stop})"), Ty::Int)
            }
            "isdigit" | "isalpha" | "isalnum" | "isspace" | "isupper" | "islower" | "isidentifier" => atom(format!("{s}.{name}()"), Ty::Bool),
            "isnumeric" | "isdecimal" => atom(format!("{s}.isdigit()"), Ty::Bool),
            "ljust" | "rjust" | "center" => {
                let width = self.int_at(g, 0)?;
                let fill = match g.at.get(1) {
                    Some(a) => self.text_arg(a)?,
                    None => "&py::s(\" \")".to_string(),
                };
                text(format!("{s}.{name}({width}, {fill})"))
            }
            "zfill" => {
                let width = self.int_at(g, 0)?;
                text(format!("{s}.zfill({width})"))
            }
            "expandtabs" => {
                let size = self.int_or(g.get(0, "tabsize"), "8")?;
                text(format!("{s}.expandtabs({size})"))
            }
            "format" => {
                let mut pos = Vec::new();
                for a in &g.at {
                    pos.push(self.arg_as(a, &Ty::Any)?.own());
                }
                let mut kw = Vec::new();
                for a in &g.named {
                    if let Some(k) = &a.name {
                        kw.push(format!("({k:?}, {})", self.arg_as(a, &Ty::Any)?.own()));
                    } else {
                        return self.no(g.offset, "str.format with **kwargs");
                    }
                }
                atom(self.up(&format!("py::str_format({}, &[{}], &[{}])", obj.by_ref(), pos.join(", "), kw.join(", "))), Ty::Str)
            }
            _ => return Ok(None),
        }))
    }

    /// `x.sort(key=..., reverse=...)`
    fn sort(&mut self, obj: &E, item: &Ty, g: &Given) -> R<E> {
        let reverse = self.reverse_flag(g)?;
        Ok(match g.named("key").filter(|k| !k.written().is_some_and(is_none)) {
            Some(k) => {
                let item = self.t.see(item);
                let (f, _) = self.inline(k, &[item], &Ty::Unknown)?;
                atom(self.up(&format!("{}.sort_by({f}, {reverse})", obj.head())), Ty::None)
            }
            None => atom(self.up(&format!("{}.sort({reverse})", obj.head())), Ty::None),
        })
    }

    fn list_method(&mut self, obj: &E, item: &Ty, name: &str, g: &Given) -> R<Option<E>> {
        let l = obj.head();
        let none = |code: String| atom(code, Ty::None);
        Ok(Some(match name {
            "append" => {
                let v = self.item(g.need(0)?, item)?;
                // work out the value first: it may read the same list
                let t = self.temp("v");
                none(format!("{{ let {t} = {}; {l}.append({t}) }}", typed(&v)))
            }
            "extend" => {
                let items = self.iter_arg_as(g.need(0)?, item)?;
                none(format!("{l}.extend({items})"))
            }
            "insert" => {
                let i = self.int_at(g, 0)?;
                let v = self.item(g.need(1)?, item)?;
                none(format!("{l}.insert({i}, {})", typed(&v)))
            }
            "pop" => {
                let code = match g.at.first() {
                    Some(_) => format!("{l}.pop_at({})", self.int_at(g, 0)?),
                    None => format!("{l}.pop()"),
                };
                atom(self.up(&code), self.t.see(item))
            }
            "index" if g.at.len() > 1 => {
                let v = self.item(g.need(0)?, item)?;
                let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
                atom(self.up(&format!("{l}.index_between({}, {start}, {stop})", typed_ref(&v))), Ty::Int)
            }
            "remove" | "index" | "count" => {
                let v = self.item(g.need(0)?, item)?;
                let call = format!("{l}.{name}({})", typed_ref(&v));
                match name {
                    "remove" => none(self.up(&call)),
                    "index" => atom(self.up(&call), Ty::Int),
                    _ => atom(call, Ty::Int),
                }
            }
            "clear" | "reverse" => none(format!("{l}.{name}()")),
            "copy" => atom(format!("{l}.copy()"), self.t.fresh(&obj.ty)),
            "sort" => self.sort(obj, item, g)?,
            _ => return Ok(None),
        }))
    }

    fn deque_method(&mut self, obj: &E, item: &Ty, name: &str, g: &Given) -> R<Option<E>> {
        let d = obj.head();
        let none = |code: String| atom(code, Ty::None);
        Ok(Some(match name {
            "append" | "appendleft" => {
                let v = self.item(g.need(0)?, item)?;
                let t = self.temp("v");
                none(format!("{{ let {t} = {}; {d}.{name}({t}) }}", typed(&v)))
            }
            "pop" | "popleft" => atom(self.up(&format!("{d}.{name}()")), self.t.see(item)),
            "extend" => {
                let items = self.iter_arg_as(g.need(0)?, item)?;
                none(format!("{d}.extend({items})"))
            }
            "clear" | "reverse" => none(format!("{d}.{name}()")),
            "copy" => atom(format!("{d}.copy()"), self.t.fresh(&obj.ty)),
            "rotate" => {
                let n = self.int_or(g.at.first(), "1")?;
                none(format!("{d}.rotate({n})"))
            }
            _ => return Ok(None),
        }))
    }

    fn dict_method(&mut self, obj: &E, k: &Ty, v: &Ty, name: &str, g: &Given) -> R<Option<E>> {
        let d = obj.head();
        let value = self.t.see(v);
        Ok(Some(match name {
            "get" => {
                let key = self.item(g.need(0)?, k)?;
                let key = typed_ref(&key);
                match g.at.get(1) {
                    Some(a) if !(a.written().is_some_and(is_none)) => {
                        let other = self.arg(a, &value)?;
                        let all = self.t.join(&value, &other.ty);
                        if self.full(&all) == self.full(&value) {
                            let other = self.coerce(other, &all)?;
                            atom(format!("{d}.get_or({key}, {})", typed(&other)), value)
                        } else {
                            self.or_else(format!("{d}.get({key})"), &value, other)?
                        }
                    }
                    _ if value == Ty::Any => atom(format!("{d}.get_or({key}, py::Value::None)"), Ty::Any),
                    _ if matches!(value, Ty::Opt(_)) => atom(format!("{d}.get({key}).flatten()"), value),
                    _ => atom(format!("{d}.get({key})"), opt(value)),
                }
            }
            "keys" => atom(format!("py::List::collect({d}.iter())"), list(self.t.see(k))),
            "values" => atom(format!("py::List::collect({d}.values())"), list(value)),
            "items" => atom(format!("py::List::collect({d}.items())"), list(tuple(vec![self.t.see(k), value]))),
            "pop" => {
                let key = self.item(g.need(0)?, k)?;
                let key = typed_ref(&key);
                match g.at.get(1) {
                    None => atom(self.up(&format!("{d}.pop({key})")), value),
                    Some(a) if a.written().is_some_and(is_none) && value != Ty::Any => atom(format!("{d}.pop({key}).ok()"), opt(value)),
                    Some(a) => {
                        let other = self.item(a, v)?;
                        atom(format!("{d}.pop_or({key}, {})", typed(&other)), value)
                    }
                }
            }
            "popitem" => atom(self.up(&format!("{d}.popitem()")), tuple(vec![self.t.see(k), value])),
            "setdefault" => {
                let key = self.item(g.need(0)?, k)?;
                let other = match g.at.get(1) {
                    Some(a) => self.item(a, v)?,
                    None => {
                        let none = atom("()", Ty::None);
                        self.put_made(none, v)?
                    }
                };
                atom(format!("{d}.setdefault({}, {})", typed(&key), typed(&other)), self.t.see(v))
            }
            "update" => {
                let mut steps = Vec::new();
                if let Some(a) = g.at.first() {
                    let hint = obj.ty.clone();
                    let mut other = self.arg(a, &hint)?;
                    if self.t.may_count(&other.ty) && !self.t.may_count(&hint) {
                        other = atom(format!("py::Dict::collect({}.items())", other.head()), self.t.plain(&other.ty));
                    }
                    steps.push(match self.t.see(&other.ty) {
                        Ty::Dict(..) | Ty::Any => format!("{d}.update({}.items());", self.coerce(other, &hint)?.head()),
                        _ => format!("{d}.update_pairs({});", self.iter_arg_as(a, &tuple(vec![k.clone(), v.clone()]))?),
                    });
                }
                atom(format!("{{ {} }}", steps.join(" ")), Ty::None)
            }
            "clear" => atom(format!("{d}.clear()"), Ty::None),
            "copy" => atom(format!("{d}.copy()"), self.t.fresh(&obj.ty)),
            _ => return Ok(None),
        }))
    }

    fn set_method(&mut self, obj: &E, item: &Ty, name: &str, g: &Given) -> R<Option<E>> {
        let s = obj.head();
        let none = |code: String| atom(code, Ty::None);
        Ok(Some(match name {
            "add" => {
                let v = self.item(g.need(0)?, item)?;
                let t = self.temp("v");
                none(format!("{{ let {t} = {}; {s}.add({t}) }}", typed(&v)))
            }
            "discard" | "remove" => {
                let v = self.item(g.need(0)?, item)?;
                let call = format!("{s}.{name}({})", typed_ref(&v));
                none(if name == "remove" { self.up(&call) } else { call })
            }
            "pop" => atom(self.up(&format!("{s}.pop()")), self.t.see(item)),
            "clear" => none(format!("{s}.clear()")),
            "update" => {
                let items = self.iter_arg_as(g.need(0)?, item)?;
                none(format!("{s}.update({items})"))
            }
            "copy" => atom(format!("{s}.copy()"), self.t.fresh(&obj.ty)),
            "union" | "intersection" | "difference" | "symmetric_difference" | "issubset" | "issuperset" | "isdisjoint" => {
                let part = self.t.see(item);
                let other = self.iter_arg_as(g.need(0)?, item)?;
                let other = format!("py::Set::collect({other})");
                match name {
                    "issubset" | "isdisjoint" => atom(format!("{s}.{name}(&{other})"), Ty::Bool),
                    "issuperset" => atom(format!("{other}.issubset(&{s})"), Ty::Bool),
                    _ => atom(format!("{s}.{name}(&{other})"), set(part)),
                }
            }
            _ => return Ok(None),
        }))
    }

    fn tuple_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        if !matches!(name, "index" | "count") {
            return Ok(None);
        }
        let (items, ty) = self.iter_of(obj.clone(), g.offset)?;
        let whole = format!("py::Tup::new({items}.collect())");
        let v = self.item(g.need(0)?, &ty)?;
        if g.at.len() > 1 {
            let (start, stop) = (self.maybe_int(g.at.get(1))?, self.maybe_int(g.at.get(2))?);
            let call = format!("{whole}.index_between({}, {start}, {stop})", typed_ref(&v));
            return Ok(Some(atom(self.up(&call), Ty::Int)));
        }
        let call = format!("{whole}.{name}({})", typed_ref(&v));
        Ok(Some(atom(if name == "index" { self.up(&call) } else { call }, Ty::Int)))
    }

    fn file_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let f = obj.head();
        Ok(Some(match name {
            "write" => {
                let text = self.str_at(g, 0)?;
                atom(self.up(&format!("{f}.write({text})")), Ty::Int)
            }
            "writelines" => {
                let items = self.iter_arg_as(g.need(0)?, &Ty::Str)?;
                atom(self.up(&format!("{f}.writelines({items})")), Ty::None)
            }
            "read" => {
                let count = self.maybe_int(g.at.first())?;
                atom(self.up(&format!("{f}.read({count})")), Ty::Str)
            }
            "readline" => atom(self.up(&format!("{f}.readline()")), Ty::Str),
            "readlines" => atom(self.up(&format!("{f}.readlines()")), list(Ty::Str)),
            "fileno" => atom(self.up(&format!("{f}.fileno()")), Ty::Int),
            "seek" => {
                let (to, from) = (self.int_at(g, 0)?, self.int_or(g.at.get(1), "0")?);
                if to != "0i64" && to != "0" || from != "0i64" && from != "0" {
                    return self.no(g.offset, "seek() in a file of text to anywhere but its start");
                }
                atom(self.up(&format!("{f}.seek({to}, {from})")), Ty::Int)
            }
            "close" | "flush" => atom(self.up(&format!("{f}.{name}()")), Ty::None),
            _ => return Ok(None),
        }))
    }

    fn binary_file_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let f = obj.head();
        Ok(Some(match name {
            "write" => {
                let data = self.bytes_like(g.need(0)?)?.by_ref();
                atom(self.up(&format!("{f}.write_data({data})")), Ty::Int)
            }
            "writelines" => {
                let items = self.iter_bytes(g.need(0)?)?;
                atom(self.up(&format!("{f}.writelines_data({items})")), Ty::None)
            }
            "read" => {
                let count = self.maybe_int(g.at.first())?;
                atom(self.up(&format!("{f}.read_data({count})")), Ty::Bytes)
            }
            "readline" => atom(self.up(&format!("{f}.readline_bytes()")), Ty::Bytes),
            "readlines" => atom(self.up(&format!("{f}.readlines_bytes()")), list(Ty::Bytes)),
            "tell" | "fileno" => atom(self.up(&format!("{f}.{name}()")), Ty::Int),
            "seek" => {
                let (to, from) = (self.int_at(g, 0)?, self.int_or(g.at.get(1), "0")?);
                atom(self.up(&format!("{f}.seek({to}, {from})")), Ty::Int)
            }
            "close" | "flush" => atom(self.up(&format!("{f}.{name}()")), Ty::None),
            _ => return Ok(None),
        }))
    }

    /// `ArgumentParser(...)`
    fn argument_parser(&mut self, g: &Given) -> R<E> {
        const NAMES: [&str; 7] = ["prog", "usage", "description", "epilog", "formatter_class", "add_help", "allow_abbrev"];
        let slots = self.slots(g, "ArgumentParser", &NAMES, 1)?;
        let mut fields = Vec::new();
        for (name, a) in NAMES.iter().zip(slots) {
            let Some(a) = a.filter(|a| !a.written().is_some_and(is_none)) else { continue };
            let value = match *name {
                "formatter_class" => {
                    let layout = match a.written().and_then(last_name) {
                        Some("HelpFormatter") => "Plain",
                        Some("RawDescriptionHelpFormatter") => "RawDescription",
                        Some("RawTextHelpFormatter") => "RawText",
                        Some("ArgumentDefaultsHelpFormatter") => "ShowDefaults",
                        _ => return self.no(g.offset, "this formatter_class"),
                    };
                    format!("py::argparse::Layout::{layout}")
                }
                "add_help" | "allow_abbrev" => self.truth_arg(a)?,
                _ => {
                    let text = self.arg_as(a, &Ty::Opt(Box::new(Ty::Str)))?;
                    text.own()
                }
            };
            fields.push(format!("{name}: {value}"));
        }
        fields.push("..Default::default()".to_string());
        let code = format!("py::argparse::ArgParser::new(py::argparse::Setup {{ {} }})", fields.join(", "));
        Ok(atom(code, Ty::Native("argparser")))
    }

    fn truth_arg(&mut self, a: &Arg) -> R<String> {
        let made = self.arg(a, &Ty::Bool)?;
        Ok(self.truth(&made))
    }

    fn add_argument(&mut self, parser: &str, g: &Given) -> R<E> {
        const NAMES: [&str; 11] = ["action", "nargs", "const", "default", "type", "choices", "required", "help", "metavar", "dest", "version"];
        let known = |a: &Arg| a.name.as_deref().is_some_and(|n| NAMES.contains(&n));
        if g.at.iter().any(|a| a.star) || !g.named.iter().all(known) {
            return self.no(g.offset, "these arguments for add_argument()");
        }
        let mut flags = Vec::new();
        for a in &g.at {
            flags.push(self.arg_as(a, &Ty::Str)?.own());
        }
        let mut fields = vec![format!("flags: vec![{}]", flags.join(", "))];
        for a in &g.named {
            let name = a.name.clone().unwrap_or_default();
            let written = a.written();
            // `None` is what each of these is when left out
            if written.is_some_and(is_none) && name != "default" && name != "const" {
                continue;
            }
            let suppressed = written.and_then(last_name) == Some("SUPPRESS");
            let field = match name.as_str() {
                "help" if suppressed => "hidden: true".to_string(),
                _ if suppressed => return self.no(g.offset, "argparse.SUPPRESS here"),
                "action" => {
                    let action = match written.and_then(text) {
                        Some("store") => "Store",
                        Some("store_true") => "StoreTrue",
                        Some("store_false") => "StoreFalse",
                        Some("store_const") => "StoreConst",
                        Some("append") => "Append",
                        Some("count") => "Count",
                        Some("version") => "Version",
                        Some("help") => "Help",
                        _ => return self.no(g.offset, "this argparse action"),
                    };
                    format!("action: py::argparse::Action::{action}")
                }
                "nargs" => {
                    let count = written.and_then(|e| match e {
                        Expr::Constant(c) => match &c.value {
                            Constant::Int(n) => usize::try_from(n.clone()).ok().filter(|&n| n > 0),
                            _ => None,
                        },
                        _ => None,
                    });
                    let nargs = match (written.and_then(text), count) {
                        (Some("?"), _) => "Optional".to_string(),
                        (Some("*"), _) => "ZeroOrMore".to_string(),
                        (Some("+"), _) => "OneOrMore".to_string(),
                        (_, Some(n)) => format!("Exactly({n})"),
                        _ => return self.no(g.offset, "this nargs"),
                    };
                    format!("nargs: Some(py::argparse::Nargs::{nargs})")
                }
                "const" => format!("constant: Some({})", self.arg_as(a, &Ty::Any)?.own()),
                "default" => format!("default: Some({})", self.arg_as(a, &Ty::Any)?.own()),
                "type" => {
                    let lambda = matches!(written, Some(Expr::Lambda(_))).then_some("<lambda>");
                    let Some(shown) = written.and_then(last_name).or(lambda) else {
                        return self.no(g.offset, "a type that is not the name of a function");
                    };
                    let shown = format!("{shown:?}");
                    let (convert, made) = self.inline(a, &[Ty::Str], &Ty::Unknown)?;
                    let value = self.temp("v");
                    let boxed = self.coerce(E::atom(value.clone(), made), &Ty::Any)?;
                    let code = format!(
                        "{{ let convert = {convert}; std::rc::Rc::new(move |s: py::Str| -> py::Res<py::Value> {{ let {value} = convert(s)?; Ok({}) }}) }}",
                        boxed.own()
                    );
                    format!("kind: Some(({shown}, {code}))")
                }
                "choices" => {
                    let items = self.iter_arg_as(a, &Ty::Any)?;
                    format!("choices: Some(({items}).collect())")
                }
                "required" => format!("required: Some({})", self.truth_arg(a)?),
                "help" | "metavar" | "version" | "dest" => format!("{name}: Some({})", self.arg_as(a, &Ty::Str)?.own()),
                _ => return self.no(g.offset, "these arguments for add_argument()"),
            };
            fields.push(field);
        }
        fields.push("..Default::default()".to_string());
        Ok(atom(format!("{parser}.add_argument(py::argparse::ArgSpec {{ {} }})", fields.join(", ")), Ty::None))
    }

    fn argparser_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let p = obj.head();
        Ok(Some(match name {
            "add_argument" => self.add_argument(&p, g)?,
            "parse_args" => {
                let slots = self.slots(g, name, &["args"], 1)?;
                let argv = match slots[0] {
                    Some(a) if !a.written().is_some_and(is_none) => self.arg_as(a, &Ty::Opt(Box::new(list(Ty::Str))))?.own(),
                    _ => "None".to_string(),
                };
                atom(self.up(&format!("{p}.parse_args({argv})")), Ty::Native("namespace"))
            }
            "error" => {
                let slots = self.slots(g, name, &["message"], 1)?;
                let message = self.arg_as(self.required(slots[0], g.offset)?, &Ty::Str)?;
                let raised = format!("{p}.error({})", message.own());
                E::atom(self.throw(&raised), Ty::Never)
            }
            "print_help" | "print_usage" => {
                let slots = self.slots(g, name, &["file"], 1)?;
                let text = match name {
                    "print_help" => self.up(&format!("{p}.format_help()")),
                    _ => format!("{p}.format_usage()"),
                };
                match slots[0].filter(|a| !a.written().is_some_and(is_none)) {
                    Some(a) => {
                        let file = self.arg_as(a, &Ty::Native("file"))?.head();
                        let made = self.temp("text");
                        let written = self.up(&format!("{file}.write(&{made})"));
                        atom(format!("{{ let {made} = {text}; {written}; }}"), Ty::None)
                    }
                    None => atom(format!("py::print(&{text})"), Ty::None),
                }
            }
            "format_help" => atom(self.up(&format!("{p}.format_help()")), Ty::Str),
            "format_usage" => atom(format!("{p}.format_usage()"), Ty::Str),
            _ => return Ok(None),
        }))
    }

    /// Refuse an `encoding` that is not the utf-8 the support code writes
    fn utf8_only(&mut self, g: &Given, at: usize) -> R<()> {
        let Some(e) = g.get(at, "encoding").and_then(Arg::written).filter(|e| !is_none(e)) else { return Ok(()) };
        let plain = text(e).map(|t| t.to_ascii_lowercase().replace(['-', '_'], ""));
        if plain.as_deref() == Some("utf8") {
            return Ok(());
        }
        self.no(g.offset, "this encoding; only utf-8 text is supported")
    }

    fn path_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let p = obj.head();
        Ok(Some(match name {
            "exists" | "is_file" | "is_dir" => atom(format!("{p}.{name}()"), Ty::Bool),
            "resolve" => atom(format!("{p}.resolve()"), PATH),
            "read_text" => {
                self.utf8_only(g, 0)?;
                atom(self.up(&format!("{p}.read_text()")), Ty::Str)
            }
            "read_bytes" => atom(self.up(&format!("{p}.read_bytes()")), Ty::Bytes),
            "write_bytes" => {
                let data = self.bytes_like(g.need(0)?)?.by_ref();
                atom(self.up(&format!("{p}.write_bytes({data})")), Ty::Int)
            }
            "write_text" => {
                self.utf8_only(g, 1)?;
                let text = self.str_at(g, 0)?;
                atom(self.up(&format!("{p}.write_text({text})")), Ty::Int)
            }
            "mkdir" => {
                let (parents, ok) = (self.flag(g, "parents", false)?, self.flag(g, "exist_ok", false)?);
                atom(self.up(&format!("{p}.mkdir({parents}, {ok})")), Ty::None)
            }
            "unlink" => {
                let ok = self.flag(g, "missing_ok", false)?;
                atom(self.up(&format!("{p}.unlink({ok})")), Ty::None)
            }
            "stat" => atom(self.up(&format!("{p}.stat()")), Ty::Native("stat")),
            "iterdir" => atom(self.up(&format!("{p}.iterdir()")), list(PATH)),
            "joinpath" => {
                let mut code = p.clone();
                for a in &g.at {
                    code = format!("{code}.join(&**{})", self.text_arg(a)?);
                }
                atom(code, PATH)
            }
            "with_suffix" | "with_name" => {
                let part = self.str_at(g, 0)?;
                atom(self.up(&format!("{p}.{name}({part})")), PATH)
            }
            "open" => self.open_file(&format!("{p}.text()"), g, 0)?,
            _ => return Ok(None),
        }))
    }

    fn match_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let m = obj.head();
        let group = |gen: &mut Gen, i: usize| -> R<String> {
            match g.at.get(i) {
                Some(a) => Ok(gen.value_of(a)?),
                None => Ok("py::Value::Int(0)".to_string()),
            }
        };
        Ok(Some(match name {
            "group" if g.at.is_empty() || g.at.first().and_then(Arg::written).is_some_and(|e| matches!(e, Expr::Constant(c) if c.value == rustpython_parser::ast::Constant::Int(0.into()))) => {
                atom(format!("{m}.whole()"), Ty::Str)
            }
            "group" if g.at.len() == 1 => {
                let which = group(self, 0)?;
                atom(self.up(&format!("{m}.group(&{which})")), opt(Ty::Str))
            }
            "group" => {
                let mut parts = Vec::new();
                for i in 0..g.at.len() {
                    let which = group(self, i)?;
                    parts.push(E::atom(self.up(&format!("{m}.group(&{which})")), opt(Ty::Str)));
                }
                self.make_tuple(&parts)
            }
            "groups" => atom(format!("{m}.groups()"), Ty::VTuple(Box::new(opt(Ty::Str)))),
            "groupdict" => atom(format!("{m}.groupdict()"), dict(Ty::Str, opt(Ty::Str))),
            "start" | "end" => {
                let which = group(self, 0)?;
                atom(self.up(&format!("{m}.{name}(&{which})")), Ty::Int)
            }
            _ => return Ok(None),
        }))
    }

    fn regex_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let p = obj.head();
        Ok(Some(match name {
            "match" | "fullmatch" | "search" => {
                let text = self.str_at(g, 0)?;
                let method = if name == "match" { "match_" } else { name };
                atom(format!("{p}.{method}({text})"), opt(MATCH))
            }
            "finditer" => {
                let text = self.str_at(g, 0)?;
                atom(format!("{p}.finditer({text})"), list(MATCH))
            }
            "findall" => {
                let text = self.str_at(g, 0)?;
                atom(format!("{p}.findall({text})"), list(Ty::Str))
            }
            "split" => {
                let text = self.str_at(g, 0)?;
                let limit = self.int_or(g.get(1, "maxsplit"), "0")?;
                atom(format!("{p}.split({text}, {limit})"), list(Ty::Str))
            }
            "sub" => {
                let limit = self.int_or(g.get(2, "count"), "0")?;
                let how = g.need(0)?;
                let written = how.written();
                let function = match written {
                    Some(Expr::Lambda(_)) => true,
                    Some(e) => name_of(e).is_some_and(|n| self.m.top_funcs.contains_key(n)),
                    None => false,
                };
                if function {
                    let (f, ret) = self.inline(how, &[MATCH], &Ty::Str)?;
                    if self.full(&ret) != Ty::Str && self.full(&ret) != Ty::Unknown {
                        return Ok(None);
                    }
                    let text = self.str_at(g, 1)?;
                    atom(self.up(&format!("{p}.sub_with({f}, {text}, {limit})")), Ty::Str)
                } else {
                    let new = self.text_arg(how)?;
                    let text = self.str_at(g, 1)?;
                    atom(self.up(&format!("{p}.sub({new}, {text}, {limit})")), Ty::Str)
                }
            }
            _ => return Ok(None),
        }))
    }

    fn csv_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let w = obj.head();
        Ok(Some(match name {
            "writerow" => {
                let items = self.iter_arg_as(g.need(0)?, &Ty::Any)?;
                atom(self.up(&format!("{w}.row({items})")), Ty::None)
            }
            "writerows" => {
                let (rows, ty) = self.iter_arg(g.need(0)?)?;
                let row = self.temp("row");
                let (cells, cell) = self.iter_of(E::place(row.clone(), ty), g.offset)?;
                let cells = self.convert_items(cells, &cell, &Ty::Any)?;
                let write = self.up(&format!("{w}.row({cells})"));
                atom(format!("for {row} in {rows} {{ {write}; }}"), Ty::None)
            }
            _ => return Ok(None),
        }))
    }

    fn date_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let d = obj.head();
        Ok(Some(match name {
            "date" => atom(format!("{d}.date()"), Ty::Native("datetime")),
            "toordinal" | "weekday" => atom(format!("{d}.{name}()"), Ty::Int),
            "isoformat" => atom(format!("{d}.isoformat()"), Ty::Str),
            "strftime" => {
                let format = self.str_at(g, 0)?;
                atom(format!("{d}.strftime({format})"), Ty::Str)
            }
            _ => return Ok(None),
        }))
    }
}

/// What a method of a built-in value takes: the name of its type, the most
/// arguments, and those that may be given by name. Anything else is refused
/// rather than left out
fn signature(ty: &Ty, name: &str) -> Option<(&'static str, usize, &'static [&'static str])> {
    let (kind, most, names): (&str, usize, &[&str]) = match (ty, name) {
        (Ty::Str, "lower" | "upper" | "capitalize" | "swapcase" | "title" | "casefold") => ("str", 0, &[]),
        (Ty::Str, "isdigit" | "isalpha" | "isalnum" | "isspace" | "isupper" | "islower" | "isidentifier" | "isnumeric" | "isdecimal") => ("str", 0, &[]),
        (Ty::Str, "strip" | "lstrip" | "rstrip" | "removeprefix" | "removesuffix" | "partition" | "rpartition" | "join" | "zfill") => ("str", 1, &[]),
        (Ty::Str, "split" | "rsplit") => ("str", 2, &["sep", "maxsplit"]),
        (Ty::Str, "splitlines") => ("str", 1, &["keepends"]),
        (Ty::Str, "expandtabs") => ("str", 1, &["tabsize"]),
        (Ty::Str, "ljust" | "rjust" | "center") => ("str", 2, &[]),
        (Ty::Str, "replace" | "startswith" | "endswith" | "find" | "rfind" | "index" | "rindex" | "count") => ("str", 3, &[]),
        (Ty::List(_), "clear" | "reverse" | "copy") => ("list", 0, &[]),
        (Ty::List(_), "sort") => ("list", 0, &["key", "reverse"]),
        (Ty::List(_), "append" | "extend" | "pop" | "remove" | "count") => ("list", 1, &[]),
        (Ty::List(_), "insert") => ("list", 2, &[]),
        (Ty::List(_), "index") => ("list", 3, &[]),
        (Ty::Deque(_), "pop" | "popleft" | "clear" | "reverse" | "copy") => ("deque", 0, &[]),
        (Ty::Deque(_), "append" | "appendleft" | "extend" | "rotate") => ("deque", 1, &[]),
        (Ty::Dict(..), "keys" | "values" | "items" | "popitem" | "clear" | "copy") => ("dict", 0, &[]),
        (Ty::Dict(..), "update") => ("dict", 1, &[]),
        (Ty::Dict(..), "get" | "pop" | "setdefault") => ("dict", 2, &[]),
        (Ty::Set(_), "pop" | "clear" | "copy") => ("set", 0, &[]),
        (Ty::Set(_), "add" | "discard" | "remove" | "update" | "union" | "intersection" | "difference") => ("set", 1, &[]),
        (Ty::Set(_), "symmetric_difference" | "issubset" | "issuperset" | "isdisjoint") => ("set", 1, &[]),
        (Ty::Tuple(_) | Ty::VTuple(_), "count") => ("tuple", 1, &[]),
        (Ty::Tuple(_) | Ty::VTuple(_), "index") => ("tuple", 3, &[]),
        (Ty::Float, "is_integer") => ("float", 0, &[]),
        (Ty::Native("bytearray"), "append" | "extend") => ("bytearray", 1, &[]),
        (Ty::Native("file" | "binary file"), "readline" | "readlines" | "close" | "flush" | "tell" | "fileno") => ("file", 0, &[]),
        (Ty::Native("file" | "binary file"), "seek") => ("file", 2, &[]),
        (Ty::Native("file" | "binary file"), "read" | "write" | "writelines") => ("file", 1, &[]),
        (Ty::Native("path"), "exists" | "is_file" | "is_dir" | "resolve" | "iterdir" | "stat" | "read_bytes") => ("Path", 0, &[]),
        (Ty::Native("hash"), "digest" | "hexdigest" | "copy") => ("HASH", 0, &[]),
        (Ty::Native("hash"), "update") => ("HASH", 1, &[]),
        (Ty::Native("path"), "write_bytes") => ("Path", 1, &[]),
        (Ty::Native("path"), "read_text") => ("Path", 1, &["encoding"]),
        (Ty::Native("path"), "write_text") => ("Path", 2, &["encoding"]),
        (Ty::Native("path"), "mkdir") => ("Path", 0, &["parents", "exist_ok"]),
        (Ty::Native("path"), "unlink") => ("Path", 0, &["missing_ok"]),
        (Ty::Native("path"), "with_suffix" | "with_name") => ("Path", 1, &[]),
        (Ty::Native("path"), "open") => ("Path", 1, &["mode", "newline", "encoding", "errors"]),
        (Ty::Native("match"), "groups" | "groupdict") => ("Match", 0, &[]),
        (Ty::Native("match"), "start" | "end") => ("Match", 1, &[]),
        (Ty::Native("regex"), "match" | "fullmatch" | "search" | "finditer" | "findall") => ("Pattern", 1, &[]),
        (Ty::Native("regex"), "split") => ("Pattern", 2, &["maxsplit"]),
        (Ty::Native("regex"), "sub") => ("Pattern", 3, &["count"]),
        (Ty::Native("csvwriter"), "writerow" | "writerows") => ("writer", 1, &[]),
        (Ty::Native("datetime"), "date" | "toordinal" | "weekday" | "isoformat") => ("datetime", 0, &[]),
        (Ty::Native("datetime"), "strftime") => ("datetime", 1, &[]),
        _ => return None,
    };
    Some((kind, most, names))
}

/// The number of capturing groups in a pattern
fn capture_count(pattern: &str) -> usize {
    let mut count = 0;
    let mut chars = pattern.chars().peekable();
    let mut class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '[' => class = true,
            ']' => class = false,
            '(' if !class => {
                let mut look = chars.clone();
                if look.next() != Some('?') || (look.next() == Some('P') && look.next() == Some('<')) {
                    count += 1;
                }
            }
            _ => {}
        }
    }
    count
}

/// The name a plain or dotted name ends with
fn last_name(e: &Expr) -> Option<&str> {
    match e {
        Expr::Name(n) => Some(n.id.as_str()),
        Expr::Attribute(a) => Some(a.attr.as_str()),
        _ => None,
    }
}
