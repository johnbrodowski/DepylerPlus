//! Libraries that are not built into Python, provided by a Rust stand-in.
//! The engine reads the stand-in's source and works out how to call it, so
//! nothing about any particular library is written here.
//!
//! What a stand-in can say about itself, in doc comments:
//! - `/// python: rect(surface, color, rect, width=0)` gives a function its
//!   Python name, parameter names and defaults.
//! - `/// python: iter(x, y)` on a struct says what looping over it gives.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use syn::{FnArg, GenericArgument, GenericParam, ImplItem, Item, PathArguments, ReturnType, Type, TypeParamBound, Visibility};

/// A Rust type in a stand-in's signature
#[derive(Clone, Debug, PartialEq)]
pub enum RType {
    Int(String),
    Float(String),
    Bool,
    /// `&str`
    Str,
    String,
    Unit,
    Tuple(Vec<RType>),
    Option(Box<RType>),
    Vec(Box<RType>),
    Ref(Box<RType>),
    /// A struct of the stand-in, by its Rust path
    Struct(String),
    /// Anything implementing a trait; the types that do
    Any(Vec<RType>),
    Unknown,
}

#[derive(Clone, Debug)]
pub struct LayerParam {
    pub name: String,
    pub ty: RType,
    /// Rust code used when the argument is left out
    pub default: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Sig {
    pub rust: String,
    pub params: Vec<LayerParam>,
    pub ret: RType,
    /// Takes `&mut self`
    pub changes: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Struct {
    pub fields: HashMap<String, (String, RType)>,
    pub methods: HashMap<String, Sig>,
    pub iter: Vec<String>,
    /// Key and result of `impl Index`
    pub index: Option<(RType, RType)>,
    pub operators: HashSet<&'static str>,
    pub clone: bool,
    pub compare: bool,
}

/// What the stand-in library offers
#[derive(Default)]
pub struct Layer {
    pub name: String,
    pub dir: PathBuf,
    /// By Python path without the library name, such as `draw.rect`
    pub functions: HashMap<String, Sig>,
    pub constants: HashMap<String, (String, RType)>,
    /// Python path of a type to its Rust path
    pub types: HashMap<String, String>,
    pub structs: HashMap<String, Struct>,
}

/// A source file while it is being read
struct Reader {
    crate_name: String,
    /// Struct name to Rust path
    names: HashMap<String, String>,
    traits: HashMap<String, Vec<RType>>,
}

fn is_public(v: &Visibility) -> bool {
    matches!(v, Visibility::Public(_))
}

fn doc_python(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().filter(|a| a.path().is_ident("doc")).find_map(|a| {
        let syn::Meta::NameValue(meta) = &a.meta else { return None };
        let syn::Expr::Lit(lit) = &meta.value else { return None };
        let syn::Lit::Str(text) = &lit.lit else { return None };
        text.value().trim().strip_prefix("python:").map(|rest| rest.trim().to_string())
    })
}

/// `name(a, b=1)` into the name and each parameter with its default
fn python_signature(text: &str) -> Option<(String, Vec<(String, Option<String>)>)> {
    let (name, rest) = text.split_once('(')?;
    let inside = rest.rsplit_once(')')?.0;
    let params = inside
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((n, d)) => (n.trim().to_string(), Some(d.trim().to_string())),
            None => (p.to_string(), None),
        })
        .collect();
    Some((name.trim().to_string(), params))
}

fn default_code(python: &str) -> String {
    match python {
        "True" => "true".to_string(),
        "False" => "false".to_string(),
        other => other.to_string(),
    }
}

fn derives(attrs: &[syn::Attribute], name: &str) -> bool {
    attrs.iter().filter(|a| a.path().is_ident("derive")).any(|a| {
        let mut found = false;
        let _ = a.parse_nested_meta(|meta| {
            found |= meta.path.is_ident(name);
            Ok(())
        });
        found
    })
}

fn last_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

fn inner_type(args: &PathArguments, i: usize) -> Option<&Type> {
    let PathArguments::AngleBracketed(a) = args else { return None };
    a.args.iter().filter_map(|g| if let GenericArgument::Type(t) = g { Some(t) } else { None }).nth(i)
}

