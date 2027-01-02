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
    ("bytearray", "py::ByteArray"),
    ("file", "py::files::File"),
    ("binary file", "py::files::File"),
    ("path", "py::files::Path"),
    ("path parents", "py::files::Parents"),
    ("stat", "py::files::Stat"),
    ("match", "py::regex::Match"),
    ("regex", "py::regex::Pattern"),
    ("bytes regex", "py::regex::BytesPattern"),
    ("datetime", "py::dates::DateTime"),
    ("timedelta", "py::dates::Delta"),
    ("timezone", "py::dates::Zone"),
    ("struct_time", "py::dates::TimeTuple"),
    ("argparser", "py::argparse::ArgParser"),
    ("commands", "py::argparse::Commands"),
    ("namespace", "py::argparse::Namespace"),
    ("csvwriter", "py::extra::CsvWriter"),
    ("logger", "py::logging::Logger"),
    ("socket", "py::net::Socket"),
    ("sqlite connection", "py::sqlite::Connection"),
    ("sqlite cursor", "py::sqlite::Cursor"),
    ("url parts", "py::urls::Parts"),
    ("web request", "py::web::Request"),
    ("web response", "py::web::Response"),
    ("web headers", "py::web::Headers"),
    ("web opener", "py::web::Opener"),
    ("thread", "py::thread::Thread"),
    ("lock", "py::thread::Lock"),
    ("event", "py::thread::Event"),
    ("queue", "py::thread::Queue"),
    ("server", "py::server::Server"),
    ("stream", "py::server::Stream"),
    ("hash", "py::hashes::Hash"),
    ("random", "py::chance::Random"),
    ("posix path", "py::folders::PosixPath"),
    ("temporary folder", "py::folders::TempFolder"),
    ("finished program", "py::process::Completed"),
    ("finished program in bytes", "py::process::Completed"),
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

/// A container whose annotation says it holds `int`, and one that says `float`
const SAYS_INT: u8 = 1;
const SAYS_FLOAT: u8 = 2;
/// The counts of a `Counter`, or of a dict that may be one
const COUNTS: u8 = 4;

fn said(ty: &Ty) -> u8 {
    match ty {
        Ty::Int => SAYS_INT,
        Ty::Float => SAYS_FLOAT,
        Ty::Opt(t) | Ty::VTuple(t) => said(t),
        Ty::Tuple(items) => items.iter().fold(0, |all, t| all | said(t)),
        _ => 0,
    }
}

/// Whether one type has a float where the other has an int. Containers inside
/// are not looked at: they are combined, and so asked about, on their own
fn whole_and_float(a: &Ty, b: &Ty) -> bool {
    use Ty::*;
    match (a, b) {
        (Int, Float) | (Float, Int) => true,
        (Opt(x), Opt(y)) | (VTuple(x), VTuple(y)) => whole_and_float(x, y),
        (Opt(x), y) | (y, Opt(x)) => whole_and_float(x, y),
        (Tuple(x), Tuple(y)) => x.iter().zip(y).any(|(p, q)| whole_and_float(p, q)),
        (Tuple(x), VTuple(y)) | (VTuple(y), Tuple(x)) => x.iter().any(|p| whole_and_float(p, y)),
        _ => false,
    }
}

