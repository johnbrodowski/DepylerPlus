//! Expressions
use super::names::ident;
use super::*;
use rustpython_parser::ast::{self, BoolOp, CmpOp, Constant, Operator, UnaryOp};

/// A whole-number literal with its type written out, for generic Rust code
pub fn typed(e: &E) -> String {
    let own = e.own();
    if e.ty == Ty::Int && own.trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) { own + "i64" } else { own }
}
pub fn typed_ref(e: &E) -> String {
    if e.ty == Ty::Int && typed(e) != e.own() { format!("&{}", typed(e)) } else { e.by_ref() }
}

/// The two parts of `(a << b) & mask`, and whether the mask is written first
fn masked(b: &'static ast::ExprBinOp) -> Option<(&'static ast::ExprBinOp, X, bool)> {
    if b.op != Operator::BitAnd {
        return None;
    }
    match (&*b.left, &*b.right) {
        (Expr::BinOp(s), _) if s.op == Operator::LShift => Some((s, &b.right, false)),
        (_, Expr::BinOp(s)) if s.op == Operator::LShift => Some((s, &b.left, true)),
        _ => None,
    }
}

/// Whether a shift, or a number beyond 64 bits, is written anywhere in this
fn needs_care(e: &Expr) -> bool {
    too_big(e)
        || match e {
            Expr::UnaryOp(u) => needs_care(&u.operand),
            Expr::BinOp(b) => b.op == Operator::LShift || needs_care(&b.left) || needs_care(&b.right),
            _ => false,
        }
}

/// A side of an operator, with the brackets and number type it needs
fn grouped(e: &E) -> String {
    if e.kind == Kind::Low { format!("({})", typed(e)) } else { typed(e) }
}

/// Whether this is a written whole number that does not fit in 64 bits
pub fn too_big(e: &Expr) -> bool {
    written_value(e).is_some_and(|n| i64::try_from(n).is_err())
}