impl Reader {
    fn read_type(&self, ty: &Type, generics: &HashMap<String, Vec<String>>, me: Option<&str>) -> RType {
        match ty {
            Type::Reference(r) => match &*r.elem {
                Type::Path(p) if p.path.is_ident("str") => RType::Str,
                other => RType::Ref(Box::new(self.read_type(other, generics, me))),
            },
            Type::Tuple(t) if t.elems.is_empty() => RType::Unit,
            Type::Tuple(t) => RType::Tuple(t.elems.iter().map(|e| self.read_type(e, generics, me)).collect()),
            Type::ImplTrait(t) => self.bounded(t.bounds.iter().filter_map(bound_name).collect()),
            Type::Path(p) => {
                let Some(segment) = p.path.segments.last() else { return RType::Unknown };
                let name = segment.ident.to_string();
                match name.as_str() {
                    "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64" | "usize" => RType::Int(name),
                    "f32" | "f64" => RType::Float(name),
                    "bool" => RType::Bool,
                    "String" => RType::String,
                    "Option" | "Vec" => {
                        let Some(inner) = inner_type(&segment.arguments, 0) else { return RType::Unknown };
                        let inner = Box::new(self.read_type(inner, generics, me));
                        if name == "Option" { RType::Option(inner) } else { RType::Vec(inner) }
                    }
                    "Self" => me.map_or(RType::Unknown, |m| RType::Struct(m.to_string())),
                    _ => match (generics.get(&name), self.names.get(&name)) {
                        (Some(bounds), _) => self.bounded(bounds.clone()),
                        (None, Some(path)) => RType::Struct(path.clone()),
                        _ => RType::Unknown,
                    },
                }
            }
            _ => RType::Unknown,
        }
    }

    fn bounded(&self, bounds: Vec<String>) -> RType {
        match bounds.iter().find_map(|b| self.traits.get(b)) {
            Some(types) => RType::Any(types.clone()),
            None => RType::Unknown,
        }
    }

    fn signature(&self, sig: &syn::Signature, attrs: &[syn::Attribute], rust: String, me: Option<&str>) -> (String, Sig) {
        let mut generics: HashMap<String, Vec<String>> = HashMap::new();
        for g in &sig.generics.params {
            if let GenericParam::Type(t) = g {
                generics.insert(t.ident.to_string(), t.bounds.iter().filter_map(bound_name).collect());
            }
        }
        for clause in sig.generics.where_clause.iter().flat_map(|w| &w.predicates) {
            if let syn::WherePredicate::Type(t) = clause {
                if let Some(name) = last_name(&t.bounded_ty) {
                    generics.entry(name).or_default().extend(t.bounds.iter().filter_map(bound_name));
                }
            }
        }
        let mut changes = false;
        let mut params = Vec::new();
        for input in &sig.inputs {
            match input {
                FnArg::Receiver(r) => changes = r.mutability.is_some() && r.reference.is_some(),
                FnArg::Typed(t) => {
                    let name = match &*t.pat {
                        syn::Pat::Ident(i) => i.ident.to_string(),
                        _ => String::new(),
                    };
                    params.push(LayerParam { name, ty: self.read_type(&t.ty, &generics, me), default: None });
                }
            }
        }
        let ret = match &sig.output {
            ReturnType::Default => RType::Unit,
            ReturnType::Type(_, t) => self.read_type(t, &generics, me),
        };
        let mut name = sig.ident.to_string();
        if let Some((python, wanted)) = doc_python(attrs).as_deref().and_then(python_signature) {
            name = python;
            for (param, (python, default)) in params.iter_mut().zip(wanted) {
                param.name = python;
                param.default = default.as_deref().map(default_code);
            }
        }
        (name, Sig { rust, params, ret, changes })
    }
}

fn bound_name(b: &TypeParamBound) -> Option<String> {
    let TypeParamBound::Trait(t) = b else { return None };
    let last = t.path.segments.last()?;
    let name = last.ident.to_string();
    // `Into<Color>` means "anything that can become a Color"
    match (name.as_str(), inner_type(&last.arguments, 0).and_then(last_name)) {
        ("Into", Some(target)) => Some(format!("Into<{target}>")),
        _ => Some(name),
    }
}

/// Every item with the module path it is in; test code left out
fn walk<'a>(items: &'a [Item], module: &str, out: &mut Vec<(String, &'a Item)>) {
    for item in items {
        if let Item::Mod(m) = item {
            if let (true, Some((_, inner))) = (is_public(&m.vis), &m.content) {
                walk(inner, &format!("{module}{}.", m.ident), out);
            }
            continue;
        }
        out.push((module.to_string(), item));
    }
}

