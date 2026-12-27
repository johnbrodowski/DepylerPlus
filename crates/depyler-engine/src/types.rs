//! The types the engine works with, and how two of them combine.
use std::collections::HashMap;

#[derive(Clone, PartialEq, Debug)]
pub enum Ty {
    /// Nothing is known yet
    Unknown,
    /// Code that never finishes normally
    Never,
    /// An element type still being worked out; only appears inside containers
    Var(usize),
    None,
    Bool,
    Int,
    Float,
    Str,
    Bytes,
    List(Box<Ty>),
    Dict(Box<Ty>, Box<Ty>),
    Set(Box<Ty>),
    Deque(Box<Ty>),
    Iter(Box<Ty>),
    Tuple(Vec<Ty>),
    /// `tuple[T, ...]`
    VTuple(Box<Ty>),
    Opt(Box<Ty>),
    Func(Vec<Ty>, Box<Ty>),
    Class(usize),
    /// A class itself, as in `cls`
    Type(usize),
    /// Known only while the program runs
    Any,
    /// Some exception
    Exc,
    /// A type from the support code
    Native(&'static str),
    /// A type from a library stand-in, by its Rust path
    Ext(String),
}

pub fn list(t: Ty) -> Ty {
    Ty::List(Box::new(t))
}
pub fn dict(k: Ty, v: Ty) -> Ty {
    Ty::Dict(Box::new(k), Box::new(v))
}
pub fn opt(t: Ty) -> Ty {
    match t {
        Ty::Any | Ty::Opt(_) | Ty::None => t,
        t => Ty::Opt(Box::new(t)),
    }
}

/// Python name, Rust path
pub const NATIVES: &[(&str, &str)] = &[
    ("file", "py::files::File"),
    ("binary file", "py::files::File"),
    ("path", "py::files::Path"),
    ("match", "py::regex::Match"),
    ("regex", "py::regex::Pattern"),
    ("bytes regex", "py::regex::BytesPattern"),
    ("datetime", "py::extra::DateTime"),
    ("argparser", "py::extra::ArgParser"),
    ("namespace", "py::extra::Namespace"),
    ("csvwriter", "py::extra::CsvWriter"),
    ("logger", "py::logging::Logger"),
    ("socket", "py::net::Socket"),
];

impl Ty {
    pub fn is_copy(&self) -> bool {
        match self {
            Ty::None | Ty::Bool | Ty::Int | Ty::Float | Ty::Never => true,
            Ty::Tuple(items) => items.iter().all(Ty::is_copy),
            Ty::Opt(inner) => inner.is_copy(),
            _ => false,
        }
    }
    pub fn children(&self) -> Vec<&Ty> {
        match self {
            Ty::List(a) | Ty::Set(a) | Ty::Deque(a) | Ty::Iter(a) | Ty::VTuple(a) | Ty::Opt(a) => vec![a],
            Ty::Dict(a, b) => vec![a, b],
            Ty::Tuple(items) => items.iter().collect(),
            Ty::Func(params, ret) => params.iter().chain(std::iter::once(&**ret)).collect(),
            _ => Vec::new(),
        }
    }
    /// The same shape with every direct part changed
    pub fn map(&self, f: &mut dyn FnMut(&Ty) -> Ty) -> Ty {
        let mut one = |t: &Ty| Box::new(f(t));
        match self {
            Ty::List(a) => Ty::List(one(a)),
            Ty::Set(a) => Ty::Set(one(a)),
            Ty::Deque(a) => Ty::Deque(one(a)),
            Ty::Iter(a) => Ty::Iter(one(a)),
            Ty::VTuple(a) => Ty::VTuple(one(a)),
            Ty::Opt(a) => opt(*one(a)),
            Ty::Dict(a, b) => Ty::Dict(one(a), one(b)),
            Ty::Tuple(items) => Ty::Tuple(items.iter().map(|t| *one(t)).collect()),
            Ty::Func(params, ret) => Ty::Func(params.iter().map(|t| *one(t)).collect(), one(ret)),
            other => other.clone(),
        }
    }
}

/// What is known about the element types of containers
#[derive(Default)]
pub struct Types {
    links: Vec<Option<usize>>,
    known: Vec<Ty>,
    sites: HashMap<(usize, usize), usize>,
    /// Parent class of each class
    pub parents: Vec<Option<usize>>,
    pub changed: bool,
    /// Treat anything still unknown as "any"
    pub settled: bool,
}

impl Types {
    /// The element type for the container written at `site`
    pub fn site(&mut self, site: usize, part: usize) -> Ty {
        if let Some(var) = self.sites.get(&(site, part)) {
            return Ty::Var(self.root(*var));
        }
        self.links.push(None);
        self.known.push(Ty::Unknown);
        self.sites.insert((site, part), self.known.len() - 1);
        Ty::Var(self.known.len() - 1)
    }
    fn root(&self, mut var: usize) -> usize {
        while let Some(next) = self.links[var] {
            var = next;
        }
        var
    }
    fn bind(&mut self, var: usize, ty: Ty) {
        let ty = if self.mentions(&ty, var) { Ty::Any } else { ty };
        if self.full(&self.known[var]) != self.full(&ty) {
            self.changed = true;
        }
        self.known[var] = ty;
    }
    fn mentions(&self, ty: &Ty, var: usize) -> bool {
        match ty {
            Ty::Var(v) => self.root(*v) == var || self.mentions(&self.known[self.root(*v)], var),
            _ => ty.children().into_iter().any(|t| self.mentions(t, var)),
        }
    }
    /// Look through a variable, one level
    pub fn see(&self, ty: &Ty) -> Ty {
        match ty {
            Ty::Var(v) => match self.see(&self.known[self.root(*v)]) {
                Ty::Unknown if self.settled => Ty::Any,
                known => known,
            },
            other => other.clone(),
        }
    }
    /// The type with every variable replaced by what is known
    pub fn full(&self, ty: &Ty) -> Ty {
        match self.see(ty) {
            Ty::Unknown if self.settled => Ty::Any,
            seen => seen.map(&mut |t| self.full(t)),
        }
    }
    pub fn is_sub(&self, class: usize, base: usize) -> bool {
        class == base || self.parents[class].is_some_and(|p| self.is_sub(p, base))
    }
    /// Combine two element types; both containers then share the result
    pub fn merge(&mut self, a: &Ty, b: &Ty) -> Ty {
        match (a, b) {
            (Ty::Var(x), Ty::Var(y)) => {
                let (x, y) = (self.root(*x), self.root(*y));
                if x != y {
                    let (tx, ty) = (self.known[x].clone(), self.known[y].clone());
                    let both = self.join(&tx, &ty);
                    let (x, y) = (self.root(x), self.root(y));
                    if x != y {
                        self.links[y] = Some(x);
                        self.changed = true;
                    }
                    self.bind(x, both);
                }
                Ty::Var(self.root(x))
            }
            (Ty::Var(x), other) | (other, Ty::Var(x)) => {
                let x = self.root(*x);
                let known = self.known[x].clone();
                let both = self.join(&known, other);
                let x = self.root(x);
                self.bind(x, both);
                Ty::Var(x)
            }
            _ => self.join(a, b),
        }
    }
    fn merge_all(&mut self, a: &[Ty], b: &[Ty]) -> Vec<Ty> {
        a.iter().zip(b).map(|(x, y)| self.merge(x, y)).collect()
    }
    /// The smallest type that covers both
    pub fn join(&mut self, a: &Ty, b: &Ty) -> Ty {
        use Ty::*;
        match (a, b) {
            (Var(_), _) | (_, Var(_)) => self.merge(a, b),
            (Unknown | Never, x) | (x, Unknown | Never) => x.clone(),
            (Any, x) | (x, Any) => {
                self.escape(x);
                Any
            }
            _ if a == b => a.clone(),
            (None, x) | (x, None) => opt(x.clone()),
            (Opt(x), y) | (y, Opt(x)) => {
                let y = if let Opt(inner) = y { &**inner } else { y };
                opt(self.join(&x.clone(), &y.clone()))
            }
            (Int, Float) | (Float, Int) => Float,
            (List(x), List(y)) => List(Box::new(self.merge(x, y))),
            (Set(x), Set(y)) => Set(Box::new(self.merge(x, y))),
            (Deque(x), Deque(y)) => Deque(Box::new(self.merge(x, y))),
            (Iter(x), Iter(y)) => Iter(Box::new(self.merge(x, y))),
            (Dict(k, v), Dict(k2, v2)) => dict(self.merge(k, k2), self.merge(v, v2)),
            (Tuple(x), Tuple(y)) if x.len() == y.len() => {
                Tuple(x.iter().zip(y).map(|(p, q)| self.join(p, q)).collect())
            }
            (Tuple(x), Tuple(y)) => {
                let one = x.iter().chain(y).fold(Unknown, |t, item| self.join(&t, item));
                VTuple(Box::new(one))
            }
            (Tuple(x), VTuple(y)) | (VTuple(y), Tuple(x)) => {
                let one = x.iter().fold(self.see(y), |t, item| self.join(&t, item));
                VTuple(Box::new(one))
            }
            (VTuple(x), VTuple(y)) => VTuple(Box::new(self.merge(x, y))),
            (Func(p, r), Func(q, s)) if p.len() == q.len() => Func(self.merge_all(p, q), Box::new(self.merge(r, s))),
            (Class(x), Class(y)) => self.common(*x, *y).map_or(Any, Class),
            (Class(_), Exc) | (Exc, Class(_)) => Exc,
            _ => {
                self.escape(a);
                self.escape(b);
                Any
            }
        }
    }
    fn common(&self, x: usize, y: usize) -> Option<usize> {
        let mut up = Some(x);
        while let Some(class) = up {
            if self.is_sub(y, class) {
                return Some(class);
            }
            up = self.parents[class];
        }
        None
    }
    /// A container seen as "any" must hold "any", or changes through one name
    /// would not show through the other
    pub fn escape(&mut self, ty: &Ty) {
        if let Ty::Var(v) = ty {
            let root = self.root(*v);
            let known = self.known[root].clone();
            self.escape(&known);
            let root = self.root(root);
            self.bind(root, Ty::Any);
            return;
        }
        if !matches!(ty, Ty::Func(..)) {
            ty.children().into_iter().for_each(|t| self.escape(t));
        }
    }
    /// A value of type `from` is stored where `to` is expected
    pub fn flow(&mut self, from: &Ty, to: &Ty) {
        use Ty::*;
        match (from, to) {
            (Var(_), _) | (_, Var(_)) => drop(self.merge(from, to)),
            (_, Any) => self.escape(from),
            (Opt(x), y) | (y, Opt(x)) if !matches!(y, None | Any | Unknown) => {
                let y = if let Opt(inner) = y { &**inner } else { y };
                self.flow(&x.clone(), &y.clone())
            }
            (List(x), List(y)) | (Set(x), Set(y)) | (Deque(x), Deque(y)) | (Iter(x), Iter(y)) => drop(self.merge(x, y)),
            (Dict(k, v), Dict(k2, v2)) => {
                self.merge(k, k2);
                self.merge(v, v2);
            }
            (Tuple(x), Tuple(y)) if x.len() == y.len() => x.iter().zip(y).for_each(|(p, q)| self.flow(p, q)),
            (Tuple(x), VTuple(y)) => x.iter().for_each(|p| self.flow(p, y)),
            (VTuple(x), VTuple(y)) => self.flow(x, y),
            (Func(p, r), Func(q, s)) if p.len() == q.len() => {
                self.merge_all(p, q);
                self.merge(r, s);
            }
            _ => {}
        }
    }
}
