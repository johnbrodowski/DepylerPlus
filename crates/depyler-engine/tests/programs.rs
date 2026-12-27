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

/// Build the converted program and run it in its own folder
fn build(dir: &Path, code: &str, links: &[&std::ffi::OsStr]) -> std::process::Output {
    let (source, program) = (dir.join("program.rs"), dir.join(format!("program{}", std::env::consts::EXE_SUFFIX)));
    std::fs::write(&source, code).expect("source written");
    let mut args = vec![source.as_os_str(), "-o".as_ref(), program.as_os_str()];
    args.extend_from_slice(links);
    rustc(&args);
    Command::new(&program).current_dir(dir).output().expect("program runs")
}

/// What the converted program printed
fn run(dir: &Path, code: &str, links: &[&std::ffi::OsStr]) -> String {
    let out = build(dir, code, links);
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
    p18_lazy p19_lazy_values p20_class_formatting p21_heapq p22_iterators_kept p23_big_shifts
}

/// Python's whole numbers have no limit and these have 64 bits, so each of
/// these has to stop with `OverflowError` rather than print a wrong number
#[test]
fn a_number_beyond_64_bits_stops_the_program() {
    let cases = [
        ("shift", "def f(a: int, b: int) -> int:\n    return a << b\nprint(f(1, 63))\n"),
        ("shift_far", "def f(a: int, b: int) -> int:\n    return a << b\nprint(f(3, 200))\n"),
        ("shift_negative", "x = -3\nx <<= 62\nprint(x)\n"),
        ("shift_constant", "limit = 1 << 63\nprint(limit > 0)\n"),
        ("shift_any", "items = [1, \"a\"]\nprint(items[0] << 64)\n"),
        // worked out in decimals, each of these would give a wrong answer
        ("part_compared", "def f(x: float) -> None:\n    print(x == (1 << 64) + 1)\nf(18446744073709551616.0)\n"),
        ("part_remainder", "z: float = ((1 << 64) + 1) % 10\nprint(z)\n"),
        ("part_floor", "import math\nprint(math.floor((1 << 63) + 1000))\n"),
        ("part_beside_a_number", "def f(n: int) -> float:\n    return (n + 2 ** 64) % 2 ** 64\nprint(f(5))\n"),
        ("two_slots", "y = 0\nx = 1.5\nx = y = 1 << 63\nprint(x, y)\n"),
        ("two_slots_apart", "d = 0\nb = 1.5\na, b = c, d = 0, 1 << 63\nprint(d - 1)\n"),
        ("from_float", "x = 9.25e18\nprint(int(x))\n"),
        ("from_float_low", "x = -9.25e18\nprint(int(x))\n"),
    ];
    for (name, source) in cases {
        let made = depyler_engine::convert(source, None).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let out = build(&work(name), &made.code, &[]);
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && errors.contains("OverflowError"), "{name}: {out:?}");
    }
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
