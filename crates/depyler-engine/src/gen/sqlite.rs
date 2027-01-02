//! Python's `sqlite3`: which calls `runtime/sqlite.rs` answers
use super::builtins::Given;
use super::*;
use rustpython_parser::ast::{Constant, Expr};

pub(super) const CONNECTION: Ty = Ty::Native("sqlite connection");
pub(super) const CURSOR: Ty = Ty::Native("sqlite cursor");

fn is_literal(e: X, wanted: &Constant) -> bool {
    matches!(e, Expr::Constant(c) if c.value == *wanted)
}

impl Gen {
    pub(super) fn sqlite(&mut self, path: &str, g: &Given) -> R<Option<E>> {
        if path != "sqlite3.connect" {
            return Ok(None);
        }
        let names = ["database", "timeout", "detect_types", "isolation_level", "check_same_thread", "factory", "cached_statements", "uri"];
        let slots = self.slots(g, path, &names, names.len())?;
        let nothing = Constant::Int(0.into());
        if slots[2].is_some_and(|a| !a.written().is_some_and(|e| is_literal(e, &nothing))) || slots[5].is_some() || slots[6].is_some() {
            return self.no(g.offset, "sqlite3.connect() with detect_types, factory or cached_statements");
        }
        if self.m.classes.iter().any(|c| c.methods.iter().any(|(name, _)| name == "__conform__")) {
            return self.no(g.offset, "sqlite3 with a class that has __conform__");
        }
        let name = self.file_name(self.required(slots[0], g.offset)?)?;
        let mut kinds = Vec::new();
        for (slot, ty, default) in [(1, Ty::Float, "5.0"), (3, Ty::Opt(Box::new(Ty::Str)), "Some(py::Str::from(\"\"))"), (4, Ty::Bool, "true"), (7, Ty::Bool, "false")] {
            kinds.push(match slots[slot] {
                Some(a) => self.arg_as(a, &ty)?.own(),
                None => default.to_string(),
            });
        }
        Ok(Some(E::atom(self.up(&format!("py::sqlite::connect({name}, {})", kinds.join(", "))), CONNECTION)))
    }

    /// The methods of a connection and of a cursor
    pub(super) fn sqlite_method(&mut self, obj: &E, name: &str, g: &Given) -> R<Option<E>> {
        // none of them takes a named argument but this
        let many = self.full(&obj.ty) == CURSOR && name == "fetchmany";
        if g.at.iter().any(|a| a.star) || !many && !g.named.is_empty() {
            return Ok(None);
        }
        let head = obj.head();
        let connection = self.full(&obj.ty) == CONNECTION;
        let (code, ty) = match (name, g.at.len()) {
            ("execute", 1 | 2) => {
                let sql = self.statement(name, g)?;
                let params = if g.at.len() == 2 { format!("Some({})", self.read_at(g, 1)?.own()) } else { "None".to_string() };
                (format!("{head}.execute({sql}, {params})"), CURSOR)
            }
            ("executemany", 2) => {
                let sql = self.statement(name, g)?;
                let each = self.arg(g.need(1)?, &Ty::Unknown)?;
                let each = if matches!(self.full(&each.ty), Ty::Iter(_)) { self.coerce(each, &Ty::Any)? } else { self.look(each)? };
                (format!("{head}.executemany({sql}, {})", each.own()), CURSOR)
            }
            ("executescript", 1) => (format!("{head}.executescript({})", self.statement(name, g)?), CURSOR),
            ("cursor", 0) if connection => (format!("{head}.cursor()"), CURSOR),
            ("commit" | "rollback", 0) if connection => (format!("{head}.{name}()"), Ty::None),
            ("close", 0) => (format!("{head}.close()"), Ty::None),
            ("fetchone", 0) if !connection => (format!("{head}.fetchone()"), Ty::Any),
            ("fetchall", 0) if !connection => (format!("{head}.fetchall()"), Ty::List(Box::new(Ty::Any))),
            ("fetchmany", _) if !connection => {
                let slots = self.slots(g, "fetchmany", &["size"], 1)?;
                let size = if slots[0].is_some() { format!("Some({})", self.int_or(slots[0], "")?) } else { "None".to_string() };
                (format!("{head}.fetchmany({size})"), Ty::List(Box::new(Ty::Any)))
            }
            _ => return Ok(None),
        };
        Ok(Some(E::atom(self.up(&code), ty)))
    }

