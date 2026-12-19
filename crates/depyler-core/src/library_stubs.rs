//! Types of a library Depyler has no mapping for, read from its `.pyi` stubs.
//!
//! A class keeps its public Python path as its Rust path, so `pygame.Surface`
//! is `pygame::Surface`. Anything the stubs do not state plainly stays unknown.

use crate::hir::Type;
use rustpython_ast::{Constant, Expr, Operator, Stmt, Suite};
use rustpython_parser::Parse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What the stubs say. Functions and constructors are keyed by dotted Python
/// path, methods by `rust::Class.method` and fields by `rust::Class.field`.
#[derive(Default, Debug)]
pub(crate) struct LibraryStubs {
    pub libraries: HashSet<String>,
    pub classes: HashSet<String>,
    pub returns: HashMap<String, Type>,
    pub fields: HashMap<String, Type>,
}

/// One stub file and the names it can use, each as (module, class)
struct StubFile {
    module: String,
    body: Suite,
    names: HashMap<String, (String, String)>,
}

impl LibraryStubs {
    /// Read the stubs of every imported library that has them under `dir`
    pub fn load<'a>(dir: &Path, imports: impl Iterator<Item = &'a str>) -> Self {
        let mut stubs = Self::default();
        for library in imports {
            let files = read_package(&dir.join(library), library);
            if !files.is_empty() && stubs.libraries.insert(library.to_string()) {
                stubs.add_library(library, &files);
            }
        }
        stubs
    }

    fn add_library(&mut self, library: &str, files: &[StubFile]) {
        // Names the package root re-exports are public as `library.Name`
        let public: HashMap<(String, String), String> = files
            .iter()
            .find(|f| f.module.is_empty())
            .map(|root| root.names.iter().map(|(n, at)| (at.clone(), n.clone())).collect())
            .unwrap_or_default();
        let rust_path = |at: &(String, String)| match public.get(at) {
            Some(name) => format!("{library}::{name}"),
            None if at.0.is_empty() => format!("{library}::{}", at.1),
            None => format!("{library}::{}::{}", at.0, at.1),
        };
        for file in files {
            let resolve = |name: &str| file.names.get(name).map(&rust_path);
            let prefix = match file.module.as_str() {
                "" => library.to_string(),
                module => format!("{library}.{module}"),
            };
            for stmt in &file.body {
                match stmt {
                    Stmt::FunctionDef(f) => {
                        let ty = annotation(f.returns.as_deref(), &resolve);
                        self.add_return(format!("{prefix}.{}", f.name), ty);
                    }
                    Stmt::ClassDef(class) => {
                        let at = (file.module.clone(), class.name.to_string());
                        let rust = rust_path(&at);
                        let made = Type::Custom(rust.clone());
                        self.add_return(format!("{prefix}.{}", class.name), made.clone());
                        if let Some(name) = public.get(&at) {
                            self.add_return(format!("{library}.{name}"), made);
                        }
                        self.add_members(&rust, &class.body, &resolve);
                        self.classes.insert(rust);
                    }
                    _ => {}
                }
            }
        }
        self.add_reexported_functions(library, files);
    }

    fn add_members(
        &mut self,
        class: &str,
        body: &[Stmt],
        resolve: &dyn Fn(&str) -> Option<String>,
    ) {
        for stmt in body {
            match stmt {
                Stmt::FunctionDef(f) => {
                    let ty = annotation(f.returns.as_deref(), resolve);
                    let property = f.decorator_list.iter().any(|d| name_of(d) == Some("property"));
                    let key = format!("{class}.{}", f.name);
                    if property {
                        self.fields.entry(key).or_insert(ty);
                    } else {
                        self.add_return(key, ty);
                    }
                }
                Stmt::AnnAssign(field) => {
                    if let Some(name) = name_of(&field.target) {
                        let ty = annotation(Some(&field.annotation), resolve);
                        self.fields.entry(format!("{class}.{name}")).or_insert(ty);
                    }
                }
                _ => {}
            }
        }
    }

    /// The first overload that states a type wins
    fn add_return(&mut self, key: String, ty: Type) {
        let slot = self.returns.entry(key).or_insert(Type::Unknown);
        if *slot == Type::Unknown {
            *slot = ty;
        }
    }

    /// `from .draw import rect` in the root also makes `library.rect`
    fn add_reexported_functions(&mut self, library: &str, files: &[StubFile]) {
        let Some(root) = files.iter().find(|f| f.module.is_empty()) else { return };
        for (name, (module, original)) in &root.names {
            if let Some(ty) = self.returns.get(&format!("{library}.{module}.{original}")) {
                self.add_return(format!("{library}.{name}"), ty.clone());
            }
        }
    }
}

fn read_package(dir: &Path, library: &str) -> Vec<StubFile> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "pyi"))
        .collect();
    paths.sort();
    paths.iter().filter_map(|path| read_stub(path, library)).collect()
}

fn read_stub(path: &Path, library: &str) -> Option<StubFile> {
    let stem = path.file_stem()?.to_str()?;
    let module = if stem == "__init__" { String::new() } else { stem.to_string() };
    let body = Suite::parse(&std::fs::read_to_string(path).ok()?, stem).ok()?;
    let mut names = HashMap::new();
    for stmt in &body {
        match stmt {
            Stmt::ClassDef(class) => {
                let name = class.name.to_string();
                names.insert(name.clone(), (module.clone(), name));
            }
            Stmt::ImportFrom(import) => {
                let level = import.level.as_ref().map_or(0, |l| l.to_u32());
                let from = import.module.as_deref().unwrap_or("");
                let inside = match from.strip_prefix(library) {
                    Some(rest) if rest.starts_with('.') => &rest[1..],
                    _ if level > 0 => from,
                    _ => continue,
                };
                for alias in &import.names {
                    let name = alias.asname.as_ref().unwrap_or(&alias.name).to_string();
                    if !inside.is_empty() {
                        names.insert(name, (inside.to_string(), alias.name.to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    Some(StubFile { module, body, names })
}

fn name_of(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name(name) => Some(name.id.as_str()),
        _ => None,
    }
}

/// The type an annotation states, or `Unknown`
fn annotation(expr: Option<&Expr>, resolve: &dyn Fn(&str) -> Option<String>) -> Type {
    let Some(expr) = expr else { return Type::Unknown };
    match expr {
        Expr::Name(name) => match name.id.as_str() {
            "int" => Type::Int,
            "float" => Type::Float,
            "bool" => Type::Bool,
            "str" => Type::String,
            other => resolve(other).map_or(Type::Unknown, Type::Custom),
        },
        Expr::Constant(c) => match &c.value {
            Constant::None => Type::None,
            // A quoted annotation such as "Surface"
            Constant::Str(name) => resolve(name).map_or(Type::Unknown, Type::Custom),
            _ => Type::Unknown,
        },
        Expr::Subscript(s) => match (name_of(&s.value), annotation(Some(&s.slice), resolve)) {
            (Some("list" | "List"), item) if item != Type::Unknown => Type::List(Box::new(item)),
            _ => Type::Unknown,
        },
        Expr::BinOp(b) if matches!(b.op, Operator::BitOr) => {
            let sides = (annotation(Some(&b.left), resolve), annotation(Some(&b.right), resolve));
            match sides {
                (Type::None, t) | (t, Type::None) if t != Type::Unknown => {
                    Type::Optional(Box::new(t))
                }
                _ => Type::Unknown,
            }
        }
        _ => Type::Unknown,
    }
}
