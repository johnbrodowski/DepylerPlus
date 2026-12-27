//! The order Python looks through a class's parents (C3), and which parents it
//! lets one class have together.

/// One class in a method resolution order. `object`, at the end of every
/// order, is left out
#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    User(usize),
    Builtin(String),
}

/// Merge the parents' own orders with the order they are written in. `None`
/// where Python raises "Cannot create a consistent method resolution order"
pub fn merge(mut orders: Vec<Vec<Entry>>) -> Option<Vec<Entry>> {
    let mut out = Vec::new();
    loop {
        orders.retain(|o| !o.is_empty());
        if orders.is_empty() {
            return Some(out);
        }
        let next = orders.iter().map(|o| o[0].clone()).find(|head| !orders.iter().any(|o| o[1..].contains(head)))?;
        for o in &mut orders {
            if o.first() == Some(&next) {
                o.remove(0);
            }
        }
        out.push(next);
    }
}

/// The order of a base that is not one of the program's classes
pub fn builtin(name: &str) -> Vec<Entry> {
    let one = |n: &str| Entry::Builtin(n.to_string());
    match name {
        "object" => Vec::new(),
        "IntEnum" => ["IntEnum", "int", "Enum"].iter().map(|n| one(n)).collect(),
        "StreamRequestHandler" => ["StreamRequestHandler", "BaseRequestHandler"].iter().map(|n| one(n)).collect(),
        _ => {
            let mut out = vec![one(name)];
            let mut at = name;
            while let Some(parent) = crate::runtime::exception_parent(at) {
                out.push(one(parent));
                at = parent;
            }
            out
        }
    }
}

/// Whether a built-in class has an attribute of this name of its own, which
/// hides one in a class that comes after it
pub fn defines(builtin: &str, name: &str) -> bool {
    match builtin {
        "Thread" => matches!(name, "__init__" | "__repr__" | "run" | "start" | "join" | "is_alive"),
        "BaseRequestHandler" | "StreamRequestHandler" => matches!(name, "__init__" | "setup" | "handle" | "finish"),
        _ => crate::runtime::is_exception(builtin) && matches!(name, "__init__" | "__str__" | "__repr__"),
    }
}

/// What `str`, `int`, `dict`, `list` and `tuple` have. Their methods are not
/// looked up through the order, so a class after one of them may not use these
pub fn data_type_has(builtin: &str, name: &str) -> bool {
    const EVERY: &[&str] = &["__repr__", "__eq__", "__ne__", "__lt__", "__le__", "__gt__", "__ge__", "__hash__"];
    let own: &[&str] = match builtin {
        "str" => &[
            "__str__", "__len__", "__getitem__", "__contains__", "__iter__", "__add__", "__mul__", "__rmul__", "__mod__", "__format__",
            "capitalize", "casefold", "center", "count", "encode", "endswith", "expandtabs", "find", "format", "format_map", "index",
            "isalnum", "isalpha", "isascii", "isdecimal", "isdigit", "isidentifier", "islower", "isnumeric", "isprintable", "isspace",
            "istitle", "isupper", "join", "ljust", "lower", "lstrip", "maketrans", "partition", "removeprefix", "removesuffix",
            "replace", "rfind", "rindex", "rjust", "rpartition", "rsplit", "rstrip", "split", "splitlines", "startswith", "strip",
            "swapcase", "title", "translate", "upper", "zfill",
        ],
        "int" => &[
            "__format__", "__add__", "__sub__", "__mul__", "__truediv__", "__floordiv__", "__mod__", "__pow__", "__neg__", "__pos__",
            "__abs__", "__bool__", "__int__", "__float__", "__index__", "__and__", "__or__", "__xor__", "__lshift__", "__rshift__",
            "__radd__", "__rsub__", "__rmul__", "bit_length", "bit_count", "to_bytes", "from_bytes", "conjugate", "real", "imag",
            "numerator", "denominator", "as_integer_ratio", "is_integer",
        ],
        "dict" => &[
            "__init__", "__len__", "__getitem__", "__setitem__", "__delitem__", "__contains__", "__iter__", "__reversed__", "__or__",
            "__ior__", "clear", "copy", "fromkeys", "get", "items", "keys", "pop", "popitem", "setdefault", "update", "values",
        ],
        "list" => &[
            "__init__", "__len__", "__getitem__", "__setitem__", "__delitem__", "__contains__", "__iter__", "__reversed__", "__add__",
            "__iadd__", "__mul__", "__imul__", "__rmul__", "append", "clear", "copy", "count", "extend", "index", "insert", "pop",
            "remove", "reverse", "sort",
        ],
        "tuple" => &["__len__", "__getitem__", "__contains__", "__iter__", "__add__", "__mul__", "__rmul__", "count", "index"],
        _ => return false,
    };
    EVERY.contains(&name) || own.contains(&name)
}

/// The part of an instance's memory a built-in base fixes; `None` if it fixes
/// none. Two classes with different layouts cannot be combined unless one
/// layout extends the other
fn layout(name: &str) -> Option<&str> {
    const OWN: &[&str] = &[
        "OSError", "SyntaxError", "UnicodeDecodeError", "UnicodeEncodeError", "UnicodeTranslateError", "SystemExit",
        "ImportError", "StopIteration", "NameError", "AttributeError",
    ];
    match name {
        "str" | "int" | "dict" | "list" | "tuple" => Some(name),
        _ if crate::runtime::is_exception(name) => {
            let mut at = name;
            loop {
                if OWN.contains(&at) {
                    return Some(at);
                }
                match crate::runtime::exception_parent(at) {
                    Some(parent) => at = parent,
                    None => return Some("BaseException"),
                }
            }
        }
        _ => None,
    }
}

/// Python's "multiple bases have instance lay-out conflict"
pub fn layouts_conflict(order: &[Entry]) -> bool {
    let layouts: Vec<&str> = order
        .iter()
        .filter_map(|e| match e {
            Entry::Builtin(n) => layout(n),
            Entry::User(_) => None,
        })
        .collect();
    let extends = |a: &str, b: &str| a == b || b == "BaseException" && crate::runtime::is_exception(a);
    layouts.iter().any(|a| layouts.iter().any(|b| !extends(a, b) && !extends(b, a)))
}