/// What is known about the element types of containers
#[derive(Default)]
pub struct Types {
    links: Vec<Option<usize>>,
    known: Vec<Ty>,
    /// What annotations say each container holds
    says: Vec<u8>,
    sites: HashMap<(usize, usize), usize>,
    /// Parent class of each class
    /// Each class's method resolution order, itself first
    pub parents: Vec<Vec<usize>>,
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
        let var = self.new_var(Ty::Unknown);
        self.sites.insert((site, part), var);
        Ty::Var(var)
    }
    fn root(&self, mut var: usize) -> usize {
        while let Some(next) = self.links[var] {
            var = next;
        }
        var
    }
    /// The type as it is stored: every part of a container is a variable, so
    /// that the container can still turn into one of "any". Containers that may
    /// be the same object then share their variables and change together
    pub fn hold(&mut self, ty: &Ty) -> Ty {
        match ty {
            Ty::List(t) => Ty::List(Box::new(self.cell(t))),
            Ty::Set(t) => Ty::Set(Box::new(self.cell(t))),
            Ty::Deque(t) => Ty::Deque(Box::new(self.cell(t))),
            Ty::Iter(t) => Ty::Iter(Box::new(self.cell(t))),
            Ty::Dict(k, v) => dict(self.cell(k), self.cell(v)),
            other => other.map(&mut |t| self.hold(t)),
        }
    }
    fn cell(&mut self, ty: &Ty) -> Ty {
        if let Ty::Var(_) = ty {
            return ty.clone();
        }
        let ty = self.hold(ty);
        Ty::Var(self.new_var(ty))
    }
    fn new_var(&mut self, ty: Ty) -> usize {
        self.links.push(None);
        self.known.push(ty);
        self.says.push(0);
        self.known.len() - 1
    }
    /// Note what an annotation says its containers hold
    pub fn declare(&mut self, ty: &Ty) {
        if let Ty::Var(v) = ty {
            let root = self.root(*v);
            let known = self.known[root].clone();
            self.says[root] |= said(&known);
            self.declare(&known);
        } else {
            ty.children().into_iter().for_each(|t| self.declare(t));
        }
    }
    /// The type of the `Counter` written at `site`: a dict with marked counts
    pub fn counter(&mut self, keys: Ty, site: usize) -> Ty {
        let counts = self.site(site, 1);
        self.merge(&counts, &Ty::Int);
        if let Ty::Var(v) = counts {
            let root = self.root(v);
            self.says[root] |= SAYS_INT | COUNTS;
        }
        dict(keys, counts)
    }
    /// Whether a dict of this type may be a `Counter` when the program runs
    pub fn may_count(&self, ty: &Ty) -> bool {
        matches!(self.see(ty), Ty::Dict(_, v) if matches!(*v, Ty::Var(v) if self.says[self.root(v)] & COUNTS != 0))
    }
    /// The type of a dict given this dict's items, which is not a `Counter`
    pub fn plain(&self, ty: &Ty) -> Ty {
        if self.may_count(ty) { self.fresh(&self.see(ty)) } else { ty.clone() }
    }
    /// The type of a copy: a container of its own, holding the same items
    pub fn fresh(&self, ty: &Ty) -> Ty {
        match ty {
            Ty::List(t) => list(self.see(t)),
            Ty::Set(t) => Ty::Set(Box::new(self.see(t))),
            Ty::Deque(t) => Ty::Deque(Box::new(self.see(t))),
            Ty::Dict(k, v) => dict(self.see(k), self.see(v)),
            other => other.clone(),
        }
    }
    fn bind(&mut self, var: usize, ty: Ty) {
        if self.mentions(&ty, var) {
            self.collapse(var, var, vec![ty]);
            return;
        }
        let ty = self.hold(&ty);
        if self.full(&self.known[var]) != self.full(&ty) {
            self.changed = true;
        }
        self.known[var] = ty;
    }
    /// A container that would be inside itself, as in a function given both a
    /// list and one of its rows, can only be one of "any". `y` becomes `x`
    fn collapse(&mut self, x: usize, y: usize, mut parts: Vec<Ty>) -> Ty {
        // emptied first, so that nothing walked below leads back here
        for var in [x, y] {
            let old = std::mem::replace(&mut self.known[var], Ty::Any);
            if old != Ty::Any {
                self.changed = true;
                parts.push(old);
            }
        }
        if x != y {
            self.links[y] = Some(x);
            self.says[x] |= self.says[y];
            self.changed = true;
        }
        parts.iter().for_each(|t| self.escape(t));
        Ty::Var(self.root(x))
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
        class == base || self.parents[class].contains(&base)
    }
    /// Combine two element types; both containers then share the result
    pub fn merge(&mut self, a: &Ty, b: &Ty) -> Ty {
        match (a, b) {
            (Ty::Var(x), Ty::Var(y)) => {
                let (x, y) = (self.root(*x), self.root(*y));
                if x != y {
                    let (tx, ty) = (self.known[x].clone(), self.known[y].clone());
                    if self.mentions(&tx, y) || self.mentions(&ty, x) {
                        return self.collapse(x, y, Vec::new());
                    }
                    // ints in one object with floats have to stay ints, unless
                    // all that is declared is that they are floats
                    let says = self.says[x] | self.says[y];
                    let both = if says != SAYS_FLOAT && whole_and_float(&tx, &ty) {
                        self.escape(&tx);
                        self.escape(&ty);
                        Ty::Any
                    } else {
                        self.join(&tx, &ty)
                    };
                    let (x, y) = (self.root(x), self.root(y));
                    if x != y {
                        if self.mentions(&self.known[x], y) || self.mentions(&self.known[y], x) || self.mentions(&both, x) || self.mentions(&both, y) {
                            return self.collapse(x, y, vec![both]);
                        }
                        self.links[y] = Some(x);
                        self.says[x] |= self.says[y];
                        self.changed = true;
                    }
                    self.bind(x, both);
                }
                Ty::Var(self.root(x))
            }
            (Ty::Var(x), other) | (other, Ty::Var(x)) => {
                let x = self.root(*x);
                if self.mentions(other, x) {
                    return self.collapse(x, x, vec![other.clone()]);
                }
                let known = self.known[x].clone();
                // where `int` is declared, a float is kept apart from the ints
                let both = if self.says[x] & SAYS_INT != 0 && whole_and_float(&known, other) {
                    self.escape(&known);
                    self.escape(other);
                    Ty::Any
                } else {
                    self.join(&known, other)
                };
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
            // what is known of each item is looked up first: a variable put in
            // such a tuple does not take on the types of the items beside it
            (Tuple(x), Tuple(y)) => {
                let items: Vec<Ty> = x.iter().chain(y).map(|t| self.see(t)).collect();
                let one = items.iter().fold(Unknown, |t, item| self.join(&t, item));
                VTuple(Box::new(one))
            }
            (Tuple(x), VTuple(y)) | (VTuple(y), Tuple(x)) => {
                let items: Vec<Ty> = x.iter().map(|t| self.see(t)).collect();
                let one = items.iter().fold(self.see(y), |t, item| self.join(&t, item));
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
        self.parents[x].iter().copied().find(|class| self.is_sub(y, *class))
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
            // In either direction: a value and the place it goes to are the
            // same object. What is still unknown at the end counts as "any"
            (_, Any) => self.escape(from),
            (Any, _) => self.escape(to),
            (_, Unknown) if self.settled => self.escape(from),
            (Unknown, _) if self.settled => self.escape(to),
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
