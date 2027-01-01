//! `depyler-engine` — interactive when run with no arguments, or
//! `depyler-engine [transpile] program.py [-o program.rs]`
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.is_empty() {
        return run_interactive();
    }
    if matches!(raw_args[0].as_str(), "-h" | "--help") {
        print_usage();
        return ExitCode::SUCCESS;
    }

    let mut args = raw_args.into_iter().peekable();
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
        print_usage();
        return ExitCode::from(2);
    };
    let output = output.unwrap_or_else(|| input.strip_suffix(".py").unwrap_or(&input).to_string() + ".rs");
    let libraries = find_libraries();
    let done = depyler_engine::convert_file(Path::new(&input), libraries.as_deref())
        .map_err(|e| e.to_string())
        .and_then(|made| {
            if !made.missing.is_empty() {
                eprintln!("{input}: note: these will not be there when it runs, so it does what it has for that case: {}", made.missing.join(", "));
            }
            made.write(Path::new(&input), Path::new(&output)).map_err(|e| e.to_string())
        });
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{input}: cannot convert: {problem}");
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    println!("DepylerPlus — Python to Standalone Rust Transpiler");
    println!();
    println!("Usage:");
    println!("  depyler-engine                                      Launch interactive mode");
    println!("  depyler-engine [transpile] program.py [-o out.rs]   Transpile a file directly");
}

fn find_libraries() -> Option<PathBuf> {
    if let Some(env) = std::env::var_os("DEPYLER_LAYERS") {
        let p = PathBuf::from(env);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("libraries");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("libraries");
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

struct Toolchain {
    rustc: PathBuf,
    cargo: Option<PathBuf>,
    rustup_home: Option<PathBuf>,
    cargo_home: Option<PathBuf>,
}

fn find_toolchain() -> Option<Toolchain> {
    let exe_name = |base: &str| {
        if cfg!(windows) {
            format!("{base}.exe")
        } else {
            base.to_string()
        }
    };

    // 1. Check PATH directly
    if Command::new("rustc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        let cargo = Command::new("cargo")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
            .then(|| PathBuf::from("cargo"));
        return Some(Toolchain {
            rustc: PathBuf::from("rustc"),
            cargo,
            rustup_home: None,
            cargo_home: None,
        });
    }

    // 2. Check common Windows / Unix toolchain locations
    let mut candidates: Vec<(PathBuf, Option<PathBuf>, Option<PathBuf>)> = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        candidates.push((home.join(".cargo").join("bin"), None, None));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let cc_rust = PathBuf::from(local).join("CodeCompilers").join("toolchains").join("rust").join("default");
        let ch = cc_rust.join("cargo");
        let rh = cc_rust.join("rustup");
        candidates.push((ch.join("bin"), Some(rh), Some(ch)));
    }

    for (bin_dir, rustup_home, cargo_home) in candidates {
        let rustc = bin_dir.join(exe_name("rustc"));
        if rustc.is_file() {
            let cargo_path = bin_dir.join(exe_name("cargo"));
            let cargo = cargo_path.is_file().then_some(cargo_path);
            return Some(Toolchain { rustc, cargo, rustup_home, cargo_home });
        }
    }
    None
}

fn prompt_line(prompt: &str) -> Option<String> {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut buf = String::new();
    match io::stdin().read_line(&mut buf) {
        Ok(0) => None, // EOF
        Ok(_) => Some(buf.trim().to_string()),
        Err(_) => None,
    }
}

fn clean_path_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

struct PyCandidate {
    path: PathBuf,
    display: String,
    is_entry: bool,
    score: u8,
}

fn discover_python_files(dir: &Path) -> Vec<PyCandidate> {
    let skip_dirs = ["__pycache__", ".git", ".venv", "venv", "node_modules", "target", "depyler_out"];
    let mut files = Vec::new();
    collect_py(dir, dir, 0, &skip_dirs, &mut files);

    let mut candidates: Vec<PyCandidate> = files
        .into_iter()
        .map(|path| {
            let rel = path.strip_prefix(dir).unwrap_or(&path);
            let display = rel.to_string_lossy().replace('\\', "/");
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            let has_main_guard = content.contains("__name__") && content.contains("__main__");
            let is_named_entry = matches!(file_name, "main.py" | "app.py" | "cli.py" | "run.py" | "__main__.py");
            let is_top_level = rel.components().count() == 1;
            let is_entry = has_main_guard || is_named_entry;
            let mut score: u8 = 0;
            if has_main_guard {
                score += 4;
            }
            if is_named_entry {
                score += 3;
            }
            if is_top_level {
                score += 2;
            }
            if file_name == "__init__.py" || file_name.starts_with("test_") {
                score = score.saturating_sub(2);
            }
            PyCandidate { path, display, is_entry, score }
        })
        .collect();

    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.display.cmp(&b.display)));
    candidates
}

