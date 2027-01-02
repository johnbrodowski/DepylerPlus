//! The support code written into every converted program as `mod py`.
//! It is also compiled here so mistakes in it show up in this crate.
include!("core.rs");
include!("bytes.rs");
include!("unicode.rs");
pub mod argparse;
pub mod chance;
pub mod codecs;
pub mod dates;
pub mod extra;
pub mod files;
pub mod folders;
pub mod hashes;
pub mod heap;
pub mod json;
pub mod logging;
pub mod net;
pub mod process;
pub mod regex;
pub mod server;
pub mod sqlite;
pub mod system;
pub mod thread;
pub mod tls;
pub mod tools;
pub mod urls;
pub mod web;

/// Whether this names one of Python's built-in exceptions
pub fn is_exception(name: &str) -> bool {
    name == "BaseException" || EXCEPTIONS.iter().any(|(n, _)| *n == name)
}
/// The built-in exception another is directly based on
pub fn exception_parent(name: &str) -> Option<&'static str> {
    EXCEPTIONS.iter().find(|(n, _)| *n == name).map(|(_, parent)| *parent)
}
/// Whether one built-in exception is a kind of another
pub fn exception_is(name: &str, wanted: &str) -> bool {
    builtin_exc_is(EXCEPTIONS.iter().find(|(n, _)| *n == name).map_or("BaseException", |(n, _)| *n), wanted)
}