/// The exact value of a calculation made only of written whole numbers
fn written_value(e: &Expr) -> Option<i128> {
    match e {
        Expr::Constant(c) => match &c.value {
            Constant::Int(n) => n.to_string().parse().ok(),
            _ => None,
        },
        Expr::UnaryOp(u) if u.op == UnaryOp::USub => written_value(&u.operand)?.checked_neg(),
        Expr::BinOp(b) => {
            let (l, r) = (written_value(&b.left)?, written_value(&b.right)?);
            match b.op {
                Operator::Add => l.checked_add(r),
                Operator::Sub => l.checked_sub(r),
                Operator::Mult => l.checked_mul(r),
                Operator::Pow => l.checked_pow(u32::try_from(r).ok()?),
                Operator::LShift => {
                    let by = u32::try_from(r).ok().filter(|by| *by < 127)?;
                    Some(l << by).filter(|made| made >> by == l)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

pub fn op_text(op: Operator) -> &'static str {
    match op {
        Operator::Add => "+",
        Operator::Sub => "-",
        Operator::Mult => "*",
        Operator::Div => "/",
        Operator::FloorDiv => "//",
        Operator::Mod => "%",
        Operator::Pow => "**",
        Operator::BitAnd => "&",
        Operator::BitOr => "|",
        Operator::BitXor => "^",
        Operator::LShift => "<<",
        Operator::RShift => ">>",
        Operator::MatMult => "@",
    }
}
fn op_method(op: &str) -> &'static str {
    match op {
        "+" => "add",
        "-" => "sub",
        "*" => "mul",
        "/" => "truediv",
        "//" => "floordiv",
        "%" => "mod",
        "**" => "pow",
        "&" => "and",
        "|" => "or",
        "^" => "xor",
        "@" => "matmul",
        "<<" => "lshift",
        _ => "rshift",
    }
}

impl Gen {
    /// The expression, with a hint of the type wanted
    pub fn expr(&mut self, e: X, want: &Ty) -> R<E> {
        let offset = at(e);
        if let Some(made) = self.written_number(e) {
            return Ok(made);
        }
        let known = self.expr_inner(e, want).map_err(|mut err| {
            if err.offset == 0 {
                err.offset = offset;
            }
            err
        })?;
        Ok(known)
    }
    /// A calculation in written whole numbers holding a shift, worked out
    /// exactly here when the answer fits in 64 bits
    fn written_number(&mut self, e: X) -> Option<E> {
        if !needs_care(e) {
            return None;
        }
        let small = i64::try_from(written_value(e)?).ok()?;
        // Always say it is 64 bits: Rust reads a bare number as 32 where nothing else says
        let code = format!("{small}i64");
        Some(if small < 0 { E::low(code, Ty::Int) } else { E::atom(code, Ty::Int) })
    }

    /// What is stored into a name or field. A constant too big for 64 bits,
    /// stored straight into a decimal, is that exact decimal (`1 << 63` as a
    /// "never" time limit). Anywhere else it stops the program
    pub fn stored(&mut self, e: X, slot: &Ty) -> R<E> {
        let slot_type = match self.t.see(slot) {
            Ty::Opt(inner) => self.t.see(&inner),
            other => other,
        };
        if slot_type == Ty::Float && too_big(e) {
            if let Some(n) = written_value(e).filter(|n| n.unsigned_abs() < 1 << 126 && (*n as f64) as i128 == *n) {
                return Ok(E::atom(format!("{n}.0f64"), Ty::Float));
            }
        }
        self.expr(e, slot)
    }

    /// `(a << b) & mask`, where the bits lost by the shift may be masked off anyway
    fn masked_shift(&mut self, shift: &'static ast::ExprBinOp, mask: X, mask_first: bool, want: &Ty, offset: u32) -> R<E> {
        let early = if mask_first { Some(self.expr(mask, want)?) } else { None };
        let (a, by) = (self.expr(&shift.left, want)?, self.expr(&shift.right, want)?);
        let mask = match early {
            Some(made) => made,
            None => self.expr(mask, want)?,
        };
        let (a, by, mask) = (self.unopt(a), self.unopt(by), self.unopt(mask));
        if [&a, &by, &mask].iter().all(|x| self.full(&x.ty) == Ty::Int) {
            let (a, by, mask) = (typed(&a), typed(&by), typed(&mask));
            let code = if mask_first {
                self.up(&format!("py::and_shift({mask}, {a}, {by})"))
            } else {
                self.up(&format!("py::shift_and({a}, {by}, {mask})"))
            };
            return Ok(E::atom(code, Ty::Int));
        }
        let shifted = self.binop("<<", a, by, offset)?;
        if mask_first {
            self.binop("&", mask, shifted, offset)
        } else {
            self.binop("&", shifted, mask, offset)
        }
    }

    pub fn value(&mut self, e: X) -> R<E> {
        let made = self.expr(e, &Ty::Unknown)?;
        Ok(self.some_value(made))
    }
    /// What only ever raises has no type of its own. Used as a value, it could
    /// be anything
    pub fn some_value(&self, e: E) -> E {
        match (self.t.see(&e.ty), e.kind) {
            (Ty::Never, Kind::Place) => E::atom("py::Value::None", Ty::Any),
            (Ty::Never, _) => E::atom(format!("{{ let made: py::Value = {}; made }}", e.code), Ty::Any),
            _ => e,
        }
    }
    /// The expression converted to exactly this type
    pub fn as_type(&mut self, e: X, to: &Ty) -> R<E> {
        let made = self.expr(e, to)?;
        self.coerce(made, to).map_err(|err| if err.offset == 0 { Unsupported { offset: at(e), ..err } } else { err })
    }

    fn expr_inner(&mut self, e: X, want: &Ty) -> R<E> {
        match e {
            Expr::Constant(c) => self.constant(&c.value, at(e)),
            Expr::Name(n) => self.name(e, n.id.as_str(), want),
            Expr::JoinedStr(j) => self.fstring(j),
            Expr::BinOp(b) => {
                if let Some((shift, mask, mask_first)) = masked(b) {
                    return self.masked_shift(shift, mask, mask_first, want, at(e));
                }
                if let Some(made) = self.int_text_mod(b)? {
                    return Ok(made);
                }
                let l = self.expr(&b.left, want)?;
                // a fixed tuple stops at twelve values; `%` takes any number
                let many = b.op == Operator::Mod && matches!(self.full(&l.ty), Ty::Str) && matches!(&*b.right, Expr::Tuple(t) if t.elts.len() > 12);
                let want = if many { Ty::VTuple(Box::new(Ty::Any)) } else { want.clone() };
                let r = self.expr(&b.right, &want)?;
                self.binop(op_text(b.op), l, r, at(e))
            }
            Expr::UnaryOp(u) => self.unary(u, at(e)),
            Expr::BoolOp(b) => self.bool_value(b, want),
            Expr::Compare(_) => Ok(E::low(self.cond(e)?, Ty::Bool)),
            Expr::IfExp(i) => self.if_value(i, want),
            Expr::Attribute(a) => {
                let made = self.attribute(e, a, want)?;
                match self.narrow_path(e) {
                    Some(path) => self.narrowed(&path, made),
                    None => Ok(made),
                }
            }
            Expr::Subscript(s) if self.environ_read(&s.value).is_some() => {
                let key = self.as_type(&s.slice, &Ty::Str)?;
                Ok(E::atom(self.up(&format!("py::files::environ_at({})", key.by_ref())), Ty::Str))
            }
            Expr::Subscript(s) => {
                let made = self.subscript(s)?;
                match self.narrow_path(e) {
                    Some(path) => self.narrowed(&path, made),
                    None => Ok(made),
                }
            }
            Expr::Call(c) => self.call(c, e, want),
            Expr::List(l) => self.list(e, &l.elts, want),
            Expr::Set(l) => self.set(e, &l.elts, want),
            Expr::Tuple(t) => self.tuple(&t.elts, want),
            Expr::Dict(d) => self.dict(e, d, want),
            Expr::ListComp(_) | Expr::SetComp(_) | Expr::DictComp(_) | Expr::GeneratorExp(_) => self.comp_value(e, want),
            Expr::NamedExpr(n) => {
                let Some(name) = name_of(&n.target) else { return self.no(at(e), "this := target") };
                let made = self.value(&n.value)?;
                let set = self.assign_name(name, made, at(e), true)?;
                let read = self.read(name, at(e))?;
                Ok(E::atom(format!("{{ {set} {} }}", read.own()), read.ty))
            }
            Expr::Lambda(_) => self.func_value(e, want),
            Expr::Yield(y) => {
                let Some(out) = self.cx.yields.clone() else { return self.no(at(e), "yield here") };
                let key = (Slot::Return, self.cx.func, String::new());
                let Ty::Iter(item) = self.fact(&key) else { return Ok(E::unknown()) };
                let made = match &y.value {
                    Some(v) => self.put(v, &item)?,
                    None => {
                        let none = E::atom("()", Ty::None);
                        self.put_made(none, &item)?
                    }
                };
                Ok(E::atom(self.up(&format!("{out}.give({}).await", made.own())), Ty::None))
            }
            Expr::Starred(_) => self.no(at(e), "a * here"),
            _ => self.no(at(e), "this kind of expression"),
        }
    }

    fn constant(&mut self, c: &Constant, offset: u32) -> R<E> {
        Ok(match c {
            Constant::None => E::atom("()", Ty::None),
            Constant::Bool(b) => E::atom(b.to_string(), Ty::Bool),
            Constant::Str(text) => E::text(text),
            Constant::Bytes(data) => {
                let shown: String = data.iter().flat_map(|c| std::ascii::escape_default(*c)).map(char::from).collect();
                E::atom(format!("py::b(b\"{shown}\")"), Ty::Bytes)
            }
            Constant::Int(i) => match i.to_string().parse::<i64>() {
                Ok(n) => E::atom(n.to_string(), Ty::Int),
                Err(_) => return self.no(offset, "a whole number beyond 64 bits"),
            },
            Constant::Float(f) if f.is_finite() => E::atom(format!("{f:?}f64"), Ty::Float),
            Constant::Float(_) => E::atom("f64::INFINITY", Ty::Float),
            Constant::Ellipsis => E::atom("()", Ty::None),
            _ => return self.no(offset, "this kind of literal"),
        })
    }

    fn name(&mut self, e: X, name: &str, want: &Ty) -> R<E> {
        if self.is_variable(name) {
            if self.only_tested(name) {
                return self.no(at(e), format!("`{name}` in __exit__ beyond `is None` and issubclass()"));
            }
            return self.read(name, at(e));
        }
        if let Some(class) = self.m.class_ids.get(name) {
            return if matches!(self.full(want), Ty::Func(..)) { self.func_value(e, want) } else { Ok(E::atom("()", Ty::Type(*class))) };
        }
        match name {
            "__name__" => Ok(E::text("__main__")),
            "__file__" => Ok(E::atom("py::files::program_file()", Ty::Str)),
            // only the program's own file can ask (`link.rs` refuses others)
            "__doc__" => Ok(match self.m.funcs[0].body.first() {
                Some(Stmt::Expr(first)) => match &*first.value {
                    Expr::Constant(c) if matches!(c.value, Constant::Str(_)) => return self.expr(&first.value, want),
                    _ => E::atom("()", Ty::None),
                },
                _ => E::atom("()", Ty::None),
            }),
            _ => match self.path(e) {
                Some(path) if self.library_value(&path).is_some() => self.library_value(&path).unwrap_or_else(|| self.no(at(e), path)),
                _ => self.func_value(e, want),
            },
        }
    }

    // ------------------------------------------------------- operators ----

    /// Use the value inside an optional one
    pub fn unopt(&mut self, e: E) -> E {
        match self.t.see(&e.ty) {
            Ty::Opt(inner) => E::atom(self.up(&format!("py::some({})", e.own())), self.t.see(&inner)),
            _ => e,
        }
    }

    pub fn binop(&mut self, op: &str, l: E, r: E, offset: u32) -> R<E> {
        let (l, r) = (self.unopt(l), self.unopt(r));
        let (lt, rt) = (self.full(&l.ty), self.full(&r.ty));
        let number = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool);
        match (&lt, &rt) {
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(E::unknown()),
            (Ty::Never, _) => Ok(l),
            (_, Ty::Never) => Ok(E::atom(format!("{{ let _ = {}; {} }}", l.own(), r.code), Ty::Never)),
            (Ty::Class(c), _) if self.class_op(*c, op, false).is_some() => self.operator_method(*c, op, false, l, r, offset),
            (_, Ty::Class(c)) if self.class_op(*c, op, true).is_some() => self.operator_method(*c, op, true, r, l, offset),
            (Ty::Class(c), _) | (_, Ty::Class(c)) if self.also_plain(*c) => {
                let l = self.as_plain(l);
                // what a text shows is the member
                if op == "%" && matches!(self.full(&l.ty), Ty::Str | Ty::Bytes) {
                    let r = self.coerce(r, &Ty::Any)?;
                    return self.binop(op, l, r, offset);
                }
                let r = self.as_plain(r);
                self.binop(op, l, r, offset)
            }
            (Ty::Ext(_), _) | (_, Ty::Ext(_)) => self.layer_op(op, l, r, offset),
            (Ty::Any, _) | (_, Ty::Any) => {
                let (l, r) = (self.coerce(l, &Ty::Any)?, self.coerce(r, &Ty::Any)?);
                self.ask_operator(op);
                Ok(E::atom(self.up(&format!("py::binary({op:?}, {}, {})", l.by_ref(), r.by_ref())), Ty::Any))
            }
            (a, b) if number(a) && number(b) => self.arithmetic(op, l, r, offset),
            (Ty::Str, _) if op == "%" => {
                if !self.prints_as_python(&rt) {
                    return self.no(offset, format!("str % {}", self.show(&rt)));
                }
                let r = self.coerce(r, &Ty::Any)?;
                Ok(E::atom(self.up(&format!("py::modulo_text({}, {})", l.by_ref(), r.by_ref())), Ty::Str))
            }
            (Ty::Bytes, _) if op == "%" => {
                if !self.prints_as_python(&rt) {
                    return self.no(offset, format!("bytes % {}", self.show(&rt)));
                }
                let r = self.coerce(r, &Ty::Any)?;
                Ok(E::atom(self.up(&format!("py::modulo_bytes({}, {})", l.by_ref(), r.by_ref())), Ty::Bytes))
            }
            (Ty::Str, Ty::Str) if op == "+" => Ok(E::atom(format!("{}.add({})", l.head(), r.by_ref()), Ty::Str)),
            (Ty::Str, Ty::Int) if op == "*" => Ok(E::atom(format!("{}.times({})", l.head(), r.own()), Ty::Str)),
            (Ty::Int, Ty::Str) if op == "*" => Ok(E::atom(format!("{}.times({})", r.head(), l.own()), Ty::Str)),
            (Ty::Bytes, Ty::Bytes) if op == "+" => Ok(E::atom(format!("{}.add({})", l.head(), r.by_ref()), Ty::Bytes)),
            (Ty::Bytes, Ty::Int) if op == "*" => Ok(E::atom(format!("{}.times({})", l.head(), r.own()), Ty::Bytes)),
            (Ty::Int, Ty::Bytes) if op == "*" => Ok(E::atom(format!("{}.times({})", r.head(), l.own()), Ty::Bytes)),
            (Ty::List(_), Ty::List(_)) | (Ty::VTuple(_), Ty::VTuple(_)) if op == "+" => {
                let ty = self.t.join(&l.ty, &r.ty);
                let (l, r) = (self.coerce(l, &ty)?, self.coerce(r, &ty)?);
                Ok(E::atom(format!("{}.plus({})", l.head(), r.by_ref()), self.t.fresh(&ty)))
            }
            (Ty::List(_), Ty::Int) | (Ty::VTuple(_), Ty::Int) if op == "*" => Ok(E::atom(format!("{}.times({})", l.head(), r.own()), l.ty.clone())),
            (Ty::Int, Ty::List(_)) | (Ty::Int, Ty::VTuple(_)) if op == "*" => Ok(E::atom(format!("{}.times({})", r.head(), l.own()), r.ty.clone())),
            (Ty::Tuple(a), Ty::Int) if op == "*" => {
                let item = a.iter().fold(Ty::Unknown, |acc, x| self.t.join(&acc, x));
                let vt = Ty::VTuple(Box::new(if item == Ty::Unknown { Ty::Any } else { item }));
                let l = self.coerce(l, &vt)?;
                Ok(E::atom(format!("{}.times({})", l.head(), r.own()), vt))
            }
            (Ty::Int, Ty::Tuple(a)) if op == "*" => {
                let item = a.iter().fold(Ty::Unknown, |acc, x| self.t.join(&acc, x));
                let vt = Ty::VTuple(Box::new(if item == Ty::Unknown { Ty::Any } else { item }));
                let r = self.coerce(r, &vt)?;
                Ok(E::atom(format!("{}.times({})", r.head(), l.own()), vt))
            }
            (Ty::Tuple(a), Ty::Tuple(b)) if op == "+" => self.join_tuples(&l, a, &r, b),
            (Ty::Tuple(a), Ty::VTuple(_)) | (Ty::VTuple(_), Ty::Tuple(a)) if op == "+" => {
                let ty = a.iter().fold(self.t.join(&lt, &rt), |t, _| t);
                let (l, r) = (self.coerce(l, &ty)?, self.coerce(r, &ty)?);
                Ok(E::atom(format!("{}.plus({})", l.head(), r.by_ref()), ty))
            }
            (Ty::Set(_), Ty::Set(_)) if "|&-^".contains(op) => {
                let ty = self.t.join(&l.ty, &r.ty);
                let name = match op {
                    "|" => "union",
                    "&" => "intersection",
                    "-" => "difference",
                    _ => "symmetric_difference",
                };
                Ok(E::atom(format!("{}.{name}({})", l.head(), r.by_ref()), self.t.fresh(&ty)))
            }
            (Ty::Dict(..), Ty::Dict(..)) if "+-&|".contains(op) && (self.t.may_count(&l.ty) || self.t.may_count(&r.ty)) => {
                let ty = self.t.join(&l.ty, &r.ty);
                Ok(E::atom(self.up(&format!("{}.counted({op:?}, &{})", l.head(), r.head())), ty))
            }
            (Ty::Dict(..), Ty::Dict(..)) if op == "|" => {
                let ty = self.t.join(&l.ty, &r.ty);
                Ok(E::atom(format!("{}.merged(&{})", l.head(), r.head()), self.t.fresh(&ty)))
            }
            (Ty::Native("posix path"), Ty::Str) if op == "/" => Ok(E::atom(format!("{}.join({})", l.head(), r.by_ref()), lt)),
            (Ty::Native("path"), Ty::Str | Ty::Native("path")) if op == "/" => {
                Ok(E::atom(format!("{}.join({})", l.head(), r.by_ref()), lt))
            }
            _ => match self.date_op(op, &l, &r)? {
                Some(made) => Ok(made),
                None => self.no(offset, format!("{} {op} {}", self.show(&lt), self.show(&rt))),
            },
        }
    }

    fn join_tuples(&mut self, l: &E, a: &[Ty], r: &E, b: &[Ty]) -> R<E> {
        let (x, y) = (self.temp("v"), self.temp("v"));
        let part = |v: &str, n: usize| (0..n).map(|i| format!("{v}.{i}.clone()")).collect::<Vec<_>>();
        let parts = [part(&x, a.len()), part(&y, b.len())].concat().join(", ");
        let ty = Ty::Tuple([a, b].concat());
        Ok(E::atom(format!("{{ let ({x}, {y}) = ({}, {}); ({parts}) }}", l.own(), r.own()), ty))
    }

    fn arithmetic(&mut self, op: &str, l: E, r: E, offset: u32) -> R<E> {
        let float = self.full(&l.ty) == Ty::Float || self.full(&r.ty) == Ty::Float;
        let small = r.code.trim_end_matches("i64").parse::<i64>().ok();
        if op == "/" {
            let zero = r.code.parse::<f64>().map_or(true, |n| n == 0.0);
            let (l, r) = (self.coerce(l, &Ty::Float)?, self.coerce(r, &Ty::Float)?);
            return Ok(if zero {
                E::atom(self.up(&format!("py::divide({}, {})", l.code, r.code)), Ty::Float)
            } else {
                E::low(format!("{} / {}", l.head(), r.head()), Ty::Float)
            });
        }
        let ty = if float { Ty::Float } else { Ty::Int };
        if op == "**" {
            return match (float, small) {
                (false, Some(n)) if n < 0 => {
                    let l = self.coerce(l, &Ty::Float)?;
                    Ok(E::atom(format!("{}.powi({n})", l.head()), Ty::Float))
                }
                (false, _) => Ok(E::atom(self.up(&format!("py::power({}, {})", l.own(), r.own())), Ty::Int)),
                _ => {
                    let (l, r) = (self.coerce(l, &Ty::Float)?, self.coerce(r, &Ty::Float)?);
                    Ok(E::atom(format!("({} as f64).powf({})", l.head(), r.code), Ty::Float))
                }
            };
        }
        let (l, r) = (self.coerce(l, &ty)?, self.coerce(r, &ty)?);
        Ok(match op {
            "+" | "-" | "*" => E::low(format!("{} {op} {}", l.head(), r.head()), ty),
            "//" | "%" if ty == Ty::Int && small.is_some_and(|n| n > 0) => {
                let name = if op == "//" { "div_euclid" } else { "rem_euclid" };
                E::atom(format!("({} as i64).{name}({})", l.head(), r.code), ty)
            }
            "//" => E::atom(self.up(&format!("py::floordiv({}, {})", typed(&l), typed(&r))), ty),
            "%" => E::atom(self.up(&format!("py::modulo({}, {})", typed(&l), typed(&r))), ty),
            // Rust's `<<` drops the bits that do not fit and `>>` stops at 64
            "<<" if ty == Ty::Int => E::atom(self.up(&format!("py::shift_left({}, {})", typed(&l), typed(&r))), ty),
            ">>" if ty == Ty::Int && !small.is_some_and(|n| (0..64).contains(&n)) => {
                E::atom(self.up(&format!("py::shift_right({}, {})", typed(&l), typed(&r))), ty)
            }
            // Each side keeps its own brackets: `(a | b) & c` is not `a | b & c`
            "&" | "|" | "^" | ">>" if ty == Ty::Int => E::low(format!("{} {op} {}", grouped(&l), grouped(&r)), ty),
            _ => return self.no(offset, format!("the operator {op} here")),
        })
    }

    fn class_op(&self, class: usize, op: &str, swapped: bool) -> Option<usize> {
        self.method(class, &format!("__{}{}__", if swapped { "r" } else { "" }, op_method(op)))
    }
    /// Objects of unknown type may have the operator as a method of their class
    pub(super) fn ask_operator(&mut self, op: &str) {
        self.dyn_calls.extend([format!("__{}__", op_method(op)), format!("__r{}__", op_method(op))]);
    }
    fn operator_method(&mut self, class: usize, op: &str, swapped: bool, me: E, other: E, offset: u32) -> R<E> {
        let name = format!("__{}{}__", if swapped { "r" } else { "" }, op_method(op));
        let id = self.class_op(class, op, swapped).unwrap_or(0);
        self.call_method(me, class, &name, id, vec![call::Arg::done(other)], offset)
    }

    fn unary(&mut self, u: &'static ast::ExprUnaryOp, offset: u32) -> R<E> {
        if u.op == UnaryOp::Not {
            let inner = self.cond(&u.operand)?;
            return Ok(E::low(negate(&inner), Ty::Bool));
        }
        let e = self.value(&u.operand)?;
        let e = self.unopt(e);
        let e = self.as_plain(e);
        let ty = self.full(&e.ty);
        Ok(match (u.op, &ty) {
            (_, Ty::Unknown) => e,
            (UnaryOp::USub, Ty::Int | Ty::Float) => E::low(format!("-{}", e.head()), ty),
            (UnaryOp::USub, Ty::Bool) => E::low(format!("-({} as i64)", e.head()), Ty::Int),
            (UnaryOp::USub | UnaryOp::UAdd | UnaryOp::Invert, Ty::Any) => {
                let (method, asked) = match u.op {
                    UnaryOp::USub => ("negate", "__neg__"),
                    UnaryOp::UAdd => ("positive", "__pos__"),
                    _ => ("invert", "__invert__"),
                };
                self.dyn_calls.insert(asked.to_string());
                E::atom(self.up(&format!("{}.{method}()", e.head())), Ty::Any)
            }
            (UnaryOp::USub, Ty::Native("timedelta")) => E::atom(self.up(&format!("{}.negated()", e.head())), ty),
            (UnaryOp::USub, Ty::Ext(_)) => E::low(format!("-{}", e.own()), ty),
            (UnaryOp::UAdd, Ty::Int | Ty::Float) => e,
            (UnaryOp::UAdd, Ty::Bool) => E::low(format!("({} as i64)", e.head()), Ty::Int),
            (UnaryOp::UAdd | UnaryOp::Invert, Ty::Class(c)) => {
                let name = if u.op == UnaryOp::UAdd { "__pos__" } else { "__invert__" };
                match self.method(*c, name) {
                    Some(id) => return self.call_method(e, *c, name, id, Vec::new(), offset),
                    None => return self.no(offset, format!("this operator on {}", self.show(&ty))),
                }
            }
            (UnaryOp::Invert, Ty::Int) => E::low(format!("!{}", e.head()), ty),
            (UnaryOp::USub, Ty::Class(c)) => match self.method(*c, "__neg__") {
                Some(id) => return self.call_method(e, *c, "__neg__", id, Vec::new(), offset),
                None => return self.no(offset, "a minus sign on this object"),
            },
            _ => return self.no(offset, format!("this operator on {}", self.show(&ty))),
        })
    }

    /// `x or y` and `x and y`, which give one of the two values
    fn bool_value(&mut self, b: &'static ast::ExprBoolOp, want: &Ty) -> R<E> {
        self.bool_rest(b.op, &b.values, want)
    }
    fn bool_rest(&mut self, op: BoolOp, values: &'static [Expr], want: &Ty) -> R<E> {
        let first = self.expr(&values[0], want)?;
        if values.len() == 1 {
            return Ok(first);
        }
        let mark = self.cx.narrow.len();
        let (yes, no) = self.learn(&values[0])?;
        self.cx.narrow.extend(if op == BoolOp::And { yes } else { no });
        let ready = self.cx.assigned.clone();
        let ft = self.t.see(&first.ty);
        let kept = match (&ft, op) {
            (Ty::Opt(t), BoolOp::Or) => (**t).clone(),
            _ => ft.clone(),
        };
        let hint = if matches!(want, Ty::Unknown) { kept.clone() } else { want.clone() };
        let rest = self.bool_rest(op, &values[1..], &hint);
        self.cx.narrow.truncate(mark);
        self.cx.assigned = ready;
        let rest = rest?;
        let sign = if op == BoolOp::And { "&&" } else { "||" };
        if self.full(&ft) == Ty::Bool && self.full(&rest.ty) == Ty::Bool {
            return Ok(E::low(format!("{} {sign} {}", first.head(), rest.head()), Ty::Bool));
        }
        let ty = self.t.join(&kept, &rest.ty);
        let v = self.temp("v");
        let left = E::atom(v.clone(), ft);
        let test = self.truth(&E { kind: Kind::Place, ..left.clone() });
        let (left, rest) = (self.coerce(left, &ty)?, self.coerce(rest, &ty)?);
        let (a, b) = if op == BoolOp::Or { (left.own(), rest.own()) } else { (rest.own(), left.own()) };
        Ok(E::atom(format!("{{ let {v} = {}; if {test} {{ {a} }} else {{ {b} }} }}", first.own()), ty))
    }

    fn if_value(&mut self, i: &'static ast::ExprIfExp, want: &Ty) -> R<E> {
        let test = self.cond(&i.test)?;
        let (yes, no) = self.learn(&i.test)?;
        if test == "true" {
            return self.with_facts(yes, |g| g.expr(&i.body, want));
        }
        if test == "false" {
            return self.with_facts(no, |g| g.expr(&i.orelse, want));
        }
        let a = self.with_facts(yes, |g| g.expr(&i.body, want))?;
        let b = self.with_facts(no, |g| g.expr(&i.orelse, want))?;
        let ty = self.t.join(&a.ty, &b.ty);
        // no wanted type is `Unknown` itself, which `full` would read as any type
        let wanted = *want != Ty::Unknown && !matches!(self.full(want), Ty::Unknown);
        let ty = if wanted && !matches!(self.full(&ty), Ty::Any) && self.fits(&ty, want) {
            want.clone()
        } else {
            ty
        };
        let (a, b) = (self.coerce(a, &ty)?, self.coerce(b, &ty)?);
        Ok(E::low(format!("if {test} {{ {} }} else {{ {} }}", a.own(), b.own()), ty))
    }

    // ----------------------------------------------------- true or not ----

    pub fn truth(&mut self, e: &E) -> String {
        match self.full(&e.ty) {
            Ty::Bool => e.code.clone(),
            Ty::Int => format!("{} != 0", e.head()),
            Ty::Str | Ty::Bytes | Ty::List(_) | Ty::Dict(..) | Ty::Set(_) | Ty::Deque(_) | Ty::VTuple(_) => format!("!{}.is_empty()", e.head()),
            _ => format!("py::truthy({})", e.by_ref()),
        }
    }

    /// A test, as a Rust bool
    pub fn cond(&mut self, e: X) -> R<String> {
        match e {
            Expr::BoolOp(b) => {
                let mark = self.cx.narrow.len();
                let ready = self.cx.assigned.clone();
                let mut parts = Vec::new();
                let sign = if b.op == BoolOp::And { "&&" } else { "||" };
                let (stop, skip) = if b.op == BoolOp::And { ("false", "true") } else { ("true", "false") };
                let mut out = Ok(());
                for v in &b.values {
                    match self.cond(v).and_then(|code| Ok((code, self.learn(v)?))) {
                        Ok((code, _)) if code == skip => {}
                        Ok((code, (yes, no))) => {
                            let ends = code == stop;
                            parts.push(code);
                            if ends {
                                break;
                            }
                            self.cx.narrow.extend(if b.op == BoolOp::And { yes } else { no });
                        }
                        Err(err) => {
                            out = Err(err);
                            break;
                        }
                    }
                }
                self.cx.narrow.truncate(mark);
                if b.op == BoolOp::Or || b.values.len() > 1 {
                    self.keep_first_assigned(ready, &b.values[0]);
                }
                out?;
                if parts.is_empty() {
                    return Ok(skip.to_string());
                }
                if parts.len() > 1 {
                    let wrap = |p: &String| if p.contains(' ') { format!("({p})") } else { p.clone() };
                    return Ok(parts.iter().map(wrap).collect::<Vec<_>>().join(&format!(" {sign} ")));
                }
                Ok(parts.remove(0))
            }
            Expr::UnaryOp(u) if u.op == UnaryOp::Not => Ok(negate(&self.cond(&u.operand)?)),
            Expr::Compare(c) => self.comparison(c, at(e)),
            _ if self.imported(e) => Ok("true".to_string()),
            _ => {
                let made = self.value(e)?;
                Ok(self.truth(&made))
            }
        }
    }

    /// `int(text, 16) % n`, where the number itself may not fit in 64 bits
    fn int_text_mod(&mut self, b: &'static ast::ExprBinOp) -> R<Option<E>> {
        let Expr::Call(c) = &*b.left else { return Ok(None) };
        let plain = b.op == Operator::Mod && c.keywords.is_empty() && matches!(c.args.len(), 1 | 2);
        if !plain || self.path(&c.func).as_deref() != Some("int") || matches!(c.args[0], Expr::Starred(_)) {
            return Ok(None);
        }
        let text = self.value(&c.args[0])?;
        if self.full(&text.ty) != Ty::Str {
            return Ok(None);
        }
        let base = match c.args.get(1) {
            Some(base) => self.as_type(base, &Ty::Int)?.own(),
            None => "10".to_string(),
        };
        let n = self.value(&b.right)?;
        if self.full(&n.ty) != Ty::Int {
            return Ok(None);
        }
        Ok(Some(E::atom(self.up(&format!("py::int_from_str_mod({}, {base}, {})", text.by_ref(), n.own())), Ty::Int)))
    }

    /// A library, or a function or class of one, which an `import` in a `try`
    /// gave its name: it is there
    fn imported(&mut self, e: X) -> bool {
        let Expr::Name(n) = e else { return false };
        let name = n.id.as_str();
        self.m.imports.contains_key(name) && self.path(e).is_some_and(|path| self.library_value(&path).is_none())
    }

    /// After `a and b` only names set by `a` are certain to have a value
    fn keep_first_assigned(&mut self, before: Option<HashSet<String>>, first: X) {
        fn walrus(e: X, out: &mut Vec<String>) {
            match e {
                Expr::NamedExpr(n) => targets(&n.target, out),
                Expr::Compare(c) => walrus(&c.left, out),
                Expr::UnaryOp(u) => walrus(&u.operand, out),
                _ => {}
            }
        }
        let mut names = Vec::new();
        walrus(first, &mut names);
        self.cx.assigned = before.map(|mut set| {
            set.extend(names);
            set
        });
    }

    fn comparison(&mut self, c: &'static ast::ExprCompare, offset: u32) -> R<String> {
        if c.ops.len() == 1 {
            return self.compare_pair(&c.left, c.ops[0], &c.comparators[0], offset);
        }
        let mut lets = String::new();
        let mut parts = Vec::new();
        let mut left = self.value(&c.left)?;
        for (i, (op, right)) in c.ops.iter().zip(&c.comparators).enumerate() {
            let mut r = self.value(right)?;
            // The middle values are used twice but must be worked out once
            if i + 1 < c.ops.len() && r.kind != Kind::Place && r.code.parse::<f64>().is_err() {
                let v = self.temp("v");
                lets.push_str(&format!("let {v} = {}; ", typed(&r)));
                r = E::place(v, r.ty);
            }
            parts.push(self.compare(left, *op, r.clone(), offset)?);
            left = r;
        }
        let all = parts.join(" && ");
        Ok(if lets.is_empty() { all } else { format!("{{ {lets}{all} }}") })
    }

    fn compare_pair(&mut self, left: X, op: CmpOp, right: X, offset: u32) -> R<String> {
        if matches!(op, CmpOp::In | CmpOp::NotIn) {
            let code = self.contains(left, right, offset)?;
            return Ok(if op == CmpOp::In { code } else { negate(&code) });
        }
        if let (true, Some(class)) = (matches!(op, CmpOp::Is | CmpOp::Eq | CmpOp::IsNot | CmpOp::NotEq), self.type_test(left, right)?) {
            return Ok(if matches!(op, CmpOp::Is | CmpOp::Eq) { class } else { negate(&class) });
        }
        if matches!(op, CmpOp::Is | CmpOp::IsNot) && is_none(right) && self.imported(left) {
            return Ok((op == CmpOp::IsNot).to_string());
        }
        let tested = name_of(left).filter(|n| matches!(op, CmpOp::Is | CmpOp::IsNot) && is_none(right) && self.only_tested(n));
        let l = match tested {
            Some(name) => self.read(name, at(left))?,
            None => self.value(left)?,
        };
        let r = self.expr(right, &l.ty.clone())?;
        self.compare(l, op, r, offset)
    }

    /// The type and traceback that `with` hands to `__exit__` are kept as the
    /// exception itself, which answers only whether there is one and its kind
    pub fn only_tested(&self, name: &str) -> bool {
        let f = &self.m.funcs[self.cx.func];
        if f.class.is_none() || f.name != "__exit__" || !self.managed.contains(&self.cx.func) {
            return false;
        }
        f.params.iter().enumerate().any(|(i, p)| p.name == name && (matches!(i, 0 | 2) || p.kind == ParamKind::Rest))
    }

    /// `type(x) is C`
    fn type_test(&mut self, left: X, right: X) -> R<Option<String>> {
        let Expr::Call(c) = left else { return Ok(None) };
        if self.path(&c.func).as_deref() != Some("type") || c.args.len() != 1 {
            return Ok(None);
        }
        let e = self.value(&c.args[0])?;
        let renamed = self.path(right).and_then(|path| super::net::shown_name(&path));
        let name = renamed.map_or_else(|| dotted(right).unwrap_or_default(), str::to_string);
        // the test goes by the written name, which two modules may share
        let written = crate::link::restore_name(&name);
        if self.m.classes.iter().any(|c| c.name != name && crate::link::restore_name(&c.name) == written) {
            return self.no(at(right), format!("type(x) with {written}, a name two classes have"));
        }
        Ok(Some(format!("py::class_name({}) == {name:?}", typed_ref(&e))))
    }

    pub fn compare(&mut self, mut l: E, op: CmpOp, mut r: E, offset: u32) -> R<String> {
        // a bytearray compares with bytes by what it holds
        if !matches!(op, CmpOp::Is | CmpOp::IsNot) {
            let (a, b) = (self.full(&l.ty), self.full(&r.ty));
            let may = |t: &Ty, wanted: &Ty| t == wanted || matches!(t, Ty::Opt(inner) if **inner == *wanted);
            let array = Ty::Native("bytearray");
            let held = |e: &E, t: &Ty| match t {
                Ty::Opt(_) => E::atom(format!("{}.as_ref().map(|x| x.bytes())", e.head()), Ty::Opt(Box::new(Ty::Bytes))),
                _ => E::atom(format!("{}.bytes()", e.head()), Ty::Bytes),
            };
            if may(&a, &array) && may(&b, &Ty::Bytes) {
                l = held(&l, &a);
            } else if may(&b, &array) && may(&a, &Ty::Bytes) {
                r = held(&r, &b);
            }
        }
        // the parts of an address compare as the tuple they are
        if !matches!(op, CmpOp::Is | CmpOp::IsNot) {
            (l, r) = (self.parts_as_tuple(l), self.parts_as_tuple(r));
        }
        match op {
            CmpOp::Eq => self.equal(l, r),
            CmpOp::NotEq => Ok(negate(&self.equal(l, r)?)),
            CmpOp::Is => self.identical(l, r),
            CmpOp::IsNot => Ok(negate(&self.identical(l, r)?)),
            CmpOp::Lt => self.order("<", l, r, offset),
            CmpOp::LtE => self.order("<=", l, r, offset),
            CmpOp::Gt => self.order(">", l, r, offset),
            CmpOp::GtE => self.order(">=", l, r, offset),
            _ => self.no(offset, "this comparison"),
        }
    }

    fn numbers(&mut self, l: &E, r: &E) -> R<Option<(E, E)>> {
        let number = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool);
        let (lt, rt) = (self.full(&l.ty), self.full(&r.ty));
        if !number(&lt) || !number(&rt) {
            return Ok(None);
        }
        let ty = match (&lt, &rt) {
            (Ty::Float, _) | (_, Ty::Float) => Ty::Float,
            (Ty::Bool, Ty::Bool) => Ty::Bool,
            _ => Ty::Int,
        };
        Ok(Some((self.coerce(l.clone(), &ty)?, self.coerce(r.clone(), &ty)?)))
    }

    fn none_test(&mut self, e: &E) -> String {
        match self.full(&e.ty) {
            Ty::None => "true".to_string(),
            Ty::Opt(_) | Ty::Any => format!("{}.is_none()", e.head()),
            Ty::Unknown => "true && true".to_string(),
            _ => "false".to_string(),
        }
    }

    /// A member of an enum of texts or numbers beside something that is not of
    /// its class counts as its value
    fn apart(&self, l: E, r: E) -> (E, E) {
        let (a, b) = (self.full(&l.ty), self.full(&r.ty));
        if a == b { (l, r) } else { (self.as_plain(l), self.as_plain(r)) }
    }
    /// The number or text that a member of such an enum is
    pub fn as_plain(&self, e: E) -> E {
        match self.full(&e.ty) {
            Ty::Class(c) if self.also_plain(c) => E::atom(format!("{}.value()", e.head()), self.fact(&(Slot::Attr, c, "value".to_string()))),
            _ => e,
        }
    }

    pub fn equal(&mut self, l: E, r: E) -> R<String> {
        let (l, r) = if matches!(self.full(&l.ty), Ty::None) || matches!(self.full(&r.ty), Ty::None) { (l, r) } else { self.apart(l, r) };
        if let Some(code) = self.layer_equal(&l, &r) {
            return Ok(code);
        }
        if let Some((l, r)) = self.numbers(&l, &r)? {
            return Ok(format!("{} == {}", l.head(), r.head()));
        }
        match (self.full(&l.ty), self.full(&r.ty)) {
            (Ty::None, _) => return Ok(self.none_test(&r)),
            (_, Ty::None) => return Ok(self.none_test(&l)),
            (Ty::Str, Ty::Str) => {
                if let (Some(a), Some(b)) = (&l.lit, &r.lit) {
                    return Ok((a == b).to_string());
                }
                let (l, r) = if l.lit.is_some() { (r, l) } else { (l, r) };
                let right = r.lit.as_ref().map_or(r.head(), |t| format!("{t:?}"));
                return Ok(format!("{} == {right}", l.head()));
            }
            _ => {}
        }
        let ty = self.t.join(&l.ty, &r.ty);
        let (l, r) = (self.coerce(l, &ty)?, self.coerce(r, &ty)?);
        Ok(format!("py::eq({}, {})", typed_ref(&l), typed_ref(&r)))
    }

    fn identical(&mut self, l: E, r: E) -> R<String> {
        match (self.full(&l.ty), self.full(&r.ty)) {
            (Ty::None, _) => return Ok(self.none_test(&r)),
            (_, Ty::None) => return Ok(self.none_test(&l)),
            (Ty::Bool, Ty::Bool) => return Ok(format!("{} == {}", l.head(), r.head())),
            _ => {}
        }
        let ty = self.t.join(&l.ty, &r.ty);
        let (l, r) = (self.coerce(l, &ty)?, self.coerce(r, &ty)?);
        Ok(format!("py::same({}, {})", typed_ref(&l), typed_ref(&r)))
    }

    fn order(&mut self, op: &str, l: E, r: E, offset: u32) -> R<String> {
        let number = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool);
        let kinds = (self.full(&self.as_plain(l.clone()).ty), self.full(&self.as_plain(r.clone()).ty));
        // the error names the class
        let apart = !matches!(&kinds, (Ty::Str, b) | (b, Ty::Str) if number(b));
        let (l, r) = if apart { self.apart(l, r) } else { (self.coerce(l, &Ty::Any)?, self.coerce(r, &Ty::Any)?) };
        if let Some((l, r)) = self.numbers(&l, &r)? {
            // `a as f64 < b` reads as a type argument in Rust
            return Ok(format!("{} {op} {}", l.head(), r.head()));
        }
        if let (Ty::Set(_), Ty::Set(_)) = (self.full(&l.ty), self.full(&r.ty)) {
            let (small, big) = if op.starts_with('<') { (l, r) } else { (r, l) };
            let subset = format!("{}.issubset({})", small.head(), big.by_ref());
            let strict = format!("{} && {}.length() < {}.length()", subset, small.head(), big.head());
            return Ok(if op.len() == 2 { subset } else { strict });
        }
        if let (Ty::Class(c), _) = (self.full(&l.ty), 0) {
            let name = match op {
                "<" => "__lt__",
                "<=" => "__le__",
                ">" => "__gt__",
                _ => "__ge__",
            };
            // a subclass with the mirrored method is asked first, which only
            // the running program can tell
            let mirrored = match op {
                "<" => "__gt__",
                "<=" => "__ge__",
                ">" => "__lt__",
                _ => "__le__",
            };
            let below = self.family(c).into_iter().any(|b| b != c && self.method(b, mirrored) != self.method(c, mirrored));
            if let Some(id) = self.method(c, name).filter(|_| !below) {
                let made = self.call_method(l, c, name, id, vec![call::Arg::done(r)], offset)?;
                return Ok(self.truth(&made));
            }
        }
        let ty = self.t.join(&l.ty, &r.ty);
        let (l, r) = (self.coerce(l, &ty)?, self.coerce(r, &ty)?);
        if self.full(&ty) == Ty::Str {
            return Ok(format!("{} {op} {}", l.head(), r.head()));
        }
        let name = match op {
            "<" => "lt",
            "<=" => "le",
            ">" => "gt",
            _ => "ge",
        };
        Ok(self.up(&format!("py::{name}({}, {})", typed_ref(&l), typed_ref(&r))))
    }

    /// Whether a value of this type may be one Python has no hash for
    pub fn may_lack_hash(&self, ty: &Ty) -> bool {
        match self.full(ty) {
            Ty::Any | Ty::List(_) | Ty::Dict(..) | Ty::Deque(_) => true,
            Ty::Class(c) => !self.class(c).is_enum && self.family(c).into_iter().any(|c| self.unhashable(c)),
            Ty::Opt(t) | Ty::VTuple(t) => self.may_lack_hash(&t),
            Ty::Tuple(items) => items.iter().any(|t| self.may_lack_hash(t)),
            _ => false,
        }
    }
    /// A key for a dict or an item for a set, which Python refuses if it has
    /// no hash
    pub fn as_key(&self, key: E, ty: &Ty) -> E {
        let text = key.code.strip_prefix("py::Value::Str(py::s(\"").and_then(|c| c.strip_suffix("\"))"));
        if !self.may_lack_hash(ty) || text.is_some_and(|t| !t.contains('"')) {
            return key;
        }
        let ty = key.ty.clone();
        E::atom(self.up(&format!("py::key({})", typed(&key))), ty)
    }
    /// A dict or set made of what an iterator gives
    pub fn gathered(&self, kind: &str, items: &str, key: &Ty) -> String {
        if self.may_lack_hash(key) {
            return self.up(&format!("py::{kind}::gather({items})"));
        }
        format!("py::{kind}::collect({items})")
    }

    /// `x in y`
    fn contains(&mut self, left: X, right: X, offset: u32) -> R<String> {
        let l = self.value(left)?;
        let shown = match right {
            Expr::Tuple(t) => Some(&t.elts),
            Expr::List(t) => Some(&t.elts),
            Expr::Set(t) => Some(&t.elts),
            _ => None,
        };
        if let Some(elts) = shown.filter(|x| !x.iter().any(|e| matches!(e, Expr::Starred(_)))) {
            let ty = l.ty.clone();
            let l = if matches!(right, Expr::Set(_)) { self.as_key(l, &ty) } else { l };
            return self.one_of(l, elts);
        }
        let r = match self.environ_read(right) {
            Some(all) => all,
            None => self.value(right)?,
        };
        let r = self.unopt(r);
        let r = self.as_sequence(r);
        let seen = self.t.see(&r.ty);
        Ok(match (&seen, self.full(&seen)) {
            (_, Ty::Unknown) => "true && true".to_string(),
            (_, Ty::Str | Ty::Native("web headers")) => {
                let l = self.coerce(l, &Ty::Str)?;
                format!("{}.has({})", r.head(), l.by_ref())
            }
            (_, Ty::Any) => {
                let l = self.coerce(l, &Ty::Any)?;
                self.up(&format!("{}.has({})", r.head(), l.by_ref()))
            }
            (_, Ty::Bytes) => {
                let part = self.needle(l)?;
                format!("{}.has({part})", r.head())
            }
            (Ty::List(t) | Ty::Set(t) | Ty::Deque(t) | Ty::VTuple(t) | Ty::Dict(t, _), _) => {
                // Looking for a value teaches nothing about what is stored
                let (have, item) = (self.full(&l.ty), self.full(t));
                let l = if matches!(seen, Ty::Set(_) | Ty::Dict(..)) { self.as_key(l, &have) } else { l };
                if have == Ty::Any && !matches!(item, Ty::Any | Ty::Unknown) {
                    // a value of another type is not in it, unless it is equal
                    // all the same, as 1.0 and 1 are
                    let (v, all, x) = (self.temp("v"), self.temp("all"), self.temp("x"));
                    let scan = format!("{all}.iter().any(|x| py::eq(&py::look(&x), &{v}))");
                    format!("{{ let ({v}, {all}) = ({}, {}); match py::cast::<{}>(&{v}) {{ Ok({x}) => {all}.has(&{x}), Err(_) => {scan} }} }}", l.own(), r.own(), self.rust(&item))
                } else if self.fits(&have, &item) && !matches!(have, Ty::Opt(_)) {
                    let l = self.coerce(l, &item)?;
                    format!("{}.has({})", r.head(), typed_ref(&l))
                } else {
                    let l = self.look(l)?;
                    let v = self.temp("v");
                    format!("{{ let {v} = {}; {}.iter().any(|x| py::eq(&py::look(&x), &{v})) }}", l.own(), r.head())
                }
            }
            (Ty::Tuple(items), _) => {
                let v = self.temp("v");
                let whole = self.temp("v");
                let mut tests = Vec::new();
                for (i, t) in items.iter().enumerate() {
                    tests.push(self.equal(E::place(v.clone(), l.ty.clone()), E::place(format!("{whole}.{i}"), t.clone()))?);
                }
                format!("{{ let ({v}, {whole}) = ({}, {}); {} }}", typed(&l), r.own(), tests.join(" || "))
            }
            (_, Ty::Class(c)) if self.method(c, "__contains__").is_some() => {
                let id = self.method(c, "__contains__").unwrap_or(0);
                let made = self.call_method(r, c, "__contains__", id, vec![call::Arg::done(l)], offset)?;
                self.truth(&made)
            }
            (_, Ty::Class(c)) if self.class(c).builtin_base.is_some() => {
                let base = self.class(c).builtin_base.clone().unwrap_or_default();
                match base.as_str() {
                    "str" => {
                        let l = self.coerce(l, &Ty::Str)?;
                        format!("{}.__inner().get().has({})", r.head(), l.by_ref())
                    }
                    "dict" | "list" => {
                        let l = self.coerce(l, &Ty::Any)?;
                        format!("{}.__inner().has({})", r.head(), l.by_ref())
                    }
                    _ => return self.no(offset, format!("'in' on {}", self.class(c).name)),
                }
            }
            // by member or by value, and not by name
            (Ty::Type(c), _) if self.class(*c).is_enum => {
                let (class, name) = (*c, ident(&self.class(*c).name));
                let l = if self.also_plain(class) { self.as_plain(l) } else { l };
                match self.full(&l.ty) {
                    Ty::Unknown => "true && true".to_string(),
                    Ty::Class(d) if d == class => format!("{{ let _ = {}; true }}", l.by_ref()),
                    _ => {
                        let of = if self.also_plain(class) { E::atom("m.value()", self.fact(&(Slot::Attr, class, "value".to_string()))) } else { E::atom("m", Ty::Class(class)) };
                        let value = E::atom("m.value()", self.fact(&(Slot::Attr, class, "value".to_string())));
                        let own = if self.full(&l.ty) == Ty::Any && !self.also_plain(class) { self.equal(of, E::place("v", l.ty.clone()))? + " || " } else { String::new() };
                        let same = self.equal(value, E::place("v", l.ty.clone()))?;
                        format!("{{ let v = {}; {name}::all().into_iter().any(|m| {own}{same}) }}", l.own())
                    }
                }
            }
            (_, other) => return self.no(offset, format!("'in' on {}", self.show(&other))),
        })
    }

    fn one_of(&mut self, l: E, elts: &'static [Expr]) -> R<String> {
        if elts.is_empty() {
            return Ok("false".to_string());
        }
        let texts: Option<Vec<&str>> = elts.iter().map(text).collect();
        if let (Some(texts), Ty::Str) = (texts, self.full(&l.ty)) {
            let options: Vec<String> = texts.iter().map(|t| format!("{t:?}")).collect();
            return Ok(format!("matches!(&*{}, {})", l.head(), options.join(" | ")));
        }
        let simple = l.kind == Kind::Place;
        let v = if simple { l.code.clone() } else { self.temp("v") };
        let mut tests = Vec::new();
        for e in elts {
            let r = self.value(e)?;
            tests.push(self.equal(E::place(v.clone(), l.ty.clone()), r)?);
        }
        let all = tests.join(" || ");
        Ok(if simple { all } else { format!("{{ let {v} = {}; {all} }}", typed(&l)) })
    }

    // ------------------------------------------------------ attributes ----

    pub fn field_fn(&self, owner: usize, name: &str) -> String {
        let family = self.component(owner);
        let clash = family.iter().any(|c| {
            (*c != owner && self.fields.get(&(*c, name.to_string())) == Some(c)) || self.class(*c).methods.iter().any(|(n, _)| n == name)
        });
        if clash { format!("{}__f_{name}", self.class(owner).name) } else { ident(name) }
    }
    /// `object.field`, as the cell that holds it
    pub fn field_cell(&self, obj: &E, owner: usize, name: &str) -> String {
        format!("{}.{}()", obj.head(), self.field_fn(owner, name))
    }
    pub fn read_field(&mut self, obj: &E, owner: usize, name: &str) -> R<E> {
        let key = (Slot::Field, owner, name.to_string());
        if let Ty::Class(c) = self.t.see(&obj.ty) {
            // An object that never set the attribute still sees its class's value
            if !self.attr_holders(c, name).is_empty() {
                return self.field_or_class(obj, c, owner, name);
            }
        }
        let ty = self.fact(&key);
        let cell = self.field_cell(obj, owner, name);
        if self.late.contains(&(owner, name.to_string())) {
            // the error names the class of the object, which may be a subclass
            let held = self.rust(&Ty::Class(owner));
            let shown = |o: &str| format!("py::Object::class_name(std::borrow::Borrow::<{held}>::borrow(&{o}))");
            let simple = obj.kind == Kind::Ref || (obj.kind == Kind::Place && !obj.code.contains('('));
            let read = if simple {
                self.up(&format!("{cell}.try_get({}, {name:?})", shown(&obj.head())))
            } else {
                let o = self.temp("o");
                let cell = self.field_cell(&E::place(o.clone(), obj.ty.clone()), owner, name);
                let read = self.up(&format!("{cell}.try_get({}, {name:?})", shown(&o)));
                format!("{{ let {o} = {}; {read} }}", obj.own())
            };
            return Ok(E::atom(read, ty));
        }
        Ok(E::atom(format!("{cell}.get()"), ty))
    }

    fn field_or_class(&mut self, obj: &E, c: usize, owner: usize, name: &str) -> R<E> {
        let key = (Slot::Field, owner, name.to_string());
        for holder in self.attr_holders(c, name) {
            let ty = self.fact(&(Slot::Attr, holder, name.to_string()));
            if ty != Ty::Unknown {
                self.feed(&key, &ty);
            }
        }
        let ty = self.fact(&key);
        let o = self.temp("o");
        let inner = E::place(o.clone(), obj.ty.clone());
        let shared = self.class_value(&inner, c, name)?;
        let shared = self.coerce(shared, &ty)?;
        let cell = self.field_cell(&inner, owner, name);
        Ok(E::atom(format!("{{ let {o} = {}; match {cell}.peek() {{ Some(v) => v, None => {} }} }}", obj.own(), typed(&shared)), ty))
    }

    /// Every class whose definition of the attribute an object of `c` may see
    fn attr_holders(&self, c: usize, name: &str) -> Vec<usize> {
        let mut out: Vec<usize> = std::iter::once(c).chain(self.family(c)).filter_map(|d| self.attr_owner(d, name)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The class attribute as an object sees it: a subclass may have its own
    fn class_value(&mut self, obj: &E, c: usize, name: &str) -> R<E> {
        let offset = 0;
        let own = self.class_slot(c, name);
        let others: Vec<(usize, String)> = self.family(c).into_iter().filter_map(|d| Some((d, self.class_slot(d, name)?))).filter(|(_, o)| Some(o) != own.as_ref()).collect();
        if others.is_empty() {
            return self.class_attribute(c, name, offset);
        }
        let ty = self.attr_holders(c, name).into_iter().fold(Ty::Unknown, |ty, h| {
            let next = self.fact(&(Slot::Attr, h, name.to_string()));
            self.t.join(&ty, &next)
        });
        let mut arms: Vec<(String, Vec<usize>)> = Vec::new();
        for (class, slot) in others {
            match arms.iter_mut().find(|(h, _)| *h == slot) {
                Some((_, classes)) => classes.push(class),
                None => arms.push((slot, vec![class])),
            }
        }
        let mut code = format!("match {}.class_id() {{ ", obj.head());
        for (_, classes) in arms {
            let made = self.class_attribute(classes[0], name, offset)?;
            let made = self.coerce(made, &ty)?;
            let ids: Vec<String> = classes.iter().map(usize::to_string).collect();
            code.push_str(&format!("{} => {}, ", ids.join(" | "), typed(&made)));
        }
        let other = match own {
            Some(_) => {
                let made = self.class_attribute(c, name, offset)?;
                typed(&self.coerce(made, &ty)?)
            }
            // only subclasses have it
            None => {
                let text = format!("'{}' object has no attribute '{name}'", self.class(c).name);
                self.throw(&format!("py::Exc::new(\"AttributeError\", {text:?})"))
            }
        };
        code.push_str(&format!("_ => {other} }}"));
        Ok(E::atom(code, ty))
    }

    fn attribute(&mut self, e: X, a: &'static ast::ExprAttribute, want: &Ty) -> R<E> {
        if let Expr::Call(c) = &*a.value {
            if name_of(&c.func) == Some("super") {
                return self.super_attribute(c, a.attr.as_str(), at(e));
            }
        }
        let name = a.attr.as_str();
        if let Some(class) = self.written_class(e) {
            return Ok(E::atom("()", Ty::Type(class)));
        }
        if let Some(path) = self.path(e) {
            if let Some(what) = super::net::not_offered(&path) {
                return self.no(at(e), what);
            }
            return match self.library_value(&path) {
                Some(made) => made,
                None => self.func_value(e, want),
            };
        }
        if name == "__name__" {
            if let Some(made) = self.class_name_of(&a.value)? {
                return Ok(made);
            }
        }
        let obj = self.value(&a.value)?;
        self.attribute_of(obj, name, e, want)
    }

    /// `type(x).__name__` and `x.__class__.__name__`
    fn class_name_of(&mut self, e: X) -> R<Option<E>> {
        let inner = match e {
            Expr::Call(c) if self.path(&c.func).as_deref() == Some("type") && c.args.len() == 1 => &c.args[0],
            Expr::Attribute(a) if a.attr.as_str() == "__class__" => &*a.value,
            _ => return Ok(None),
        };
        let made = self.value(inner)?;
        Ok(Some(E::atom(format!("py::class_name({})", typed_ref(&made)), Ty::Str)))
    }

    pub fn attribute_of(&mut self, obj: E, name: &str, e: X, want: &Ty) -> R<E> {
        let offset = at(e);
        match self.t.see(&obj.ty) {
            Ty::Unknown => Ok(E::unknown()),
            Ty::Opt(inner) => {
                let some = self.up(&format!("py::of_none({}, {name:?})", obj.own()));
                self.attribute_of(E::atom(some, *inner), name, e, want)
            }
            Ty::Type(c) => self.class_attribute(c, name, offset),
            Ty::Class(c) if self.class(c).is_enum && matches!(name, "name" | "value") => {
                let ty = if name == "name" { Ty::Str } else { self.fact(&(Slot::Attr, c, "value".to_string())) };
                Ok(E::atom(format!("{}.{name}()", obj.head()), ty))
            }
            Ty::Class(c) if self.behind_data_type(c, name).is_some() => {
                let kind = self.behind_data_type(c, name).unwrap_or_default();
                self.no(offset, format!("{name} through {}, where {kind} has its own", self.class(c).name))
            }
            Ty::Class(c) => match self.shapes(c, name) {
                // a method value chooses when it is called, as any call does
                Some(groups) if !groups.iter().all(|(s, _)| matches!(s, Shape::Method(_) | Shape::Unbound(_))) => {
                    // a read that would be a method on some and a value on
                    // others goes on where it is a method, and stops elsewhere
                    let method = |s: &Shape| matches!(s, Shape::Method(_) | Shape::Unbound(_));
                    let mixed = groups.iter().any(|(s, _)| method(s));
                    let others: Vec<usize> = groups.iter().filter(|(s, _)| mixed && !method(s)).flat_map(|(_, classes)| classes.clone()).collect();
                    let groups = groups.into_iter().map(|(_, classes)| classes).collect();
                    self.by_class_of(obj, groups, |gen, one, c| {
                        if others.contains(&c) {
                            let what = format!("{name} of a {} without a call, where other classes have a method", gen.class(c).name);
                            return Ok(E::atom(format!("py::unsupported({what:?})"), Ty::Never));
                        }
                        gen.member_of(one, c, name, e, want)
                    })
                }
                _ => self.member_of(obj, c, name, e, want),
            },
            Ty::Exc if name == "args" => Ok(E::atom(format!("{}.args()", obj.head()), Ty::VTuple(Box::new(Ty::Any)))),
            Ty::Exc if name == "__cause__" => Ok(E::atom(format!("{}.cause()", obj.head()), Ty::Opt(Box::new(Ty::Exc)))),
            Ty::Exc if matches!(name, "__context__" | "__traceback__") => self.no(offset, name),
            Ty::Any | Ty::Exc => {
                self.dyn_attrs.insert(name.to_string());
                let obj = self.coerce(obj, &Ty::Any)?;
                Ok(E::atom(self.up(&format!("py::attr({}, {name:?})", obj.by_ref())), Ty::Any))
            }
            Ty::Ext(path) => self.layer_field(obj, &path, name, offset),
            ty => match self.library_attribute(&obj, &ty, name) {
                Some(made) => Ok(made),
                None => match self.bound_method(&obj, &ty, name, want) {
                    Some(made) => Ok(made),
                    None => self.func_value(e, want),
                },
            },
        }
    }

    /// `write = out.append`: a container's method of one argument, kept with
    /// the object it was taken from
    fn bound_method(&mut self, obj: &E, ty: &Ty, name: &str, want: &Ty) -> Option<E> {
        let (param, ret) = match (ty, name) {
            (Ty::List(t), "append") | (Ty::Set(t), "add") => ((**t).clone(), Ty::None),
            (Ty::Dict(k, v), "get") => ((**k).clone(), Ty::Opt(v.clone())),
            _ => return None,
        };
        // a place that asks for another shape, as `get` with a default or one
        // that uses the value found, is written as a call instead
        if let Ty::Func(params, wanted) = self.t.see(want) {
            let open = matches!(self.t.see(&wanted), Ty::Unknown);
            if params.len() != 1 || !open && self.full(&wanted) != self.full(&ret) {
                return None;
            }
        }
        let kept = self.temp("o");
        let p = self.temp("p");
        let body = match (name, ty) {
            ("get", Ty::Dict(_, v)) => match self.full(v) {
                // None is one of the values an unknown type can hold
                Ty::Any => format!("Ok({kept}.get_or(&{p}, py::Value::None))"),
                Ty::Opt(_) => format!("Ok({kept}.get(&{p}).flatten())"),
                _ => format!("Ok({kept}.get(&{p}))"),
            },
            _ => format!("{{ {kept}.{name}({p}); Ok(()) }}"),
        };
        let taken = self.rust(&param);
        let made = Ty::Func(vec![param], Box::new(ret));
        let shape = self.rust(&made);
        let code = format!("{{ let {kept} = {}; std::rc::Rc::new(move |{p}: {taken}| {body}) as {shape} }}", obj.clone().own());
        Some(E::atom(code, made))
    }

    /// `obj.name` on objects of one class
    pub fn member_of(&mut self, obj: E, c: usize, name: &str, e: X, want: &Ty) -> R<E> {
                let offset = at(e);
                let shape = self.member_shape(c, name);
                // What only a subclass has is still found on the object
                if self.method(c, name).is_none() && self.field(c, name).is_none() && self.attr_owner(c, name).is_none() {
                    if self.family(c).into_iter().any(|d| self.fields.contains_key(&(d, name.to_string()))) {
                        self.declare_field(c, name);
                    } else if self.attr_holders(c, name).is_empty() {
                        self.stub_method(c, name);
                    }
                }
                if let Some(id) = self.method(c, name).filter(|_| !matches!(shape, Shape::Value | Shape::Hidden(_))) {
                    if self.m.funcs[id].kind == FnKind::Property {
                        return self.call_method(obj, c, name, id, Vec::new(), offset);
                    }
                    return self.func_value(e, want);
                }
                if let Some(owner) = self.field(c, name) {
                    // unset, Python would give the method
                    if matches!(shape, Shape::Hidden(_)) && self.late.contains(&(owner, name.to_string())) {
                        let ty = self.fact(&(Slot::Field, owner, name.to_string()));
                        let cell = self.field_cell(&obj, owner, name);
                        let what = format!("reading {name} before it is set, where Python gives the method");
                        return Ok(E::atom(format!("match {cell}.peek() {{ Some(v) => v, None => py::unsupported({what:?}) }}"), ty));
                    }
                    return self.read_field(&obj, owner, name);
                }
                if !self.attr_holders(c, name).is_empty() {
                    return self.class_value(&obj, c, name);
                }
                if let Some(made) = self.inherited_attribute(&obj, c, name) {
                    return Ok(made);
                }
                if name == "args" && self.class(c).exc_base.is_some() {
                    return Ok(E::atom(format!("{}.exc_args().get()", obj.head()), Ty::VTuple(Box::new(Ty::Any))));
                }
                self.no(offset, format!("the attribute {name} of {}", self.class(c).name))
    }

    pub(super) fn class_attribute(&mut self, c: usize, name: &str, offset: u32) -> R<E> {
        let class = self.class(c);
        if class.is_enum && class.attrs.iter().any(|(n, _, _)| n == name) {
            return Ok(E::atom(format!("{}::{}", ident(&class.name), ident(name)), Ty::Class(c)));
        }
        if name == "__name__" {
            return Ok(E::text(&class.name.clone()));
        }
        if class.is_enum && name == "__members__" {
            let code = format!("py::Dict::collect({}::members().into_iter().map(|(name, m)| (py::s(name), m)))", ident(&class.name));
            return Ok(E::atom(code, dict(Ty::Str, Ty::Class(c))));
        }
        let Some(owner) = self.attr_owner(c, name) else {
            return self.no(offset, format!("the class attribute {name}"));
        };
        let ty = self.fact(&(Slot::Attr, owner, name.to_string()));
        let slot = self.class_slot(c, name).unwrap_or_default();
        let code = self.up(&slot);
        Ok(E::atom(code, ty))
    }
    pub fn attr_static(&self, owner: usize, name: &str) -> String {
        format!("A_{}_{name}", self.class(owner).name)
    }

    // -------------------------------------------------------- indexing ----

    pub(super) fn bound(&mut self, e: Option<X>) -> R<String> {
        match e {
            None => Ok("None".to_string()),
            Some(e) => Ok(self.as_type(e, &Ty::Opt(Box::new(Ty::Int)))?.own()),
        }
    }

    fn subscript(&mut self, s: &'static ast::ExprSubscript) -> R<E> {
        let obj = self.value(&s.value)?;
        let obj = self.unopt(obj);
        self.index(obj, &s.slice)
    }

    pub fn index(&mut self, obj: E, slice: X) -> R<E> {
        let offset = at(slice);
        let parts = self.t.see(&obj.ty) == Ty::Native("url parts");
        let obj = if parts || matches!(slice, Expr::Slice(_)) { self.as_sequence(obj) } else { obj };
        let seen = self.t.see(&obj.ty);
        if let Expr::Slice(s) = slice {
            return self.slice(obj, seen, s, offset);
        }
        match &seen {
            Ty::Unknown => Ok(E::unknown()),
            Ty::List(t) | Ty::Deque(t) | Ty::VTuple(t) => {
                let i = self.as_type(slice, &Ty::Int)?;
                Ok(E::atom(self.up(&format!("{}.at({})", obj.head(), i.own())), self.t.see(t)))
            }
            Ty::Str => {
                let i = self.as_type(slice, &Ty::Int)?;
                Ok(E::atom(self.up(&format!("{}.at({})", obj.head(), i.own())), Ty::Str))
            }
            Ty::Native("web headers") => {
                let name = self.as_type(slice, &Ty::Str)?;
                Ok(E::atom(format!("{}.get({})", obj.head(), name.by_ref()), opt(Ty::Str)))
            }
            Ty::Native("path parents") => {
                let i = self.as_type(slice, &Ty::Int)?;
                Ok(E::atom(self.up(&format!("{}.at({})", obj.head(), i.own())), Ty::Native("path")))
            }
            Ty::Bytes | Ty::Native("bytearray") => {
                let i = self.as_type(slice, &Ty::Int)?;
                Ok(E::atom(self.up(&format!("{}.at({})", obj.head(), i.own())), Ty::Int))
            }
            Ty::Dict(k, v) => {
                let key = self.expr(slice, k)?;
                let key = self.lookup_key(key, k)?;
                Ok(E::atom(self.up(&format!("{}.at({})", obj.head(), typed_ref(&key))), self.t.see(v)))
            }
            Ty::Tuple(items) => {
                let constant = self.value(slice)?;
                match constant.code.parse::<i64>().ok() {
                    Some(i) => {
                        let i = if i < 0 { i + items.len() as i64 } else { i };
                        let Some(ty) = items.get(i as usize) else { return self.no(offset, "an index outside this tuple") };
                        Ok(E::place(format!("{}.{i}", obj.head()), ty.clone()))
                    }
                    None => {
                        let one = items.iter().fold(Ty::Unknown, |t, x| self.t.join(&t, x));
                        let whole = self.coerce(obj, &Ty::VTuple(Box::new(one.clone())))?;
                        let i = self.coerce(constant, &Ty::Int)?;
                        Ok(E::atom(self.up(&format!("{}.at({})", whole.head(), i.own())), one))
                    }
                }
            }
            Ty::Any => {
                let i = self.as_type(slice, &Ty::Any)?;
                Ok(E::atom(self.up(&format!("{}.at({})", obj.head(), i.by_ref())), Ty::Any))
            }
            Ty::Type(c) if self.class(*c).is_enum => {
                let name = self.as_type(slice, &Ty::Str)?;
                let code = format!("{}::by_name({})", ident(&self.class(*c).name), name.by_ref());
                Ok(E::atom(self.up(&code), Ty::Class(*c)))
            }
            Ty::Class(c) if self.method(*c, "__getitem__").is_some() => {
                let id = self.method(*c, "__getitem__").unwrap_or(0);
                let i = self.value(slice)?;
                self.call_method(obj, *c, "__getitem__", id, vec![call::Arg::done(i)], offset)
            }
            Ty::Class(c) if self.class(*c).builtin_base.is_some() => {
                let base = self.class(*c).builtin_base.clone().unwrap_or_default();
                match base.as_str() {
                    "dict" => {
                        let k = self.as_type(slice, &Ty::Any)?;
                        Ok(E::atom(self.up(&format!("{}.__inner().at({})", obj.head(), k.by_ref())), Ty::Any))
                    }
                    "list" => {
                        let i = self.as_type(slice, &Ty::Int)?;
                        Ok(E::atom(self.up(&format!("{}.__inner().at({})", obj.head(), i.own())), Ty::Any))
                    }
                    "str" => {
                        let i = self.as_type(slice, &Ty::Int)?;
                        Ok(E::atom(self.up(&format!("{}.__inner().get().at({})", obj.head(), i.own())), Ty::Str))
                    }
                    _ => self.no(offset, format!("indexing {}", self.class(*c).name)),
                }
            }
            Ty::Native("match") => {
                let group = self.as_type(slice, &Ty::Any)?;
                Ok(E::atom(self.up(&format!("{}.group({})", obj.head(), group.by_ref())), opt(Ty::Str)))
            }
            Ty::Ext(path) => {
                let i = self.value(slice)?;
                self.layer_index(obj, path.to_string(), i, offset)
            }
            other => self.no(offset, format!("indexing {}", self.show(other))),
        }
    }

    /// Looking a key up does not change the type of the keys
    pub fn lookup_key(&mut self, key: E, k: &Ty) -> R<E> {
        let known = self.full(k);
        if known == Ty::Unknown {
            return Ok(key);
        }
        let key = if matches!(known, Ty::Str | Ty::Int) { self.as_plain(key) } else { key };
        self.coerce(key, &known)
    }

    fn slice(&mut self, obj: E, seen: Ty, s: &'static ast::ExprSlice, offset: u32) -> R<E> {
        if let Ty::Tuple(items) = &seen {
            let number = |e: &Option<Box<Expr>>| match e.as_deref() {
                None => Some(None),
                Some(Expr::Constant(c)) => match &c.value {
                    Constant::Int(i) => i.to_string().parse::<usize>().ok().map(Some),
                    _ => None,
                },
                _ => None,
            };
            if let (Some(a), Some(b), None) = (number(&s.lower), number(&s.upper), &s.step) {
                let (a, b) = (a.unwrap_or(0).min(items.len()), b.unwrap_or(items.len()).min(items.len()));
                let v = self.temp("v");
                let parts: Vec<String> = (a..b.max(a)).map(|i| format!("{v}.{i}.clone(),")).collect();
                let ty = Ty::Tuple(items[a..b.max(a)].to_vec());
                return Ok(E::atom(format!("{{ let {v} = {}; ({}) }}", obj.own(), parts.join(" ")), ty));
            }
            let one = items.iter().fold(Ty::Unknown, |t, x| self.t.join(&t, x));
            let ty = Ty::VTuple(Box::new(one));
            let whole = self.coerce(obj, &ty)?;
            return self.slice(whole, ty, s, offset);
        }
        if seen == Ty::Unknown {
            return Ok(E::unknown());
        }
        if let Ty::Class(cid) = seen {
            if let Some(base) = self.class(cid).builtin_base.clone() {
                if matches!(base.as_str(), "str" | "list") {
                    let (a, b, c) = (self.bound(s.lower.as_deref())?, self.bound(s.upper.as_deref())?, self.bound(s.step.as_deref())?);
                    return match base.as_str() {
                        "str" => Ok(E::atom(self.up(&format!("{}.__inner().get().slice({a}, {b}, {c})", obj.head())), Ty::Str)),
                        _ => Ok(E::atom(self.up(&format!("{}.__inner().slice({a}, {b}, {c})", obj.head())), list(Ty::Any))),
                    };
                }
            }
        }
        if !matches!(seen, Ty::List(_) | Ty::Str | Ty::Bytes | Ty::VTuple(_) | Ty::Any) {
            return self.no(offset, format!("a slice of {}", self.show(&seen)));
        }
        let (a, b, c) = (self.bound(s.lower.as_deref())?, self.bound(s.upper.as_deref())?, self.bound(s.step.as_deref())?);
        Ok(E::atom(self.up(&format!("{}.slice({a}, {b}, {c})", obj.head())), self.t.fresh(&seen)))
    }

    // -------------------------------------------------------- displays ----

    /// The type parts a container literal should use
    fn part_types(&mut self, e: X, want: &Ty, n: usize) -> Vec<Ty> {
        let site = e as *const Expr as usize;
        let parts = match self.t.see(want) {
            Ty::Opt(inner) => self.t.see(&inner),
            other => other,
        };
        let fits = match (&parts, e) {
            (Ty::List(_), Expr::List(_) | Expr::ListComp(_)) | (Ty::Set(_), Expr::Set(_) | Expr::SetComp(_)) => true,
            (Ty::Dict(..), Expr::Dict(_) | Expr::DictComp(_)) => true,
            _ => false,
        };
        if fits {
            return parts.children().into_iter().cloned().collect();
        }
        let made: Vec<Ty> = (0..n).map(|i| self.t.site(site, i)).collect();
        if parts == Ty::Any {
            made.iter().for_each(|t| drop(self.t.merge(t, &Ty::Any)));
        }
        made
    }

    /// Store a value as an element: teaches the element type and converts
    pub fn put(&mut self, e: X, slot: &Ty) -> R<E> {
        let hint = self.t.see(slot);
        let made = self.expr(e, &hint)?;
        self.put_made(made, slot)
    }
    pub fn put_made(&mut self, made: E, slot: &Ty) -> R<E> {
        if matches!(slot, Ty::Var(_)) {
            self.t.merge(slot, &made.ty);
        }
        self.coerce(made, slot)
    }

    /// Elements one after another, some of them `*spread`
    pub fn sequence(&mut self, elts: &'static [Expr], slot: &Ty) -> R<String> {
        if !elts.iter().any(|e| matches!(e, Expr::Starred(_))) {
            let parts = elts.iter().map(|e| Ok(typed(&self.put(e, slot)?))).collect::<R<Vec<String>>>()?;
            return Ok(format!("vec![{}]", parts.join(", ")));
        }
        let out = self.temp("out");
        let mut code = String::new();
        for e in elts {
            if let Expr::Starred(s) = e {
                let items = self.iter_as(&s.value, slot)?;
                code.push_str(&format!("{out}.extend({items}); "));
            } else {
                code.push_str(&format!("{out}.push({}); ", self.put(e, slot)?.own()));
            }
        }
        Ok(format!("{{ let mut {out} = Vec::<{}>::new(); {code}{out} }}", self.rust(slot)))
    }

    fn list(&mut self, e: X, elts: &'static [Expr], want: &Ty) -> R<E> {
        let part = self.part_types(e, want, 1).remove(0);
        let items = self.sequence(elts, &part)?;
        let items = if elts.is_empty() { format!("Vec::<{}>::new()", self.rust(&part)) } else { items };
        Ok(E::atom(format!("py::List::new({items})"), list(part)))
    }
    fn set(&mut self, e: X, elts: &'static [Expr], want: &Ty) -> R<E> {
        let part = self.part_types(e, want, 1).remove(0);
        let items = self.sequence(elts, &part)?;
        let made = if self.may_lack_hash(&part) { self.gathered("Set", &format!("{items}.into_iter()"), &part) } else { format!("py::Set::new({items})") };
        Ok(E::atom(made, Ty::Set(Box::new(part))))
    }

    pub fn tuple(&mut self, elts: &'static [Expr], want: &Ty) -> R<E> {
        let seen = match self.t.see(want) {
            Ty::Opt(inner) => self.t.see(&inner),
            other => other,
        };
        if elts.is_empty() {
            let part = match &seen {
                Ty::VTuple(part) => (**part).clone(),
                _ => self.t.site(elts.as_ptr() as usize, 11),
            };
            return Ok(E::atom(format!("py::Tup::new(Vec::<{}>::new())", self.rust(&part)), Ty::VTuple(Box::new(part))));
        }
        // the support code writes out tuples of up to 12 parts
        if elts.len() > 12 || elts.iter().any(|e| matches!(e, Expr::Starred(_))) || matches!(seen, Ty::VTuple(_)) {
            let part = match &seen {
                Ty::VTuple(t) => (**t).clone(),
                _ => self.t.site(elts.as_ptr() as usize, 7),
            };
            // the place it goes to may turn out to hold more than is known by
            // now: then it is told what this one has
            if !matches!(part, Ty::Var(_)) && elts.len() <= 12 && !elts.iter().any(|e| matches!(e, Expr::Starred(_))) {
                let made = elts.iter().map(|e| self.expr(e, &part)).collect::<R<Vec<E>>>()?;
                let other = |e: &E| match self.full(&e.ty) {
                    Ty::Any => self.full(&part) != Ty::Any,
                    Ty::Unknown => false,
                    ty => !self.fits(&ty, &part),
                };
                if made.iter().any(other) {
                    return Ok(self.make_tuple(&made));
                }
                let parts = made.into_iter().map(|e| Ok(typed(&self.coerce(e, &part)?))).collect::<R<Vec<String>>>()?;
                return Ok(E::atom(format!("py::Tup::new(vec![{}])", parts.join(", ")), Ty::VTuple(Box::new(part))));
            }
            let items = self.sequence(elts, &part)?;
            return Ok(E::atom(format!("py::Tup::new({items})"), Ty::VTuple(Box::new(part))));
        }
        let hints = match &seen {
            Ty::Tuple(items) if items.len() == elts.len() => items.clone(),
            _ => vec![Ty::Unknown; elts.len()],
        };
        let made = elts.iter().zip(&hints).map(|(e, h)| self.expr(e, h)).collect::<R<Vec<E>>>()?;
        Ok(self.make_tuple(&made))
    }
    pub fn make_tuple(&self, items: &[E]) -> E {
        let codes: Vec<String> = items.iter().map(typed).collect();
        let comma = if items.len() == 1 { "," } else { "" };
        E::atom(format!("({}{comma})", codes.join(", ")), Ty::Tuple(items.iter().map(|e| e.ty.clone()).collect()))
    }

    fn dict(&mut self, e: X, d: &'static ast::ExprDict, want: &Ty) -> R<E> {
        let parts = self.part_types(e, want, 2);
        let ty = dict(parts[0].clone(), parts[1].clone());
        let spread = d.keys.iter().any(Option::is_none);
        let mut code = Vec::new();
        let out = self.temp("d");
        for (k, v) in d.keys.iter().zip(&d.values) {
            match k {
                Some(k) => {
                    let (k, v) = (self.put(k, &parts[0])?, self.put(v, &parts[1])?);
                    let k = self.as_key(k, &parts[0]);
                    let (k, v) = (typed(&k), typed(&v));
                    code.push(if spread { format!("{out}.put({k}, {v});") } else { format!("({k}, {v})") });
                }
                None => {
                    let mut other = match self.environ_read(v) {
                        Some(all) => all,
                        None => self.expr(v, &ty)?,
                    };
                    if self.t.may_count(&other.ty) {
                        other = E::atom(format!("py::Dict::collect({}.items())", other.head()), self.t.plain(&other.ty));
                    }
                    let other = self.spread_row(other);
                    let other = self.coerce(other, &ty).map_err(|err| if err.offset == 0 { Unsupported { offset: at(v), ..err } } else { err })?;
                    code.push(format!("{out}.update({}.items());", other.head()));
                }
            }
        }
        let names = format!("py::Dict::<{}, {}>", self.rust(&parts[0]), self.rust(&parts[1]));
        Ok(E::atom(
            if spread {
                format!("{{ let {out} = {names}::new(vec![]); {} {out} }}", code.join(" "))
            } else {
                format!("{names}::new(vec![{}])", code.join(", "))
            },
            ty,
        ))
    }

    // -------------------------------------------------- comprehensions ----

    /// Name the parts of a loop item; gives a Rust pattern and code to run first
    pub fn bind(&mut self, target: X, ty: &Ty, layer: &mut HashMap<String, (String, Ty)>) -> R<(String, String)> {
        let ty = self.t.see(ty);
        match (target, &ty) {
            (Expr::Name(n), _) => {
                if n.id.as_str() == "_" {
                    return Ok(("_".to_string(), String::new()));
                }
                let code = self.local_name(n.id.as_str());
                layer.insert(n.id.to_string(), (code.clone(), ty));
                Ok((code, String::new()))
            }
            (Expr::Tuple(ast::ExprTuple { elts, .. }) | Expr::List(ast::ExprList { elts, .. }), _) => {
                let starred = elts.iter().any(|e| matches!(e, Expr::Starred(_)));
                match &ty {
                    Ty::Tuple(items) if items.len() == elts.len() && !starred => {
                        let (mut names, mut first) = (Vec::new(), String::new());
                        for (e, t) in elts.iter().zip(items) {
                            let (name, code) = self.bind(e, t, layer)?;
                            names.push(name);
                            first.push_str(&code);
                        }
                        let comma = if elts.len() == 1 { "," } else { "" };
                        Ok((format!("({}{comma})", names.join(", ")), first))
                    }
                    _ if starred => self.no(at(target), "a * in this place"),
                    _ => {
                        let v = self.temp("v");
                        let (items, one) = self.unpack_from(E::atom(v.clone(), ty.clone()), at(target))?;
                        let it = self.temp("it");
                        let unpack = self.up(&format!("py::unpack({items}, {})", elts.len()));
                        let mut first = format!("let mut {it} = {unpack}; ");
                        for e in elts {
                            let (name, code) = self.bind(e, &one, layer)?;
                            first.push_str(&format!("let {name} = {it}.next().unwrap(); {code}"));
                        }
                        Ok((v, first))
                    }
                }
            }
            _ => self.no(at(target), "this loop target"),
        }
    }

    /// The loops of a comprehension around `inner`
    pub fn loops(&mut self, gens: &'static [ast::Comprehension], label: &str, inner: &mut dyn FnMut(&mut Gen) -> R<String>) -> R<String> {
        let Some((g, rest)) = gens.split_first() else { return inner(self) };
        self.header = true;
        let (items, ty) = self.iter(&g.iter)?;
        self.loops_over(g, rest, items, ty, label, inner)
    }
    /// The loops, the source of the first one already written
    fn loops_over(&mut self, g: &'static ast::Comprehension, rest: &'static [ast::Comprehension], items: String, ty: Ty, label: &str, inner: &mut dyn FnMut(&mut Gen) -> R<String>) -> R<String> {
        let mut layer = HashMap::new();
        let (pattern, first) = self.bind(&g.target, &ty, &mut layer)?;
        let mark = self.cx.narrow.len();
        self.forget(&layer.keys().cloned().collect::<Vec<_>>());
        self.cx.layers.push(layer);
        let body = self.comp_body(&g.ifs, rest, inner);
        self.cx.layers.pop();
        self.cx.narrow.truncate(mark);
        let label = if label.is_empty() { String::new() } else { format!("'{label}: ") };
        Ok(format!("{label}for {pattern} in {items} {{ {first}{} }}{}", body?, self.check_generator()))
    }
    /// Written after a loop: raise what stopped a generator, or the walk over
    /// a dict or set, inside it
    pub fn check_generator(&self) -> String {
        if self.generators || self.walks {
            format!("\n{};", self.up("py::pending()"))
        } else {
            String::new()
        }
    }
    fn comp_body(&mut self, ifs: &'static [Expr], rest: &'static [ast::Comprehension], inner: &mut dyn FnMut(&mut Gen) -> R<String>) -> R<String> {
        let mut tests = Vec::new();
        for test in ifs {
            tests.push(self.cond(test)?);
            let (yes, _) = self.learn(test)?;
            self.cx.narrow.extend(yes);
        }
        let body = self.loops(rest, "", inner)?;
        Ok(tests.into_iter().rev().fold(body, |body, test| format!("if {test} {{ {body} }}")))
    }

    /// An iterator run only as far as it is asked. `body` says what type the
    /// values are. For a generator it writes code that gives each value to
    /// `out`; otherwise code that returns the next value each time it runs.
    pub fn lazy(&mut self, generator: bool, setup: String, names: &[String], body: impl FnOnce(&mut Gen, &str) -> R<(String, Ty)>) -> R<E> {
        self.generators = true;
        let out = self.temp("out");
        let ready = self.cx.assigned.clone();
        let made = self.capture(names, |g| g.in_closure(|g| body(g, &out)));
        self.cx.assigned = ready;
        let ((body, item), clones) = made?;
        let ty = self.rust(&item);
        let run = if generator {
            format!("py::Iter::generator(move |{out}: py::Yield<{ty}>| async move {{ {body}\nOk(()) }})")
        } else {
            format!("py::Iter::from_fn(move || -> py::Res<Option<{ty}>> {{ {body}\nOk(None) }})")
        };
        let code = format!("{{ {setup}{clones}{run} }}");
        Ok(E::atom(code, Ty::Iter(Box::new(item))))
    }

    fn lazy_genexp(&mut self, e: X, want: &Ty) -> R<E> {
        let Some((elts, gens)) = comprehension(e) else { return self.no(at(e), "this comprehension") };
        let Some((first, rest)) = gens.split_first() else { return self.no(at(e), "this comprehension") };
        let item = self.part_types(e, want, 1)[0].clone();
        // the first source is worked out at once, as Python does
        let src = self.temp("src");
        self.header = true;
        let (items, ty) = self.iter(&first.iter)?;
        let setup = format!("let {src} = {items}; ");
        self.lazy(true, setup, &crate::model::names_in(e), |g, out| {
            let body = g.loops_over(first, rest, src, ty, "", &mut |g| {
                let made = g.put(elts[0], &item)?;
                let give = g.up(&format!("{out}.give({}).await", typed(&made)));
                Ok(format!("{give};"))
            })?;
            Ok((body, item.clone()))
        })
    }

    /// Whether a value kept from this expression would read one of the names
    /// only when it runs
    fn reads_later(&mut self, e: X, names: &[String]) -> bool {
        let reads = |x: X| crate::model::names_in(x).iter().any(|n| names.contains(n));
        match e {
            Expr::Lambda(l) => {
                let own: Vec<String> = crate::model::params(&l.args).iter().map(|p| p.name.clone()).collect();
                crate::model::names_in(&l.body).iter().any(|n| names.contains(n) && !own.contains(n))
            }
            // the first source is read at once
            Expr::GeneratorExp(x) => {
                reads(&x.elt) || x.generators.iter().enumerate().any(|(i, g)| (i > 0 && reads(&g.iter)) || g.ifs.iter().any(|t| reads(t)))
            }
            Expr::Call(c) if matches!(name_of(&c.func), Some("map" | "filter")) => c.args.first().is_some_and(|f| self.reads_later(f, names)),
            Expr::Tuple(t) => t.elts.iter().any(|x| self.reads_later(x, names)),
            Expr::List(t) => t.elts.iter().any(|x| self.reads_later(x, names)),
            _ => false,
        }
    }

    fn comp_value(&mut self, e: X, want: &Ty) -> R<E> {
        let drained = std::mem::take(&mut self.drain);
        if matches!(e, Expr::GeneratorExp(_)) && !drained {
            return self.lazy_genexp(e, want);
        }
        let Some((elts, gens)) = comprehension(e) else { return self.no(at(e), "this comprehension") };
        // Python looks the variable up when the function runs, not when it is made
        let targets: Vec<String> = gens.iter().flat_map(|g| target_names(&g.target)).collect();
        if elts.iter().any(|x| self.reads_later(x, &targets)) {
            return self.no(at(e), "a function or generator kept from a comprehension that uses its variable");
        }
        let parts = self.part_types(e, want, elts.len());
        let out = self.temp("out");
        let ready = self.cx.assigned.clone();
        let body = self.loops(gens, "", &mut |g| {
            let keyed = matches!(e, Expr::SetComp(_) | Expr::DictComp(_));
            let mut made = Vec::new();
            for (i, (e, t)) in elts.iter().zip(&parts).enumerate() {
                let part = g.put(e, t)?;
                made.push(typed(&if keyed && i == 0 { g.as_key(part, t) } else { part }));
            }
            Ok(if made.len() == 2 { format!("{out}.push(({}, {}));", made[0], made[1]) } else { format!("{out}.push({});", made[0]) })
        });
        self.cx.assigned = ready;
        let body = body?;
        let item: Vec<String> = parts.iter().map(|t| self.rust(t)).collect();
        let item = if item.len() == 2 { format!("({}, {})", item[0], item[1]) } else { item[0].clone() };
        let (make, ty) = match e {
            Expr::SetComp(_) => ("py::Set::new", Ty::Set(Box::new(parts[0].clone()))),
            Expr::DictComp(_) => ("py::Dict::new", dict(parts[0].clone(), parts[1].clone())),
            Expr::GeneratorExp(_) => ("py::Iter::new", Ty::Iter(Box::new(parts[0].clone()))),
            _ => ("py::List::new", list(parts[0].clone())),
        };
        let tail = if matches!(e, Expr::GeneratorExp(_)) { ".into_iter()" } else { "" };
        Ok(E::atom(format!("{{ let mut {out} = Vec::<{item}>::new(); {body} {make}({out}{tail}) }}"), ty))
    }

    // ------------------------------------------------------- f-strings ----

    /// The pieces for a Rust `format!`
    fn fstring_parts(&mut self, values: &'static [Expr], pattern: &mut String, args: &mut Vec<String>) -> R<()> {
        for v in values {
            match v {
                Expr::Constant(_) => pattern.push_str(&text(v).unwrap_or("").replace('{', "{{").replace('}', "}}")),
                Expr::FormattedValue(f) => {
                    pattern.push_str("{}");
                    args.push(self.formatted(f)?);
                }
                other => {
                    pattern.push_str("{}");
                    args.push(self.value(other)?.own());
                }
            }
        }
        Ok(())
    }

    fn formatted(&mut self, f: &'static ast::ExprFormattedValue) -> R<String> {
        let mut e = self.value(&f.value)?;
        if matches!(self.t.see(&e.ty), Ty::Type(_)) {
            e = self.class_text(e);
        } else if matches!(f.conversion, ast::ConversionFlag::Repr | ast::ConversionFlag::Ascii) {
            e = E::atom(format!("py::repr({})", typed_ref(&e)), Ty::Str);
        } else if f.conversion == ast::ConversionFlag::Str {
            e = self.to_text(e)?;
        }
        // `f"{x}"` asks a class with `__format__` too
        let formats = matches!(self.full(&e.ty), Ty::Class(c) if self.family(c).into_iter().any(|d| self.method(d, "__format__").is_some()));
        let Some(spec) = f.format_spec.as_deref() else {
            if formats && f.conversion == ast::ConversionFlag::None {
                return Ok(self.up(&format!("py::format({}, \"\")", typed_ref(&e))));
            }
            return self.display(e);
        };
        let Expr::JoinedStr(j) = spec else { return self.no(at(spec), "this format") };
        let (mut pattern, mut args) = (String::new(), Vec::new());
        self.fstring_parts(&j.values, &mut pattern, &mut args)?;
        let spec = if args.is_empty() {
            format!("{:?}", pattern.replace("{{", "{").replace("}}", "}"))
        } else {
            format!("&format!({pattern:?}, {})", args.join(", "))
        };
        Ok(self.up(&format!("py::format({}, {spec})", typed_ref(&e))))
    }

    /// Code that Rust's `{}` shows the way Python would
    pub fn display(&mut self, e: E) -> R<String> {
        if let Some(text) = &e.lit {
            return Ok(format!("{text:?}"));
        }
        Ok(match self.full(&e.ty) {
            Ty::Str | Ty::Int if e.kind != Kind::Low || self.full(&e.ty) == Ty::Int => e.code,
            _ => self.to_text(e)?.code,
        })
    }

    /// A class is known while converting, so its text is too
    pub fn class_text(&mut self, e: E) -> E {
        let Ty::Type(c) = self.t.see(&e.ty) else { return e };
        let text = E::text(&format!("<class '__main__.{}'>", self.class(c).qual));
        match e.code.as_str() {
            "()" => text,
            _ => E::atom(format!("{{ let _ = {}; {} }}", e.code, text.code), Ty::Str),
        }
    }

    /// `str(x)`
    pub fn to_text(&mut self, e: E) -> R<E> {
        if matches!(self.t.see(&e.ty), Ty::Type(_)) {
            return Ok(self.class_text(e));
        }
        Ok(match self.full(&e.ty) {
            Ty::Str => e,
            Ty::None if e.code == "()" => E::text("None"),
            Ty::Class(c) if self.method(c, "__str__").is_some() => {
                let id = self.method(c, "__str__").unwrap_or(0);
                return self.call_method(e, c, "__str__", id, Vec::new(), 0);
            }
            _ => E::atom(format!("py::str({})", typed_ref(&e)), Ty::Str),
        })
    }

    fn fstring(&mut self, j: &'static ast::ExprJoinedStr) -> R<E> {
        let (mut pattern, mut args) = (String::new(), Vec::new());
        self.fstring_parts(&j.values, &mut pattern, &mut args)?;
        if args.is_empty() {
            return Ok(E::text(&pattern.replace("{{", "{").replace("}}", "}")));
        }
        Ok(E::atom(format!("py::Str::from(format!({pattern:?}, {}))", args.join(", ")), Ty::Str))
    }
}

/// The opposite of a test
pub fn negate(code: &str) -> String {
    match code {
        "true" => return "false".to_string(),
        "false" => return "true".to_string(),
        _ => {}
    }
    if let Some(rest) = code.strip_prefix('!') {
        if !rest.contains(' ') || (rest.starts_with('(') && closes_at_end(rest)) {
            return rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')).filter(|_| closes_at_end(rest)).unwrap_or(rest).to_string();
        }
    }
    if code.contains(' ') || code.contains('!') { format!("!({code})") } else { format!("!{code}") }
}
fn closes_at_end(code: &str) -> bool {
    let mut depth = 0;
    for (i, c) in code.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return code.starts_with('(') && i + 1 == code.len();
        }
    }
    false
}

/// The names a loop target gives values to
fn target_names(e: &Expr) -> Vec<String> {
    match e {
        Expr::Name(n) => vec![n.id.to_string()],
        Expr::Tuple(t) => t.elts.iter().flat_map(target_names).collect(),
        Expr::List(t) => t.elts.iter().flat_map(target_names).collect(),
        Expr::Starred(s) => target_names(&s.value),
        _ => Vec::new(),
    }
}