fn collect_py(root: &Path, dir: &Path, depth: usize, skip_dirs: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 2 {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !name.starts_with('.') && !skip_dirs.contains(&name) {
                    collect_py(root, &path, depth + 1, skip_dirs, out);
                }
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("py") {
            out.push(path);
        }
    }
}

fn run_interactive() -> ExitCode {
    let libraries = find_libraries();
    let toolchain = find_toolchain();

    println!("============================================================");
    println!("  DepylerPlus — Python to Standalone Rust Transpiler");
    println!("============================================================");
    if let Some(ref tc) = toolchain {
        println!("  Rust compiler : ready ({})", tc.rustc.display());
    } else {
        println!("  Rust compiler : not found (will generate .rs + Cargo.toml)");
    }
    if let Some(ref lib) = libraries {
        println!("  Library layer : {}", lib.display());
    }
    println!();
    println!("  Tip: Paste or drag-and-drop a Python file or project folder.");
    println!("       Type 'q' to quit.");
    println!();

    loop {
        let Some(raw) = prompt_line("Python file or project folder> ") else {
            println!();
            return ExitCode::SUCCESS;
        };
        let cleaned = clean_path_input(&raw);
        if cleaned.is_empty() {
            continue;
        }
        if matches!(cleaned.to_ascii_lowercase().as_str(), "q" | "quit" | "exit") {
            println!("Goodbye!");
            return ExitCode::SUCCESS;
        }

        let target = PathBuf::from(&cleaned);
        if !target.exists() {
            println!("  Not found: {}", target.display());
            println!("  Check the path and try again.\n");
            continue;
        }

        let (entry_file, default_out_dir) = if target.is_file() {
            let parent = target.parent().unwrap_or_else(|| Path::new("."));
            (target.clone(), parent.join("depyler_out"))
        } else {
            let candidates = discover_python_files(&target);
            if candidates.is_empty() {
                println!("  No .py files found in {}\n", target.display());
                continue;
            }
            let chosen = if candidates.len() == 1 {
                println!("  Found: {}", candidates[0].display);
                candidates[0].path.clone()
            } else {
                println!("\n  Found {} Python files in {}:", candidates.len(), target.display());
                let show = candidates.len().min(20);
                for (idx, c) in candidates.iter().take(show).enumerate() {
                    let tag = if c.is_entry { " [entry point]" } else { "" };
                    println!("    {:>2}. {}{}", idx + 1, c.display, tag);
                }
                if candidates.len() > show {
                    println!("    ... and {} more", candidates.len() - show);
                }
                let Some(pick) = prompt_line("\n  Select entry file [1]: ") else {
                    return ExitCode::SUCCESS;
                };
                let index = if pick.is_empty() {
                    1
                } else {
                    match pick.parse::<usize>() {
                        Ok(n) if n >= 1 && n <= candidates.len() => n,
                        _ => {
                            println!("  Invalid selection.\n");
                            continue;
                        }
                    }
                };
                candidates[index - 1].path.clone()
            };
            (chosen, target.join("depyler_out"))
        };

        let stem = entry_file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("program");
        let out_prompt = format!("  Output folder [{}]: ", default_out_dir.display());
        let Some(out_raw) = prompt_line(&out_prompt) else {
            return ExitCode::SUCCESS;
        };
        let out_dir = if out_raw.is_empty() {
            default_out_dir
        } else {
            PathBuf::from(clean_path_input(&out_raw))
        };

        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            println!("  Could not create output folder {}: {e}\n", out_dir.display());
            continue;
        }
        let rs_path = out_dir.join(format!("{stem}.rs"));

        println!("\n  [1/2] Transpiling {} ...", entry_file.display());
        let t0 = Instant::now();
        let made = match depyler_engine::convert_file(&entry_file, libraries.as_deref()) {
            Ok(m) => m,
            Err(problem) => {
                println!("  Transpile stopped: {problem}\n");
                continue;
            }
        };
        let transpile_secs = t0.elapsed().as_secs_f64();
        let rust_lines = made.code.lines().count();

        if let Err(e) = made.write(&entry_file, &rs_path) {
            println!("  Could not write {}: {e}\n", rs_path.display());
            continue;
        }
        println!(
            "  Done in {:.2}s -> {} ({} lines of Rust + Cargo.toml)",
            transpile_secs,
            rs_path.display(),
            rust_lines
        );

        if let Some(ref tc) = toolchain {
            let Some(ans) = prompt_line("  [2/2] Compile to standalone native binary? [Y/n]: ") else {
                return ExitCode::SUCCESS;
            };
            let compile = ans.is_empty() || ans.to_ascii_lowercase().starts_with('y');
            if compile {
                compile_output(tc, &made, &rs_path, &out_dir, stem);
            }
        } else {
            println!("  [2/2] Rust compiler not installed — install Rust from https://rustup.rs to compile .rs into a native binary.");
        }
        println!();
    }
}