    /// The text of an SQL statement, which Python checks in words of its own
    fn statement(&mut self, name: &str, g: &Given) -> R<String> {
        let made = self.arg(g.need(0)?, &Ty::Str)?;
        if matches!(self.full(&made.ty), Ty::Str | Ty::Unknown) {
            return Ok(self.coerce(made, &Ty::Str)?.by_ref());
        }
        let made = self.coerce(made, &Ty::Any)?;
        Ok(format!("&{}", self.up(&format!("py::sqlite::statement({name:?}, {})", made.by_ref()))))
    }

    /// What `**` or `update` takes its names from, which may be a row
    pub(super) fn spread_row(&self, e: E) -> E {
        if self.t.see(&e.ty) != Ty::Any {
            return e;
        }
        E::atom(format!("py::by_names({})", e.by_ref()), Ty::Any)
    }

    pub(super) fn sqlite_attribute(&mut self, obj: &E, name: &str) -> Option<E> {
        let head = obj.head();
        let (fails, ty) = match (self.full(&obj.ty) == CONNECTION, name) {
            (true, "in_transaction") => (true, Ty::Bool),
            (true, "total_changes") => (true, Ty::Int),
            (true, "isolation_level") => (true, Ty::Opt(Box::new(Ty::Str))),
            (false, "rowcount" | "arraysize") => (false, Ty::Int),
            (false, "description" | "lastrowid") => (false, Ty::Any),
            (false, "connection") => (false, CONNECTION),
            _ => return None,
        };
        let code = format!("{head}.{name}()");
        Some(E::atom(if fails { self.up(&code) } else { code }, ty))
    }

    pub(super) fn set_sqlite(&mut self, obj: &E, name: &str, value: E, offset: u32) -> R<String> {
        let head = obj.head();
        match (self.full(&obj.ty) == CONNECTION, name) {
            (true, "isolation_level") => {
                let level = self.coerce(value, &Ty::Opt(Box::new(Ty::Str)))?;
                Ok(self.up(&format!("{head}.set_isolation_level({})", level.own())) + ";")
            }
            (false, "arraysize") => Ok(format!("{head}.set_arraysize({});", self.coerce(value, &Ty::Int)?.own())),
            _ => self.no(offset, format!("setting {name} of {}", self.show(&obj.ty))),
        }
    }

    /// `db.row_factory = ...`, where what is set is `sqlite3.Row`, `None` or a
    /// function of the program
    pub(super) fn set_row_factory(&mut self, target: X, value: X) -> R<Option<String>> {
        let Expr::Attribute(t) = target else { return Ok(None) };
        if t.attr.as_str() != "row_factory" {
            return Ok(None);
        }
        let mut obj = self.value(&t.value)?;
        if let Ty::Opt(inner) = self.t.see(&obj.ty) {
            obj = E::atom(self.up(&format!("py::of_none({}, \"row_factory\")", obj.own())), *inner);
        }
        match self.full(&obj.ty) {
            Ty::Unknown => return Ok(Some(String::new())),
            ty if ty == CONNECTION || ty == CURSOR => {}
            _ => return Ok(None),
        }
        let made = if self.path(value).as_deref() == Some("sqlite3.Row") {
            "Row".to_string()
        } else if is_literal(value, &Constant::None) {
            "Plain".to_string()
        } else {
            let maker = Ty::Func(vec![CURSOR, Ty::Any], Box::new(Ty::Any));
            format!("Call({})", self.as_type(value, &maker)?.own())
        };
        Ok(Some(format!("{}.set_row_factory(py::sqlite::Factory::{made});", obj.head())))
    }
}
