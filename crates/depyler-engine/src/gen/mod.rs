//! Writes Rust for a program. The same code works out the types: it runs over
//! the program until it learns nothing new, then once more for real.
mod builtins;
mod bytes;
mod call;
mod class;
mod convert;
mod expr;
mod library;
mod layered;
mod module;
mod names;
mod net;
mod narrow;
mod stdlib;
mod stmt;
mod threading;

use crate::model::*;
use crate::types::*;
use rustpython_parser::ast::Expr;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Names storage: take a copy of the handle before keeping it
    Place,
    /// Already a Rust reference
    Ref,
    /// A finished value that needs no parentheses
    Atom,
    /// A finished value that needs parentheses inside other code
    Low,
}

/// A piece of Rust code and the type of value it gives
#[derive(Clone, Debug)]
pub struct E {
    pub code: String,
    pub ty: Ty,
    pub kind: Kind,
    /// The text, when this is a string literal
    pub lit: Option<String>,
}

impl E {
    pub fn new(code: impl Into<String>, ty: Ty, kind: Kind) -> E {
        E { code: code.into(), ty, kind, lit: None }
    }
    pub fn atom(code: impl Into<String>, ty: Ty) -> E {
        E::new(code, ty, Kind::Atom)
    }
    pub fn low(code: impl Into<String>, ty: Ty) -> E {
        E::new(code, ty, Kind::Low)
    }
    pub fn place(code: impl Into<String>, ty: Ty) -> E {
        E::new(code, ty, Kind::Place)
    }
    pub fn unknown() -> E {
        E::atom("()", Ty::Unknown)
    }
    pub fn text(text: &str) -> E {
        E { code: format!("py::s({text:?})"), ty: Ty::Str, kind: Kind::Atom, lit: Some(text.to_string()) }
    }
    /// Code giving a value of its own
    pub fn own(&self) -> String {
        match self.kind {
            Kind::Place if self.ty.is_copy() => self.code.clone(),
            Kind::Place | Kind::Ref => format!("{}.clone()", self.code),
            _ => self.code.clone(),
        }
    }
    pub fn by_ref(&self) -> String {
        match self.kind {
            Kind::Ref => self.code.clone(),
            Kind::Low => format!("&({})", self.code),
            _ => format!("&{}", self.code),
        }
    }
    /// Code that can be followed by `.method()` or an operator
    pub fn head(&self) -> String {
        if self.kind == Kind::Low { format!("({})", self.code) } else { self.code.clone() }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FrameKind {
    Func,
    Try,
    Finally,
    Loop,
}

/// Something that `return`, `break` or an exception may have to pass through
#[derive(Clone, Debug)]
pub struct Frame {
    pub kind: FrameKind,
    pub label: String,
    /// Which of return, break and continue go through a `finally`
    pub used: [bool; 3],
    /// Set when the loop is left by `break`, for its `else` part
    pub flag: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Slot {
    Local,
    Global,
    Return,
    Field,
    Attr,
}
/// A place that holds values of one type: the owner's number and its name
pub type Key = (Slot, usize, String);

pub fn local(func: usize, name: &str) -> Key {
    (Slot::Local, func, name.to_string())
}

/// The function being written
#[derive(Clone, Default)]
pub struct Ctx {
    pub func: usize,
    pub frames: Vec<Frame>,
    /// Names of comprehensions and lambdas: Rust code and type
    pub layers: Vec<HashMap<String, (String, Ty)>>,
    pub narrow: Vec<(String, Ty)>,
    /// Locals that certainly have a value here; `None` when this point is never reached
    pub assigned: Option<HashSet<String>>,
    /// Locals declared right where they first get a value
    pub inline: HashSet<String>,
    /// How to say `self`
    pub me: String,
    pub exc: Vec<String>,
    /// How many `finally` blocks are around the current statement
    pub cleanups: usize,
    /// Start and end of the blocks around the current statement
    pub blocks: Vec<(u32, u32)>,
    pub yields: Option<String>,
}

pub struct Gen {
    pub m: Model,
    pub t: Types,
    pub facts: HashMap<Key, Ty>,
    /// Facts that come from an annotation
    pub fixed: HashSet<Key>,
    /// Locals that may be read before they have a value
    pub maybe: HashSet<(usize, String)>,
    /// Locals kept in a cell that several functions share
    pub shared: HashSet<(usize, String)>,
    /// Fields that may be read before they have a value
    pub late: HashSet<(usize, String)>,
    /// Class that declares each field
    pub fields: HashMap<(usize, String), usize>,
    pub calls: HashSet<(usize, usize)>,
    pub dyn_attrs: HashSet<String>,
    pub dyn_calls: HashSet<String>,
    pub consts: HashSet<String>,
    pub cx: Ctx,
    pub temps: usize,
    /// Report what cannot be converted instead of trying again later
    pub strict: bool,
    /// Set while reading what a `for` loop walks over, so generators stay lazy
    pub header: bool,
    /// Set while a generator expression is taken in full where it is written
    pub drain: bool,
    /// The program has generator functions
    pub generators: bool,
    /// A loop walks a dict or set live, which can end with an error
    pub walks: bool,
    pub warnings: Vec<Unsupported>,
    pub layer: Option<std::rc::Rc<crate::layer::Layer>>,
    /// What is certain at each `break` of the loops being written
    pub breaks: Vec<Vec<Option<HashSet<String>>>>,
    /// The type of each annotation read so far
    pub annotated: HashMap<usize, Ty>,
    /// Expressions written for a thread's closure, by what they were made from
    pub made_up: HashMap<(usize, std::mem::Discriminant<Expr>), X>,
}

impl Gen {
    pub fn temp(&mut self, stem: &str) -> String {
        self.temps += 1;
        format!("{stem}{}", self.temps)
    }

    pub fn full(&self, ty: &Ty) -> Ty {
        self.t.full(ty)
    }

    /// The type a slot holds
    pub fn fact(&self, key: &Key) -> Ty {
        match self.facts.get(key) {
            Some(Ty::Unknown) | None if self.t.settled => Ty::Any,
            Some(ty) => ty.clone(),
            None => Ty::Unknown,
        }
    }

    pub fn fix(&mut self, key: Key, ty: Ty) {
        if self.fixed.insert(key.clone()) {
            let ty = self.t.hold(&ty);
            self.facts.insert(key, ty);
            self.t.changed = true;
        }
    }

    /// A value of type `ty` is stored in the slot
    pub fn feed(&mut self, key: &Key, ty: &Ty) {
        let old = self.facts.get(key).cloned().unwrap_or(Ty::Unknown);
        if self.fixed.contains(key) && self.fits(ty, &old) {
            self.t.flow(ty, &old);
            return;
        }
        let new = self.t.join(&old, ty);
        let new = self.t.hold(&new);
        if self.full(&new) != self.full(&old) {
            self.t.changed = true;
        }
        self.facts.insert(key.clone(), new);
    }

    /// Store into a slot: teaches the slot the type and converts the value to it
    pub fn store(&mut self, key: &Key, value: E) -> R<E> {
        self.feed(key, &value.ty);
        let to = self.fact(key);
        self.coerce(value, &to)
    }

    pub fn note_maybe(&mut self, func: usize, name: &str) {
        if self.maybe.insert((func, name.to_string())) {
            self.t.changed = true;
        }
    }
    pub fn note_shared(&mut self, func: usize, name: &str) {
        if self.shared.insert((func, name.to_string())) {
            self.t.changed = true;
        }
    }

    pub fn push(&mut self, kind: FrameKind, stem: &str) -> String {
        let label = self.temp(stem);
        self.cx.frames.push(Frame { kind, label: label.clone(), used: [false; 3], flag: None });
        label
    }

    /// The value of a fallible call, passing any exception on
    pub fn up(&self, code: &str) -> String {
        match self.cx.frames.iter().rev().find(|f| f.kind != FrameKind::Loop) {
            Some(f) if f.kind != FrameKind::Func => format!("py::tr!('{}, {code})", f.label),
            _ => format!("{code}?"),
        }
    }
    /// Leave with an exception
    pub fn throw(&self, exc: &str) -> String {
        match self.cx.frames.iter().rev().find(|f| f.kind != FrameKind::Loop) {
            Some(f) if f.kind != FrameKind::Func => format!("break '{} Err({exc})", f.label),
            _ => format!("return Err({exc})"),
        }
    }

    pub fn class(&self, id: usize) -> &Class {
        &self.m.classes[id]
    }
    /// The class and everything it is based on, nearest first
    pub fn lineage(&self, id: usize) -> Vec<usize> {
        let mut out = vec![id];
        while let Some(base) = self.class(out[out.len() - 1]).base {
            out.push(base);
        }
        out
    }
    /// The class and everything based on it
    pub fn family(&self, id: usize) -> Vec<usize> {
        (0..self.m.classes.len()).filter(|c| self.t.is_sub(*c, id)).collect()
    }
    pub fn root(&self, id: usize) -> usize {
        self.lineage(id).pop().unwrap_or(id)
    }
    /// The nearest definition of a method
    pub fn method(&self, class: usize, name: &str) -> Option<usize> {
        self.lineage(class)
            .into_iter()
            .find_map(|c| self.class(c).methods.iter().rev().find(|(n, _)| n == name).map(|(_, f)| *f))
    }
    /// The class that declares a field
    pub fn field(&self, class: usize, name: &str) -> Option<usize> {
        self.lineage(class).into_iter().find_map(|c| self.fields.get(&(c, name.to_string())).copied())
    }
    pub fn attr_owner(&self, class: usize, name: &str) -> Option<usize> {
        self.lineage(class).into_iter().find(|c| self.class(*c).attrs.iter().any(|(n, _, _)| n == name))
    }
}
