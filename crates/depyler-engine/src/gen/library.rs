//! The parts of the standard library the engine knows, and the methods of the
//! built-in types
use super::builtins::Given;
use super::call::{Arg, ArgValue};
use super::expr::{typed, typed_ref};
use super::*;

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
    fn text_arg(&mut self, a: &Arg) -> R<String> {
        Ok(self.arg_as(a, &Ty::Str)?.by_ref())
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
    fn maybe_int(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) if !a.written().is_some_and(is_none) => Ok(format!("Some({})", typed(&self.arg_as(a, &Ty::Int)?))),
            _ => Ok("None".to_string()),
        }
    }
    fn int_or(&mut self, a: Option<&Arg>, default: &str) -> R<String> {
        match a {
            Some(a) => Ok(typed(&self.arg_as(a, &Ty::Int)?)),
            None => Ok(default.to_string()),
        }
    }
    fn maybe_str(&mut self, a: Option<&Arg>) -> R<String> {
        match a {
            Some(a) if !a.written().is_some_and(is_none) => Ok(format!("Some({})", self.text_arg(a)?)),
            _ => Ok("None".to_string()),
        }
    }
    /// An argument stored into a container slot
    fn item(&mut self, a: &Arg, slot: &Ty) -> R<E> {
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
        match path {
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
            "os.sep" => text(std::path::MAIN_SEPARATOR_STR),
            "os.linesep" => text(if cfg!(windows) { "\r\n" } else { "\n" }),
            "sys.argv" => Some(Ok(atom("py::argv()", list(Ty::Str)))),
            "sys.stdout" => Some(Ok(atom("py::files::stdout()", FILE))),
            "sys.stderr" => Some(Ok(atom("py::files::stderr()", FILE))),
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
            "gt" => ("gt", Some("py::lt(&b, &a)")),
            "ge" => ("ge", Some("py::le(&b, &a)")),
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
        for c in 0..self.m.classes.len() {
            if !self.m.classes[c].is_testcase {
                continue;
            }
            let cname = self.rust(&Ty::Class(c));
            let setup = self.method(c, "setUp").map(|id| self.impl_fn(id));
            let teardown = self.method(c, "tearDown").map(|id| self.impl_fn(id));
            let tests: Vec<String> = self.m.classes[c]
                .methods
                .iter()
                .filter(|(m, _)| m.starts_with("test_"))
                .map(|(_, id)| self.impl_fn(*id))
                .collect();
            for t in tests {
                count += 1;
                let obj = self.temp("tc");
                let mut call = format!("let {obj} = {cname}::new()?; ");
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
                atom(format!("py::hash({})", typed_ref(&e)), Ty::Int)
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
        let one = |gen: &mut Gen| gen.str_at(g, 0);
        Ok(Some(match path {
            "os.path.join" => {
                let parts = g.at.iter().map(|a| Ok(self.arg_as(a, &Ty::Str)?.own())).collect::<R<Vec<String>>>()?;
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
                atom(format!("py::files::path(&**{name}).{method}()"), Ty::Bool)
            }
            "os.remove" | "os.unlink" => {
                let name = one(self)?;
                atom(self.up(&format!("py::files::os_remove({name})")), Ty::None)
            }
            "os.makedirs" => {
                let name = one(self)?;
                let ok = self.flag(g, "exist_ok", false)?;
                atom(self.up(&format!("py::files::os_makedirs({name}, {ok})")), Ty::None)
            }
            "os.listdir" => {
                let name = match g.at.first() {
                    Some(a) => self.text_arg(a)?,
                    None => "&py::s(\".\")".to_string(),
                };
                atom(self.up(&format!("py::files::os_listdir({name})")), list(Ty::Str))
            }
            "os.getcwd" => atom("py::files::os_getcwd()", Ty::Str),
            "tempfile.gettempdir" => atom("py::files::tempfile_gettempdir()", Ty::Str),
            "os.getenv" | "os.environ.get" => {
                let name = one(self)?;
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

    fn json_options(&mut self, g: &Given) -> R<(String, String, String)> {
        let indent = self.maybe_int(g.named("indent"))?;
        let sort = self.flag(g, "sort_keys", false)?;
        let ascii = self.flag(g, "ensure_ascii", true)?;
        Ok((indent, sort, ascii))
    }

    fn json(&mut self, name: &str, g: &Given) -> R<Option<E>> {
        Ok(Some(match name {
            "dumps" => {
                let value = self.any_at(g, 0)?;
                let (indent, sort, ascii) = self.json_options(g)?;
                atom(self.up(&format!("py::json::dumps({}, {indent}, {sort}, {ascii})", value.by_ref())), Ty::Str)
            }
            "dump" => {
                let value = self.any_at(g, 0)?;
                let file = self.arg_as(g.need(1)?, &FILE)?;
                let (indent, sort, ascii) = self.json_options(g)?;
                atom(self.up(&format!("py::json::dump({}, {}, {indent}, {sort}, {ascii})", value.by_ref(), file.by_ref())), Ty::None)
            }
            "load" => {
                let file = self.arg_as(g.need(0)?, &FILE)?;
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
                let value = self.any_at(g, 0)?;
                let file = self.arg_as(g.need(1)?, &FILE)?;
                atom(self.up(&format!("py::extra::pickle_dump({}, {})", value.by_ref(), file.by_ref())), Ty::None)
            }
            "load" => {
                let file = self.arg_as(g.need(0)?, &FILE)?;
                atom(self.up(&format!("py::extra::pickle_load({})", file.by_ref())), Ty::Any)
            }
            _ => return Ok(None),
        }))
    }

    /// `re.search(pattern, text)` is the compiled pattern's method
    fn re(&mut self, name: &str, g: &Given, whole: X) -> R<Option<E>> {
        let flags_at = match name {
            "compile" => 1,
            "sub" => 4,
            _ => 2,
        };
        let pattern = self.str_at(g, 0)?;
        let flags = self.int_or(g.get(flags_at, "flags"), "0")?;
        let compiled = atom(self.up(&format!("py::regex::compile({pattern}, {flags})")), REGEX);
        if name == "compile" {
            return Ok(Some(compiled));
        }
        if name == "escape" {
            return Ok(None);
        }
        let groups = g.at.first().and_then(Arg::written).and_then(text).map(|p| capture_count(p));
        let rest: Vec<Arg> = g
            .at
            .iter()
            .skip(1)
            .take(flags_at - 1)
            .map(|a| Arg {
                value: match &a.value {
                    ArgValue::Written(e) => ArgValue::Written(e),
                    ArgValue::Done(e) => ArgValue::Done(e.clone()),
                },
                star: a.star,
                name: None,
                spread: false,
            })
            .collect();
        if name == "findall" && groups.is_some_and(|n| n > 1) {
            let text = self.text_arg(&rest[0])?;
            let ty = list(Ty::VTuple(Box::new(Ty::Str)));
            return Ok(Some(atom(format!("{}.findall_groups({text})", compiled.head()), ty)));
        }
        Ok(Some(self.library_method(compiled, REGEX, name, rest, whole, &Ty::Unknown)?))
    }

    fn other_module(&mut self, path: &str, g: &Given, whole: X) -> R<Option<E>> {
        let site = whole as *const Expr as usize;
        Ok(Some(match path {
            "argparse.ArgumentParser" => atom("py::extra::ArgParser::new()", Ty::Native("argparser")),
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
                    _ => format!("py::files::path(&**{})", self.coerce(start, &Ty::Str)?.by_ref()),
                };
                for part in rest {
                    code = format!("{code}.join(&**{})", self.text_arg(part)?);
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
                    Ty::Int | Ty::Float | Ty::Str | Ty::Bool | Ty::None | Ty::Unknown => e,
                    _ => return Ok(None),
                }
            }
            _ => return Ok(None),
        }))
    }

    // ------------------------------------------- methods of built-ins ----

    pub fn library_attribute(&mut self, obj: &E, ty: &Ty, name: &str) -> Option<E> {
        let head = obj.head();
        Some(match (ty, name) {
            (Ty::Native("path"), "name" | "stem" | "suffix") => atom(format!("{head}.{name}()"), Ty::Str),
            (Ty::Native("path"), "parent") => atom(format!("{head}.parent()"), PATH),
            (Ty::Native("datetime"), "year" | "month" | "day" | "hour" | "minute" | "second") => atom(format!("{head}.{name}"), Ty::Int),
            (Ty::Native("namespace"), _) => atom(self.up(&format!("{head}.get({name:?})")), Ty::Any),
            (Ty::Native("match"), "lastgroup") => atom(format!("{head}.lastgroup()"), opt(Ty::Str)),
            _ => return None,
        })
    }

    pub fn library_method(&mut self, obj: E, ty: Ty, name: &str, args: Vec<Arg>, whole: X, want: &Ty) -> R<E> {
        let offset = at(whole);
        let g = Given::new(args, offset);
        let made = match &ty {
            Ty::Str => self.str_method(&obj, name, &g)?,
            Ty::List(t) => self.list_method(&obj, t, name, &g)?,
            Ty::Deque(t) => self.deque_method(&obj, t, name, &g)?,
            Ty::Dict(k, v) => self.dict_method(&obj, k, v, name, &g)?,
            Ty::Set(t) => self.set_method(&obj, t, name, &g)?,
            Ty::Tuple(_) | Ty::VTuple(_) => self.tuple_method(&obj, name, &g)?,
            Ty::Native("file") => self.file_method(&obj, name, &g)?,
            Ty::Native("path") => self.path_method(&obj, name, &g)?,
            Ty::Native("match") => self.match_method(&obj, name, &g)?,
            Ty::Native("regex") => self.regex_method(&obj, name, &g)?,
            Ty::Native("csvwriter") => self.csv_method(&obj, name, &g)?,
            Ty::Native("datetime") => self.date_method(&obj, name, &g)?,
            Ty::Native("argparser") => self.argparser_method(&obj, name, &g)?,
            Ty::Float if name == "is_integer" => Some(atom(format!("({}.fract() == 0.0)", obj.head()), Ty::Bool)),
            _ => None,
        };
        let _ = want;
        match made {
            Some(made) => Ok(made),
            None => self.no(offset, format!("the method {name} of {}", self.show(&ty))),
        }
    }

    fn str_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let s = obj.head();
        let text = |code: String| atom(code, Ty::Str);
        Ok(Some(match name {
            "lower" | "upper" | "capitalize" | "swapcase" | "title" => text(format!("{s}.{name}()")),
            "casefold" => text(format!("{s}.lower()")),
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
                let keep = self.flag(g, "keepends", false)?;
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
                let method = if name == "startswith" { "starts" } else { "ends" };
                if let Some(Expr::Tuple(t)) = g.need(0)?.written() {
                    let v = self.temp("v");
                    let mut tests = Vec::new();
                    for e in &t.elts {
                        tests.push(format!("{v}.{method}({})", self.as_type(e, &Ty::Str)?.by_ref()));
                    }
                    let all = if tests.is_empty() { "false".to_string() } else { tests.join(" || ") };
                    return Ok(Some(atom(format!("{{ let {v} = &{s}; {all} }}"), Ty::Bool)));
                }
                if g.at.len() != 1 {
                    return Ok(None);
                }
                let part = self.str_at(g, 0)?;
                atom(format!("{s}.{method}({part})"), Ty::Bool)
            }
            "find" | "rfind" | "index" | "rindex" => {
                let part = self.str_at(g, 0)?;
                let last = name.starts_with('r');
                if name.ends_with("index") {
                    atom(self.up(&format!("{s}.index_of({part}, {last})")), Ty::Int)
                } else {
                    let start = self.maybe_int(g.at.get(1))?;
                    let stop = self.maybe_int(g.at.get(2))?;
                    atom(format!("{s}.position({part}, {start}, {stop}, {last})"), Ty::Int)
                }
            }
            "count" => {
                let part = self.str_at(g, 0)?;
                atom(format!("{s}.count_of({part})"), Ty::Int)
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
                let size = self.int_or(g.at.first(), "8")?;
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
            "copy" => atom(format!("{l}.copy()"), obj.ty.clone()),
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
            "copy" => atom(format!("{d}.copy()"), obj.ty.clone()),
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
                    let other = self.arg(a, &hint)?;
                    let code = match self.t.see(&other.ty) {
                        Ty::Dict(..) => format!("{}.items()", self.coerce(other, &hint)?.head()),
                        Ty::Any => format!("{}.items()", self.coerce(other, &hint)?.head()),
                        _ => self.iter_arg_as(a, &tuple(vec![k.clone(), v.clone()]))?,
                    };
                    steps.push(format!("{d}.update({code});"));
                }
                atom(format!("{{ {} }}", steps.join(" ")), Ty::None)
            }
            "clear" => atom(format!("{d}.clear()"), Ty::None),
            "copy" => atom(format!("{d}.copy()"), obj.ty.clone()),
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
            "copy" => atom(format!("{s}.copy()"), obj.ty.clone()),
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
            "close" | "flush" => atom(self.up(&format!("{f}.{name}()")), Ty::None),
            _ => return Ok(None),
        }))
    }

    fn argparser_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let p = obj.head();
        Ok(Some(match name {
            "add_argument" => {
                let mut names = Vec::new();
                for a in &g.at {
                    names.push(self.arg_as(a, &Ty::Str)?.own());
                }
                let dest = match g.named("dest") {
                    Some(a) if !a.written().is_some_and(is_none) => format!("Some({})", self.arg_as(a, &Ty::Str)?.own()),
                    _ => "None".to_string(),
                };
                let default = match g.named("default") {
                    Some(a) => self.arg_as(a, &Ty::Any)?.own(),
                    None => "py::Value::None".to_string(),
                };
                let action = match g.named("action") {
                    Some(a) => self.arg_as(a, &Ty::Str)?.own(),
                    None => "py::s(\"store\")".to_string(),
                };
                let kind = match g.named("type").and_then(Arg::written).and_then(name_of) {
                    Some(k) => format!("py::s({k:?})"),
                    None => "py::s(\"str\")".to_string(),
                };
                atom(format!("{p}.add_argument(vec![{}], {dest}, {default}, {action}, {kind})", names.join(", ")), Ty::None)
            }
            "parse_args" => {
                let argv = match g.at.first() {
                    Some(a) if !a.written().is_some_and(is_none) => format!("Some({})", self.arg_as(a, &list(Ty::Str))?.own()),
                    _ => "None".to_string(),
                };
                atom(self.up(&format!("{p}.parse_args({argv})")), Ty::Native("namespace"))
            }
            _ => return Ok(None),
        }))
    }

    fn path_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        let p = obj.head();
        Ok(Some(match name {
            "exists" | "is_file" | "is_dir" => atom(format!("{p}.{name}()"), Ty::Bool),
            "resolve" => atom(format!("{p}.resolve()"), PATH),
            "read_text" => atom(self.up(&format!("{p}.read_text()")), Ty::Str),
            "write_text" => {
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
                atom(format!("{p}.{name}({part})"), PATH)
            }
            "open" => {
                let mode = match g.get(0, "mode") {
                    Some(a) => self.text_arg(a)?,
                    None => "\"r\"".to_string(),
                };
                let newline = match g.named("newline").and_then(Arg::written) {
                    Some(e) if !is_none(e) => format!("Some({:?})", text(e).unwrap_or("")),
                    _ => "None".to_string(),
                };
                atom(self.up(&format!("py::files::open({p}.text(), {mode}, {newline})")), FILE)
            }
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
                atom(format!("{p}.split({text})"), list(Ty::Str))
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
