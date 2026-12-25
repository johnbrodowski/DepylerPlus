//! Each program is converted, built with `rustc` and run. It has to print
//! exactly what Python prints, which is what the `.out` file beside it holds.
use std::path::{Path, PathBuf};
use std::process::Command;

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

fn work(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("work folder");
    dir
}

fn rustc(args: &[&std::ffi::OsStr]) {
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let out = Command::new(compiler)
        .args(["--edition", "2021", "-A", "warnings", "-C", "debuginfo=0", "-C", "overflow-checks=on"])
        .args(args)
        .output()
        .expect("rustc runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Build the converted program, run it in its own folder and give what it printed
fn run(dir: &Path, code: &str, links: &[&std::ffi::OsStr]) -> String {
    let (source, program) = (dir.join("program.rs"), dir.join(format!("program{}", std::env::consts::EXE_SUFFIX)));
    std::fs::write(&source, code).expect("source written");
    let mut args = vec![source.as_os_str(), "-o".as_ref(), program.as_os_str()];
    args.extend_from_slice(links);
    rustc(&args);
    let out = Command::new(&program).current_dir(dir).output().expect("program runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

fn same_as_python(name: &str) {
    let base = tests().join("programs").join(name);
    let made = depyler_engine::convert(&read(&base.with_extension("py")), None).expect("converts");
    assert_eq!(run(&work(name), &made.code, &[]), read(&base.with_extension("out")));
}

macro_rules! programs {
    ($($name:ident)*) => {$(
        #[test]
        fn $name() {
            same_as_python(stringify!($name));
        }
    )*};
}

programs! {
    p01_shared_object p02_shared_list p03_subclasses p04_exceptions p05_any_value
    p06_optional_and_or p07_floats p08_closure p09_dict_groups p10_enum_dataclass
    p11_generators p12_generator_errors p13_class_values p14_override_defaults
    p15_base_calls_subclass p16_small_things p17_class_values_by_subclass
    p18_lazy p19_lazy_values p20_class_formatting p21_heapq p22_iterators_kept
}

#[test]
fn calls_into_a_stand_in_library() {
    let folder = tests().join("library");
    let dir = work("library");
    let made = depyler_engine::convert(&read(&folder.join("program.py")), Some(&folder)).expect("converts");
    assert_eq!(made.library.as_ref().map(|(name, _)| name.as_str()), Some("toy"));
    let library = dir.join("libtoy.rlib");
    let source = folder.join("toy/src/lib.rs");
    rustc(&["--crate-type".as_ref(), "rlib".as_ref(), "--crate-name".as_ref(), "toy".as_ref(), source.as_os_str(), "-o".as_ref(), library.as_os_str()]);
    let mut link = std::ffi::OsString::from("toy=");
    link.push(&library);
    assert_eq!(run(&dir, &made.code, &["--extern".as_ref(), &link]), read(&folder.join("program.out")));

    made.write(&folder.join("program.py"), &dir.join("program.rs")).expect("written");
    let manifest = read(&dir.join("Cargo.toml"));
    assert!(manifest.contains("toy = { path = ") && manifest.contains("overflow-checks = true"), "{manifest}");
}

fn refusal(source: &str) -> String {
    match depyler_engine::convert(source, None) {
        Ok(_) => panic!("converted: {source}"),
        Err(problem) => problem.to_string(),
    }
}

#[test]
fn leaves_a_module_with_nothing_to_run_to_the_previous_engine() {
    assert!(refusal("def add(a, b):\n    return a + b\n").contains("nothing to run"));
}

#[test]
fn says_what_it_does_not_support_and_where() {
    let said = refusal("import collections\n\nprint(collections.Counter('aa'))\n");
    assert!(said.starts_with("line 3: ") && said.contains("Counter"), "{said}");
}
