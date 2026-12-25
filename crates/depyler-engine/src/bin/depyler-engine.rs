//! `depyler-engine [transpile] program.py [-o program.rs]`
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "transpile") {
        args.next();
    }
    let (mut input, mut output) = (None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" | "--output" => output = args.next(),
            _ => input = Some(arg),
        }
    }
    let Some(input) = input else {
        eprintln!("usage: depyler-engine [transpile] program.py [-o program.rs]");
        return ExitCode::from(2);
    };
    let output = output.unwrap_or_else(|| input.strip_suffix(".py").unwrap_or(&input).to_string() + ".rs");
    let libraries = std::env::var_os("DEPYLER_LAYERS").map(PathBuf::from);
    let done = std::fs::read_to_string(&input)
        .map_err(|e| e.to_string())
        .and_then(|source| depyler_engine::convert(&source, libraries.as_deref()).map_err(|e| e.to_string()))
        .and_then(|made| made.write(Path::new(&input), Path::new(&output)).map_err(|e| e.to_string()));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{input}: cannot convert: {problem}");
            ExitCode::FAILURE
        }
    }
}