fn compile_output(
    tc: &Toolchain,
    made: &depyler_engine::Converted,
    rs_path: &Path,
    out_dir: &Path,
    stem: &str,
) {
    let t1 = Instant::now();
    if made.library.is_some() {
        let Some(ref cargo) = tc.cargo else {
            println!("  Stand-in library requires `cargo` to compile, which was not found.");
            return;
        };
        println!("  Compiling with cargo build --release (stand-in library detected)...");
        let mut cmd = Command::new(cargo);
        cmd.args(["build", "--release"]).current_dir(out_dir);
        apply_toolchain_env(&mut cmd, tc);
        match cmd.output() {
            Ok(out) if out.status.success() => {
                let secs = t1.elapsed().as_secs_f64();
                let bin_name = if cfg!(windows) { format!("{stem}.exe") } else { stem.to_string() };
                let exe_path = out_dir.join("target").join("release").join(bin_name);
                print_compile_success(secs, &exe_path);
            }
            Ok(out) => {
                println!("  Cargo build failed:\n{}", String::from_utf8_lossy(&out.stderr));
            }
            Err(e) => println!("  Could not run cargo: {e}"),
        }
    } else {
        let bin_name = if cfg!(windows) { format!("{stem}.exe") } else { stem.to_string() };
        let exe_path = out_dir.join(bin_name);
        println!("  Compiling with rustc -O -C overflow-checks=on ...");
        let mut cmd = Command::new(&tc.rustc);
        cmd.args(["-O", "-C", "overflow-checks=on", "--edition", "2021"])
            .arg(rs_path)
            .arg("-o")
            .arg(&exe_path);
        apply_toolchain_env(&mut cmd, tc);
        match cmd.output() {
            Ok(out) if out.status.success() => {
                print_compile_success(t1.elapsed().as_secs_f64(), &exe_path);
            }
            Ok(out) => {
                println!("  rustc failed:\n{}", String::from_utf8_lossy(&out.stderr));
            }
            Err(e) => println!("  Could not run rustc: {e}"),
        }
    }
}

fn apply_toolchain_env(cmd: &mut Command, tc: &Toolchain) {
    if let Some(ref rh) = tc.rustup_home {
        cmd.env("RUSTUP_HOME", rh);
    }
    if let Some(ref ch) = tc.cargo_home {
        cmd.env("CARGO_HOME", ch);
    }
}

fn print_compile_success(secs: f64, exe_path: &Path) {
    let size_str = std::fs::metadata(exe_path)
        .map(|m| {
            let kb = m.len() as f64 / 1024.0;
            if kb >= 1024.0 {
                format!("{:.2} MB", kb / 1024.0)
            } else {
                format!("{:.0} KB", kb)
            }
        })
        .unwrap_or_else(|_| "ready".to_string());
    println!("  Compiled in {:.2}s -> {} ({})", secs, exe_path.display(), size_str);
}