fn use_leaves(tree: &syn::UseTree, out: &mut Vec<(String, String)>) {
    match tree {
        syn::UseTree::Path(p) => use_leaves(&p.tree, out),
        syn::UseTree::Name(n) => out.push((n.ident.to_string(), n.ident.to_string())),
        syn::UseTree::Rename(r) => out.push((r.ident.to_string(), r.rename.to_string())),
        syn::UseTree::Group(g) => g.items.iter().for_each(|t| use_leaves(t, out)),
        syn::UseTree::Glob(_) => {}
    }
}

impl Layer {
    pub fn read(dir: &Path, name: &str) -> Result<Layer, String> {
        let file = dir.join("src").join("lib.rs");
        let source = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let tree = syn::parse_file(&source).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut items = Vec::new();
        walk(&tree.items, "", &mut items);
        let rust_path = |module: &str, item: &str| format!("{name}::{}{item}", module.replace('.', "::"));
        let mut layer = Layer { name: name.to_string(), dir: dir.to_path_buf(), ..Layer::default() };
        let mut reader = Reader { crate_name: name.to_string(), names: HashMap::new(), traits: HashMap::new() };
        for (module, item) in &items {
            let (ident, attrs, fields) = match item {
                Item::Struct(s) if is_public(&s.vis) => (s.ident.to_string(), &s.attrs, Some(&s.fields)),
                Item::Enum(e) if is_public(&e.vis) => (e.ident.to_string(), &e.attrs, None),
                _ => continue,
            };
            let path = rust_path(module, &ident);
            reader.names.insert(ident.clone(), path.clone());
            layer.types.insert(format!("{module}{ident}"), path.clone());
            let mut s = Struct { clone: derives(attrs, "Clone"), compare: derives(attrs, "PartialEq"), ..Struct::default() };
            if let Some((what, params)) = doc_python(attrs).as_deref().and_then(python_signature) {
                if what == "iter" {
                    s.iter = params.into_iter().map(|p| p.0).collect();
                }
            }
            let _ = fields;
            layer.structs.insert(path, s);
        }
        reader.read_traits(&items);
        for (module, item) in &items {
            match item {
                Item::Struct(s) if is_public(&s.vis) => {
                    let path = rust_path(module, &s.ident.to_string());
                    for f in &s.fields {
                        let Some(ident) = f.ident.as_ref().filter(|_| is_public(&f.vis)) else { continue };
                        let rust = ident.to_string();
                        let ty = reader.read_type(&f.ty, &HashMap::new(), Some(&path));
                        if let Some(s) = layer.structs.get_mut(&path) {
                            s.fields.insert(rust.trim_start_matches("r#").to_string(), (rust, ty));
                        }
                    }
                }
                Item::Fn(f) if is_public(&f.vis) => {
                    let rust = rust_path(module, &f.sig.ident.to_string());
                    let (python, sig) = reader.signature(&f.sig, &f.attrs, rust, None);
                    let key = format!("{module}{python}");
                    // A function that names itself after another one replaces it
                    if doc_python(&f.attrs).is_some() || !layer.functions.contains_key(&key) {
                        layer.functions.insert(key, sig);
                    }
                }
                Item::Const(c) if is_public(&c.vis) => {
                    let ty = reader.read_type(&c.ty, &HashMap::new(), None);
                    layer.constants.insert(format!("{module}{}", c.ident), (rust_path(module, &c.ident.to_string()), ty));
                }
                Item::Impl(i) => reader.read_impl(i, &mut layer),
                _ => {}
            }
        }
        // `pub use` makes things visible under a second name
        for (module, item) in &items {
            let Item::Use(u) = item else { continue };
            if !is_public(&u.vis) {
                continue;
            }
            let mut leaves = Vec::new();
            use_leaves(&u.tree, &mut leaves);
            for (from, to) in leaves {
                let found = layer.functions.iter().find(|(k, _)| k.rsplit('.').next() == Some(from.as_str())).map(|(_, s)| s.clone());
                if let Some(sig) = found {
                    layer.functions.entry(format!("{module}{to}")).or_insert(sig);
                }
                if let Some(path) = reader.names.get(&from) {
                    layer.types.entry(format!("{module}{to}")).or_insert(path.clone());
                }
            }
        }
        Ok(layer)
    }

    /// The part of a Python path after the library's name
    pub fn inside<'a>(&self, path: &'a str) -> Option<&'a str> {
        path.strip_prefix(self.name.as_str())?.strip_prefix('.')
    }

    pub fn type_at(&self, path: &str) -> Option<crate::types::Ty> {
        self.types.get(self.inside(path)?).map(|p| crate::types::Ty::Ext(p.clone()))
    }
}

impl Reader {
    /// Which types implement each trait of the stand-in
    fn read_traits(&mut self, items: &[(String, &Item)]) {
        let mut from: HashMap<String, Vec<RType>> = HashMap::new();
        let mut blanket: Vec<(String, Vec<String>)> = Vec::new();
        for _ in 0..3 {
            let mut traits: HashMap<String, Vec<RType>> = HashMap::new();
            from.clear();
            blanket.clear();
            for (_, item) in items {
                let Item::Impl(i) = item else { continue };
                let Some((_, path, _)) = &i.trait_ else { continue };
                let Some(last) = path.segments.last() else { continue };
                let name = last.ident.to_string();
                let generics: HashMap<String, Vec<String>> = i
                    .generics
                    .params
                    .iter()
                    .filter_map(|g| if let GenericParam::Type(t) = g { Some((t.ident.to_string(), t.bounds.iter().filter_map(bound_name).collect())) } else { None })
                    .collect();
                if name == "From" {
                    if let (Some(source), Some(target)) = (inner_type(&last.arguments, 0), last_name(&i.self_ty)) {
                        from.entry(target).or_default().push(self.read_type(source, &generics, None));
                    }
                    continue;
                }
                match &*i.self_ty {
                    Type::Path(p) if p.path.get_ident().is_some_and(|x| generics.contains_key(&x.to_string())) => {
                        let bounds = p.path.get_ident().and_then(|x| generics.get(&x.to_string())).cloned().unwrap_or_default();
                        blanket.push((name, bounds));
                    }
                    // `&T` is the same choice as `T`
                    Type::Reference(r) if last_name(&r.elem).is_some_and(|n| generics.contains_key(&n)) => {}
                    other => {
                        let me = last_name(other).and_then(|n| self.names.get(&n)).cloned();
                        let ty = self.read_type(other, &generics, me.as_deref());
                        traits.entry(name).or_default().push(ty);
                    }
                }
            }
            for (name, bounds) in &blanket {
                for bound in bounds {
                    let found = match bound.strip_prefix("Into<").and_then(|b| b.strip_suffix('>')) {
                        Some(target) => {
                            let mut types = from.get(target).cloned().unwrap_or_default();
                            types.extend(self.names.get(target).map(|p| RType::Struct(p.clone())));
                            Some(types)
                        }
                        None => self.traits.get(bound).cloned(),
                    };
                    if let Some(types) = found {
                        traits.entry(name.clone()).or_default().extend(types);
                    }
                }
            }
            self.traits = traits;
        }
        let _ = &self.crate_name;
    }

    fn read_impl(&self, i: &syn::ItemImpl, layer: &mut Layer) {
        let Some(path) = last_name(&i.self_ty).and_then(|n| self.names.get(&n)).cloned() else { return };
        if let Some((_, trait_path, _)) = &i.trait_ {
            let Some(last) = trait_path.segments.last() else { return };
            let Some(s) = layer.structs.get_mut(&path) else { return };
            match last.ident.to_string().as_str() {
                "Add" => drop(s.operators.insert("+")),
                "Sub" => drop(s.operators.insert("-")),
                "Index" => {
                    let key = inner_type(&last.arguments, 0).map(|t| self.read_type(t, &HashMap::new(), Some(&path)));
                    let out = i.items.iter().find_map(|x| if let ImplItem::Type(t) = x { Some(self.read_type(&t.ty, &HashMap::new(), Some(&path))) } else { None });
                    if let (None, Some(key), Some(out)) = (&s.index, key, out) {
                        s.index = Some((key, out));
                    }
                }
                _ => {}
            }
            return;
        }
        for item in &i.items {
            let ImplItem::Fn(f) = item else { continue };
            if !is_public(&f.vis) || !matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_))) {
                continue;
            }
            let rust = f.sig.ident.to_string();
            let (python, sig) = self.signature(&f.sig, &f.attrs, rust, Some(&path));
            if let Some(s) = layer.structs.get_mut(&path) {
                if doc_python(&f.attrs).is_some() || !s.methods.contains_key(&python) {
                    s.methods.insert(python, sig);
                }
            }
        }
    }
}
