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

/// Standard input is read by `input()` and through `sys.stdin`, in turn. What it
/// should print was taken from Python 3.12
#[test]
fn reads_standard_input_a_line_at_a_time() {
    use std::io::Write;
    let source = "import sys\nprint(input())\nprint(repr(sys.stdin.readline()))\nfor line in sys.stdin:\n    print(repr(line))\n    break\nprint(repr(sys.stdin.read()), repr(sys.stdin.readline()))\n";
    let made = depyler_engine::convert(source, None).expect("converts");
    let dir = work("standard_input");
    build(&dir, &made.code, &[]);
    let program = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    let mut child = Command::new(program)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("program starts");
    child.stdin.take().expect("its input").write_all(b"a\r\nb\nc\r\nd\nlast").expect("input written");
    let out = child.wait_with_output().expect("program ends");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), "a\n'b\\n'\n'c\\n'\n'd\\nlast' ''\n");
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
    p18_lazy p19_lazy_values p20_class_formatting p21_heapq p22_iterators_kept p23_big_shifts p24_bytes
    p25_plain_library p26_bytes_untyped p27_stdlib_wider p28_network p29_sockets
    p30_socket_review p31_os_errors p32_shared_unknown p33_alias_review p34_threads p35_socketserver p36_thread_edges p37_callables p38_mixed_callables p39_library_shapes p40_abstract_and_hash
    p41_several_parents p42_context_managers p43_module_decorators p44_inner_classes p45_class_methods p46_attributes_never_set p47_shared_attributes p48_class_kept_untyped p49_overridden_statics
    p50_unused_special_methods p51_one_name_many_kinds p52_classes_as_values p53_harmless_extras p54_report_script_shapes p55_report_tables p56_stored_methods p57_binary_tables p58_command_lines p59_argument_values p60_file_positions p61_worked_out_formats p62_files_in_steps p63_data_pieces p64_one_step_at_a_time p65_operators_found_late p66_counting p67_defined_again p68_json_separators p69_missing_libraries p70_what_never_runs p71_hashlib p72_path_parents p73_json_default p74_review_hashlib p75_half_an_import p76_half_an_import_unused p77_environ p78_other_programs p79_dates_and_zones p80_seeded_random p81_folders p82_small_gaps p83_extra_names p84_no_hash p85_short_names p86_json_escapes p87_computer_and_copies p88_paths_of_any_type p89_json_from_bytes p90_looking_behind p91_types_asked_about p92_database p93_spread_and_renamed p94_database_in_use p95_web_addresses p96_web_requests p97_kept_answers p98_caches_and_enums p109_subcommands p110_deep_copies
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

/// Python never copies a list, set, deque or generator that is passed on. Where
/// the converted program would have to, it stops before going on with the copy
#[test]
fn a_shared_value_is_never_copied() {
    let cases = [
        (
            "generator_kept",
            "def use(xs: list[int]) -> None:\n    print(sum(xs))\nsquares = (x * x for x in range(4))\nuse(squares)\nprint(list(squares))\n",
        ),
        (
            "generator_kept_as_iterator",
            "def walk(xs: list[int]) -> None:\n    for x in xs:\n        print(x)\n        break\ndef count():\n    yield 1\n    yield 2\ng = count()\nwalk(g)\nprint(next(g))\n",
        ),
    ];
    for (name, source) in cases {
        let made = depyler_engine::convert(source, None).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let out = build(&work(name), &made.code, &[]);
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && errors.contains("would have to be copied"), "{name}: {out:?}");
        assert!(out.stdout.is_empty(), "{name}: {out:?}");
    }
}

/// What the converted program could not do the way Python does is refused
#[test]
fn says_which_uses_of_bytes_it_does_not_support() {
    let cases = [
        ("x = b\"ab\"\nx = bytearray(x)\nprint(x)\n", "a bytearray where values"),
        ("x = b\"ab\"\nx[0] = 1\nprint(x)\n", "assigning into bytes"),
        ("print(\"a\" + b\"b\")\n", "str + bytes"),
        ("print(\"a\".encode(\"utf-16\"))\n", "utf-16"),
        ("print(b\"a\".decode(\"utf-8\", \"backslashreplace\"))\n", "backslashreplace"),
        ("import re\nprint(re.search(b\"a\", b\"cab\"))\n", "bytes pattern"),
        ("print(1, 2, sep=b\" \")\n", "sep or end"),
        ("with open(\"o\", \"wb\") as f:\n    f.write(\"ab\")\n", "str where bytes is expected"),
    ];
    for (source, about) in cases {
        let said = refusal(source);
        assert!(said.contains(about), "{source}: {said}");
    }
}

#[test]
fn says_which_uses_of_the_library_pieces_it_does_not_support() {
    let cases = [
        ("import struct\nprint(struct.pack(\"y\", 1.0))\n", "struct format \"y\""),
        ("import struct\nprint(struct.Struct(\"B\"))\n", "struct.Struct"),
        ("import base64\nprint(base64.b32encode(b\"a\"))\n", "base64.b32encode"),
        ("import textwrap\nprint(textwrap.fill(\"a b\", 1))\n", "textwrap.fill"),
        ("import logging\nlogging.basicConfig(filename=\"x\")\n", "logging option filename"),
        ("import logging\nlogging.basicConfig(format=\"%(asctime)s %(message)s\")\n", "asctime"),
        ("import logging\nlogging.getLogger().exception(\"a\")\n", "exception"),
        ("import logging\nlogging.error(\"a\", exc_info=True)\n", "keyword arguments for the logging call"),
        ("import logging\nprint(logging.StreamHandler())\n", "logging.StreamHandler"),
        ("import warnings\nwarnings.filterwarnings(\"ignore\", message=\"a\")\n", "message of a warnings filter"),
        ("from functools import partial\ndef f(a: int) -> int:\n    return a\nxs = [1]\nprint(partial(f, *xs)())\n", "partial with *"),
        ("from functools import partial\ndef f(a: int, b: int = 1) -> int:\n    return a + b\ng = partial(f)\nprint(g(1, 2))\n", "calling a function value"),
        ("from functools import total_ordering\n@total_ordering\nclass A:\n    pass\nprint(A())\n", "total_ordering"),
        ("from contextlib import suppress as quiet\nwith quiet(KeyError):\n    print(1)\n", "suppress under another name"),
    ];
    for (source, about) in cases {
        let said = refusal(source);
        assert!(said.contains(about), "{source}: {said}");
    }
}

/// With no logging configured, only warnings and errors are written, bare, to
/// standard error
#[test]
fn unconfigured_logging_writes_the_bare_message_to_stderr() {
    let source = "import logging\nlog = logging.getLogger(\"a\")\nlog.info(\"no\")\nlog.warning(\"bare %d\", 1)\nlogging.error(\"root\")\nlog.warning(\"then\")\nprint(\"out\")\n";
    let made = depyler_engine::convert(source, None).expect("converts");
    let out = build(&work("logging_bare"), &made.code, &[]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), "out\n");
    let errors = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
    assert_eq!(errors, "bare 1\nERROR:root:root\nWARNING:a:then\n");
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

/// The networking code links a system library, so only a program that uses
/// sockets gets it
#[test]
fn a_program_without_sockets_has_no_networking_code() {
    let made = depyler_engine::convert("print(1)\n", None).expect("converts");
    assert!(!made.code.contains("ws2_32") && !made.code.contains("mod net"), "networking code in a program without sockets");
    let made = depyler_engine::convert("import socket\nprint(socket.AF_INET)\n", None).expect("converts");
    assert!(made.code.contains("mod net"));
}

#[test]
fn says_which_uses_of_sockets_it_does_not_support() {
    let cases = [
        ("import socket\nsocket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n", "socket.SOCK_DGRAM"),
        ("import socket\nsocket.socket(socket.AF_INET6)\n", "socket.AF_INET6"),
        ("import socket\ns = socket.socket()\ns.sendto(b\"a\", (\"127.0.0.1\", 9))\n", "sendto"),
        ("import socket\ns = socket.socket()\nprint(s.recv(1, 2))\n", "socket.recv"),
        ("import socket\ns = socket.socket()\nprint(s.makefile())\n", "makefile"),
        ("import socket\nsocket.setdefaulttimeout(1.0)\n", "socket.setdefaulttimeout"),
        ("import socket\nprint(socket.gethostbyname(hostname=\"a\"))\n", "socket.gethostbyname"),
        ("import select\nprint(select.select([0], [], [], 0))\n", "select() on"),
        ("import select\nprint(select.poll())\n", "select.poll"),
        ("print(OSError(0, \"x\", None, 5))\n", "OSError with a winerror argument"),
        ("pair = (2, \"x\")\nprint(OSError(*pair))\n", "OSError made from *arguments"),
    ];
    for (source, about) in cases {
        let said = refusal(source);
        assert!(said.contains(about), "{source}: {said}");
    }
}

/// Code that is not needed is not put in, and above all nothing that talks to
/// other computers
#[test]
fn a_program_without_web_requests_has_no_web_code() {
    let made = depyler_engine::convert("from urllib.parse import quote\nprint(quote(\"a b\"))\n", None).expect("converts");
    assert!(made.code.contains("mod urls") && !made.code.contains("mod web") && !made.code.contains("mod tls"), "web code without a request");
    let made = depyler_engine::convert("print(1)\n", None).expect("converts");
    assert!(!made.code.contains("mod urls"), "code for addresses in a program without them");
}

#[test]
fn says_which_web_requests_it_does_not_support() {
    let cases = [
        ("urllib.request.urlopen(\"http://a\", context=None)", "urlopen"),
        ("urllib.request.urlretrieve(\"http://a\", \"b\")", "urlretrieve"),
        ("urllib.request.install_opener(urllib.request.build_opener())", "install_opener"),
        ("urllib.request.build_opener(urllib.request.HTTPCookieProcessor())", "anything but a ProxyHandler"),
        ("urllib.request.Request(\"http://a\", unverifiable=True)", "unverifiable"),
        ("print(urllib.parse.quote(\"a\", encoding=\"latin-1\"))", "quote"),
        ("print(urllib.parse.urlencode({}, quote_via=lambda *a: \"\"))", "quote_via"),
        ("urllib.request.urlopen(\"http://a\").headers.add_header(\"a\", \"b\")", "add_header"),
        ("print(urllib.parse.urldefrag(\"a#b\"))", "urldefrag"),
    ];
    for (line, about) in cases {
        let said = refusal(&format!("import urllib.parse\nimport urllib.request\n{line}\n"));
        assert!(said.contains(about), "{line}: {said}");
    }
}

#[test]
fn says_which_caches_it_does_not_support() {
    let cases = [
        ("@functools.lru_cache(maxsize=SIZE)\ndef f(n: int) -> int:\n    return n\nprint(f(1))\n", "a size that is worked out"),
        ("@functools.lru_cache\ndef f(n: int) -> int:\n    return n\nprint(f(1), f.cache_info())\n", "cache_info"),
        ("class K(str, enum.Enum):\n    A = 'a'\n    def __eq__(self, other: object) -> bool:\n        return True\nprint(K.A == 'b')\n", "an enum with its own __eq__"),
        ("class K(str, enum.Enum):\n    A = 1\nprint(K.A)\n", "whose values are of another type"),
    ];
    for (source, about) in cases {
        let said = refusal(&format!("import enum\nimport functools\nSIZE = 3\n{source}"));
        assert!(said.contains(about), "{source}: {said}");
    }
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
    let said = refusal("import collections\n\nprint(collections.UserList('aa'))\n");
    assert!(said.starts_with("line 3: ") && said.contains("UserList"), "{said}");
}

/// Found by review: a call that would be run without some of its arguments, or
/// a pattern or file the support code would treat differently, is refused
#[test]
fn says_which_arguments_modes_and_patterns_it_does_not_support() {
    let cases = [
        ("print(\"a\".lower(1))\n", "these arguments for str.lower"),
        ("x = [1]\nx.sort(None)\n", "these arguments for list.sort"),
        ("x = {1}\nx.update({2}, {3})\nprint(x)\n", "these arguments for set.update"),
        ("f = open(\"o\", encoding=\"latin-1\")\nprint(f.read())\n", "encoding"),
        ("f = open(\"o\", \"r+\")\nprint(f.read())\n", "open() mode \"r+\""),
        ("import re\nprint(re.search(r\"(?>a)b\", \"ab\"))\n", "atomic groups"),
        ("import re\nprint(re.search(r\"a++\", \"aa\"))\n", "possessive"),
        ("import re\nprint(re.search(r\"(?x) a\", \"a\"))\n", "inline flag"),
        ("import re\nprint(re.search(rb\"(?i:a)\", b\"A\"))\n", "bytes pattern"),
        ("import re\nprint(re.split(r\"(?i:a)\", \"A\"))\n", "inline flag"),
        // found by review: this was a program that `rustc` could not build
        (
            "class B:\n    def add(self, item: str):\n        print(item)\nclass C(B):\n    def add(self, item):\n        print(item)\nfor o in [B(), C()]:\n    o.add(\"z\")\nC().add(5)\n",
            "an override of add with a parameter `item`",
        ),
        ("from functools import partial\ndef f(a, b=2):\n    return a, b\ng = partial(f, 1)\nprint(g(), g(3))\n", "calling a function value"),
        ("def f():\n    try:\n        pass\n    finally:\n        raise\nf()\n", "a bare raise here"),
        ("from collections import Counter\nprint(Counter(\"a\", \"b\"))\n", "these arguments for Counter()"),
        ("import json\nprint(json.dumps([1.5], allow_nan=False))\n", "allow_nan= in json.dumps"),
        ("from collections import Counter\nprint(Counter(**{\"a\": 1}))\n", "** in Counter()"),
        ("import json\nkw = {\"indent\": 1}\nprint(json.dumps(1, **kw))\n", "** in dumps()"),
        ("def f():\n    pass\ntry:\n    import json\n    f()\nexcept ImportError:\n    json = None\nprint(json)\n", "another value where the import worked"),
    ];
    for (source, about) in cases {
        let said = refusal(source);
        assert!(said.contains(about), "{source}: {said}");
    }
}

/// The same things, when they are only known while the program runs
#[test]
fn stops_where_only_the_running_program_shows_what_it_cannot_do() {
    // a subclass of a dataclass that can change has no hash either
    let source = "from dataclasses import dataclass\n@dataclass\nclass A:\n    x: int\nclass B(A):\n    pass\nprint({B(1)})\n";
    let made = depyler_engine::convert(source, None).unwrap_or_else(|e| panic!("{e:?}"));
    let out = build(&work("unhashable"), &made.code, &[]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("unhashable type: 'B'"), "{out:?}");

    let cases = [
        ("atomic groups", "import re\ndef f(p: str) -> None:\n    print(re.findall(p, \"ab\"))\nf(\"(?>a)b\")\n"),
        ("verbose", "import re\ndef f(flags: int) -> None:\n    print(re.findall(\"a b\", \"ab\", flags))\nf(64)\n"),
        ("several_groups", "import re\np = re.compile(\"(a)(b)\")\nprint(p.findall(\"ab\"))\n"),
        ("unmatched_group", "import re\nprint(re.split(\"(a)|b\", \"xby\"))\n"),
        ("keywords", "class A:\n    def go(self, a):\n        return a\nx: list = [A(), 1]\nprint(x[0].go(a=1))\n"),
        ("method", "x: list = [\"a\", 1]\nprint(x[0].translate({}))\n"),
        ("mode", "def f(mode: str) -> None:\n    open(\"o\", mode)\nf(\"wb\")\n"),
        ("codec", "def f(name: str) -> None:\n    print(b\"a\".decode(name))\nf(\"utf-16\")\n"),
        ("datagrams", "import socket\ndef f(kind: int) -> None:\n    socket.socket(socket.AF_INET, kind)\nf(2)\n"),
    ];
    for (name, source) in cases {
        let made = depyler_engine::convert(source, None).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let out = build(&work(name), &made.code, &[]);
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && errors.contains("does not support"), "{name}: {out:?}");
    }
}

#[test]
fn a_whole_number_too_long_to_read_stops_the_program() {
    let source = "print(int(\"99999999999999999999\"))\n";
    let made = depyler_engine::convert(source, None).expect("converts");
    let out = build(&work("long_text"), &made.code, &[]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("OverflowError"), "{out:?}");
}

/// A large program imports files that import files, hundreds deep. Following
/// them once ran out of stack and ended the converter without a message.
#[test]
fn a_long_chain_of_imports_is_followed() {
    let dir = work("modules_chain");
    let last = 800;
    for i in 0..last {
        std::fs::write(dir.join(format!("m{i}.py")), format!("import m{}\n", i + 1)).unwrap();
    }
    std::fs::write(dir.join(format!("m{last}.py")), "value = 7\n").unwrap();
    std::fs::write(dir.join("main.py"), format!("import m0\nfrom m{last} import value\nprint(value)\n")).unwrap();
    let made = depyler_engine::convert_file(&dir.join("main.py"), None).unwrap();
    assert_eq!(run(&dir, &made.code, &[]), "7\n");
}

/// Several modules: the same names in two of them, packages, `import *`, and
/// code nothing reaches, which is left out
#[test]
fn modules_keep_their_own_names() {
    let base = tests().join("modules").join("shop");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).expect("converts");
    assert_eq!(run(&work("modules_shop"), &made.code, &[]), read(&base.join("main.out")));
}

/// A name an import gives a second meaning changes where Python changes it
#[test]
fn imports_take_effect_in_order() {
    let base = tests().join("modules").join("rebind");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).expect("converts");
    assert_eq!(run(&work("modules_rebind"), &made.code, &[]), read(&base.join("main.out")));
}

/// What an `except ImportError` defines for an import that works, or does not
#[test]
fn modules_with_something_to_fall_back_on() {
    let base = tests().join("modules").join("backup");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run(&work("modules_backup"), &made.code, &[]), read(&base.join("main.out")));
}

/// Modules that run code and are first imported in functions, blocks, or an
/// import that fails
#[test]
fn modules_loaded_when_python_loads_them() {
    let base = tests().join("modules").join("loaded_late");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run(&work("modules_loaded_late"), &made.code, &[]), read(&base.join("main.out")));
}

/// Modules that put another in their place, or find a name when asked for it
#[test]
fn modules_that_moved() {
    let base = tests().join("modules").join("moved");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run(&work("modules_moved"), &made.code, &[]), read(&base.join("main.out")));
}

/// `getattr(module, name)` where the name comes from a list written out
#[test]
fn modules_asked_for_one_name_after_another() {
    let base = tests().join("modules").join("picked");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run(&work("modules_picked"), &made.code, &[]), read(&base.join("main.out")));
}

/// The same deeper down and in functions, `import *`, and a name that a later
/// definition replaces
#[test]
fn modules_whose_names_get_other_values() {
    let base = tests().join("modules").join("backup_deeper");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run(&work("modules_backup_deeper"), &made.code, &[]), read(&base.join("main.out")));
}

/// A module that is not there, or that needs one that is not
#[test]
fn modules_that_fail_to_import() {
    let base = tests().join("modules").join("fallback");
    let made = depyler_engine::convert_file(&base.join("main.py"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run(&work("modules_fallback"), &made.code, &[]), read(&base.join("main.out")));
    assert_eq!(made.missing, ["no_such_json", "no_such_numbers", "no_such_torch", "pack._version", "tools.no_such_name"]);
}

/// What modules do when they are imported late, and what they see then
#[test]
fn modules_that_run_code_when_imported_late() {
    let cases = [
        ("late_effect", "def f():\n    import other\n    return other.x\nprint(f())\n", "x = 1\nprint(x)\n", "1\n1\n"),
        ("prints_and_fails", "try:\n    from other import x\nexcept ImportError:\n    print('no')\n", "print('start')\nfrom not_here_at_all import y\nx = 1\n", "start\nno\n"),
        ("reads_when_it_loads", "from third import NAMES\ndef count():\n    from other import SNAP\n    return len(SNAP)\nNAMES.append('a')\nprint(count())\n", "from third import NAMES\nSNAP = list(NAMES)\n# third.py\nNAMES = ['b']\n", "2\n"),
        ("reads_a_setting", "import third\ndef now():\n    import other\n    return other.NOW\nthird.set_level(5)\nprint(now())\n", "import third\nNOW = third.LEVEL\n# third.py\nLEVEL = 1\ndef set_level(n):\n    global LEVEL\n    LEVEL = n\n", "5\n"),
        ("loads_and_fails", "from third import NAMES\ntry:\n    import other\nexcept ImportError:\n    print('no')\nNAMES.append('a')\nimport fourth\nprint(fourth.SNAP)\n", "import fourth\nimport not_here_at_all\n# third.py\nNAMES = ['b']\n# fourth.py\nfrom third import NAMES\nSNAP = list(NAMES)\n", "no\n['b']\n"),
    ];
    for (name, main, other, prints) in cases {
        let dir = work(&format!("late_{name}"));
        std::fs::write(dir.join("main.py"), main).expect("main written");
        for file in format!("# other.py\n{other}").split("# ").skip(1) {
            let (file, text) = file.split_once('\n').expect("a name and what is in it");
            std::fs::write(dir.join(file), text).expect("module written");
        }
        let made = depyler_engine::convert_file(&dir.join("main.py"), None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(run(&dir, &made.code, &[]), prints, "{name}");
    }
}

#[test]
fn what_cannot_be_kept_across_modules_is_refused() {
    let cases = [
        ("as_value", "import other\nprint(other)\n", "x = 1\n", "used as a value"),
        ("any_name", "import sys, other\nfor name in sys.argv:\n    print(getattr(other, name))\n", "x = 1\n", "used as a value"),
        ("any_name_later", "import other\nfor name in ('x',):\n    name = name + ''\n    print(getattr(other, name))\n", "x = 1\n", "used as a value"),
        ("any_name_within", "import other\ndef f():\n    for name in ('x',):\n        def g():\n            nonlocal name\n            name = 'y'\n        g()\n        print(getattr(other, name))\nf()\n", "x = 1\ny = 2\n", "used as a value"),
        ("any_name_renamed", "import other\ndef f():\n    for name in ('x',):\n        assert (name := 'y')\n        print(getattr(other, name))\nf()\n", "x = 1\ny = 2\n", "used as a value"),
        ("any_name_caught", "import other\nfor name in ('x',):\n    try:\n        print([][0])\n    except IndexError as name:\n        pass\nprint(getattr(other, name))\n", "x = 1\n", "used as a value"),
        ("one_it_lacks", "import other\nfor name in ('x', 'y'):\n    print(getattr(other, name))\n", "x = 1\n", "has no name y"),
        ("set_attribute", "import other\nother.x = 2\nprint(other.x)\n", "x = 1\n", "setting"),
        ("eval", "import other\nprint(other.f())\n", "def f():\n    return eval('1')\n", "eval"),
        ("missing", "import other\nprint(other.nothing)\n", "x = 1\n", "has no name"),
        ("all_appended", "from other import *\nprint(f())\n", "__all__ = []\n__all__.append('f')\ndef f():\n    return 1\n", "__all__"),
        ("defined_and_imported", "def x():\n    return 2\nprint(x())\nfrom other import x\nprint(x)\n", "x = 1\n", "both imported and defined"),
        ("used_before_defined", "from other import x\nprint(x())\ndef x():\n    return 2\nprint(x())\n", "def x():\n    return 1\n", "both imported and defined"),
        ("fallback_for_anything", "def f():\n    return 1\ntry:\n    from other import x\n    f()\nexcept Exception:\n    def x():\n        return 2\nprint(x())\n", "def x():\n    return 1\n", "both imported and defined"),
        // `other` is only half there when the program itself is asked for the name
        ("fallback_in_a_circle", "import other\nprint(other.show())\n", "import third\ndef x():\n    return 1\ndef show():\n    return third.x()\n", "in third.py"),
        ("fallback_for_raised", "try:\n    from other import x\nexcept ImportError:\n    x = 2\nprint(x)\n", "import sys\nif len(sys.argv) < 5:\n    raise ImportError('not today')\nx = 1\n", "ImportError"),
        ("fallback_for_code", "try:\n    from other import x\nexcept Exception:\n    def x():\n        return 2\nprint(x())\n", "def x():\n    return 1\nx.y = [][0]\n", "both imported and defined"),
        ("used_by_a_call", "def show():\n    return x()\nfrom other import x\nprint(show())\ndef x():\n    return 2\nprint(show())\n", "def x():\n    return 1\n", "both imported and defined"),
        ("used_by_a_method", "class A:\n    def show(self):\n        return x()\nfrom other import x\nprint(A().show())\ndef x():\n    return 2\nprint(A().show())\n", "def x():\n    return 1\n", "both imported and defined"),
        ("used_by_a_default", "from other import X\nclass X:\n    y = 2\n    def f(self, n=X.y):\n        return n\nprint(X().f())\n", "class X:\n    y = 1\n", "both imported and defined"),
        ("starred_and_used", "from other import *\nprint(x())\ndef x():\n    return 2\nprint(x())\n", "def x():\n    return 1\n", "both imported and defined"),
        // these run while `other` is only half there
        ("asked_by_another", "import other\nprint(other.x())\n", "from fourth import x\nimport third\nprint(third.ask())\ndef x():\n    return 2\n# third.py\ndef ask():\n    from other import x\n    return x()\n# fourth.py\ndef x():\n    return 1\n", "both imported and defined"),
        ("caught_in_a_circle", "import other\nimport third\nprint(third.READY)\n", "import third\ndef x():\n    return 1\n# third.py\ntry:\n    from other import x\n    READY = True\nexcept ImportError:\n    READY = False\n", "still loading"),
        ("caught_in_a_call", "import other\nprint(other.x())\n", "import third\nprint(third.ask())\ndef x():\n    return 1\n# third.py\ndef ask():\n    try:\n        from other import x\n        return x()\n    except ImportError:\n        return 0\n", "still loading"),
        ("starred_in_a_circle", "import other, third\nprint(other.x(), third.ask())\n", "from fourth import x\nimport third\ndef x():\n    return 2\n# third.py\nfrom other import *\ndef ask():\n    return x()\n# fourth.py\ndef x():\n    return 1\n", "still loading"),
        ("used_through_a_list", "import other\nprint(other.EARLY)\n", "import third\nEARLY = third.STEPS[0]()\nVALUE = 5\n# third.py\ndef need() -> int:\n    try:\n        from other import VALUE\n        return VALUE\n    except ImportError:\n        return -1\nSTEPS = [need]\n", "still loading"),
        ("caught_by_the_caller", "import other\nprint(other.EARLY)\n", "from third import need\ntry:\n    EARLY = need()\nexcept ImportError:\n    EARLY = -1\nVALUE = 5\n# third.py\ndef need() -> int:\n    from other import VALUE\n    return VALUE\n", "still loading"),
        ("class_in_a_function", "import other\nprint(other.make(3))\n", "import third\nclass X:\n    def __init__(self, n):\n        self.n = n\ndef make(n):\n    return third.show(n)\n# third.py\ndef show(n):\n    try:\n        from other import X\n    except ImportError:\n        class X:\n            def __init__(self, n):\n                self.n = -n\n    return X(n).n\n", "both imported and defined"),
        ("handed_on_before", "from third import call, table\ndef show():\n    return x()\ntable['show'] = show\nfrom other import x\nprint(call('show'))\ndef x():\n    return 2\nprint(x())\n", "def x():\n    return 1\n# third.py\ntable = {}\ndef call(name):\n    return table[name]()\n", "both imported and defined"),
        ("starred_or_not", "LEVEL = 'info'\nfrom other import *\nprint(LEVEL)\n", "import sys\nif len(sys.argv) > 5:\n    LEVEL = 'debug'\n", "may not have LEVEL"),
        ("starred_before_it_is_made", "ready = 1\nfrom other import *\nprint(ready)\ninit()\n", "def init():\n    global ready\n    ready = 5\n", "may not have ready"),
        ("starred_with_its_module", "core = 'mine'\nfrom pack import *\nprint(core, run(1))\n", "x = 1\n# pack/__init__.py\nfrom .core import *\n# pack/core.py\ndef run(n):\n    return n\n", "has a module core too"),
        // a class cannot wait for what the module does first
        ("class_that_needs_code", "def f():\n    import other\n    return other.A().n\nprint(f())\n", "def base():\n    return 3\nN = base()\nclass A:\n    n = N\n", "a definition that needs what"),
        // runs at import, so it cannot be left out
        ("effect", "import other\nprint(1)\n", "import subprocess\nran = subprocess.Popen(['x'])\n", "other.py"),
    ];
    for (name, main, other, says) in cases {
        let dir = work(&format!("refused_{name}"));
        std::fs::write(dir.join("main.py"), main).expect("main written");
        std::fs::write(dir.join("third.py"), "try:\n    from other import x\nexcept ImportError:\n    def x():\n        return 2\n").expect("module written");
        for file in format!("# other.py\n{other}").split("# ").skip(1) {
            let (file, text) = file.split_once('\n').expect("a name and what is in it");
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().expect("a folder")).expect("folder made");
            std::fs::write(file, text).expect("module written");
        }
        let problem = depyler_engine::convert_file(&dir.join("main.py"), None).err().unwrap_or_else(|| panic!("{name} converted"));
        assert!(problem.what.contains(says), "{name}: {problem}");
    }
}

/// The built-in `dateutil` and `typing_extensions`, and a program's own module
/// of one of those names, which is used instead
#[test]
fn stand_in_modules() {
    for name in ["standin", "own_dateutil", "httpx", "uuid"] {
        let base = tests().join("modules").join(name);
        let made = depyler_engine::convert_file(&base.join("main.py"), None).expect("converts");
        assert_eq!(run(&work(&format!("modules_{name}")), &made.code, &[]), read(&base.join("main.out")));
    }
}

#[test]
fn what_a_stand_in_does_not_offer_is_refused() {
    let dir = work("standin_refused");
    let main = dir.join("main.py");
    std::fs::write(&main, "import dateutil.parser\nprint(dateutil.parser.parse('2024-01-01'))\n").expect("main written");
    let problem = depyler_engine::convert_file(&main, None).err().expect("refused");
    assert!(problem.what.contains("dateutil.parser has no name parse"), "{problem}");
    // what only the run shows stops it, past any `except Exception`
    std::fs::write(&main, "from dateutil import tz\ntry:\n    print(tz.gettz('UTC'))\nexcept Exception:\n    print('caught')\n").expect("main written");
    let made = depyler_engine::convert_file(&main, None).expect("converts");
    let out = build(&dir, &made.code, &[]);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && out.stdout.is_empty() && errors.contains("repr of a time zone is not supported"), "{errors}");
    // nor is it an exception that a bare `except` could take
    std::fs::write(&main, "from dateutil import tz\nprint('start')\ntry:\n    print(tz.gettz('UTC').utcoffset(None))\nexcept:\n    print('caught')\n").expect("main written");
    let made = depyler_engine::convert_file(&main, None).expect("converts");
    let out = build(&dir, &made.code, &[]);
    let errors = String::from_utf8_lossy(&out.stderr);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success() && said.trim() == "start" && errors.contains("utcoffset of a time zone"), "{said}{errors}");
}

#[test]
fn what_would_answer_differently_from_python_is_refused() {
    for (program, says) in [
        ("from typing import Protocol\ndef mk():\n    print('ran')\nclass P(Protocol):\n    def f(self, a=mk()) -> None: ...\nprint(1)\n", "based on Protocol"),
        ("pi = 1.0\nfrom math import pi\nprint(pi)\n", "pi is given a value here and then, by an import, another"),
        ("def f(pi: float) -> float:\n    from math import pi\n    return pi\nprint(f(1.0))\n", "pi is given a value here and then, by an import, another"),
        ("json = None\ndef f() -> str:\n    global json\n    import json\n    return json.dumps([1])\nprint(f())\n", "json is given a value here and then, by an import, another"),
        ("def dumps(x: list) -> str:\n    return 'mine'\ntry:\n    from json import dumps, nothing\nexcept ImportError:\n    pass\nprint(dumps([1]))\n", "dumps is given a value here and then, by an import, another"),
    ] {
        let said = refusal(program);
        assert!(said.contains(says), "{program}: {said}");
    }
}

/// `typing_extensions` comes from a stand-in, so Python's output is written here
#[test]
fn the_decorators_of_typing_extensions_change_nothing() {
    let source = "from typing_extensions import deprecated, override\nclass A:\n    def go(self):\n        return \"a\"\nclass B(A):\n    @override\n    def go(self):\n        return \"b\"\nprint(B().go(), A().go())\n";
    let made = depyler_engine::convert(source, None).expect("converts");
    assert_eq!(run(&work("typing_extensions_decorators"), &made.code, &[]), "b a\n");
}

#[test]
fn a_protocol_is_only_a_type_label() {
    let program = "from typing import Protocol\nclass P(Protocol):\n    def f(self) -> int: ...\nprint(isinstance(3, P))\n";
    assert!(refusal(program).contains("isinstance with the protocol P"));
}

/// Class layouts Python itself rejects, and class forms that could not be kept
/// as Python does them
#[test]
fn says_which_class_forms_it_does_not_support() {
    let two = "class A:\n    pass\nclass B(A):\n    pass\n";
    for (program, says) in [
        ("class A:\n    def __del__(self):\n        print(1)\nA()\nprint(2)\n".into(), "__del__, which Python would run"),
        // what `__del__` calls counts, in the class the object really is
        ("class A:\n    def close(self):\n        self.x = 0\n    def __del__(self):\n        self.close()\nclass B(A):\n    def close(self):\n        print(1)\nB()\n".into(), "__del__, which Python would run"),
        ("class D:\n    def __get__(self, o, t=None):\n        return 5\nclass C:\n    x = D()\nprint(C().x)\n".into(), "__get__, which Python would run"),
        ("class F:\n    def __setattr__(self, k, v):\n        print(k)\n    def go(self):\n        self.a = 1\nF().go()\n".into(), "__setattr__, which Python would run"),
        (format!("{two}class C(A, B):\n    pass\nprint(1)\n"), "cannot order its parents"),
        (format!("{two}class C(A, A):\n    pass\nprint(1)\n"), "written twice"),
        ("class C(Exception, ValueError):\n    pass\nprint(1)\n".into(), "cannot order its parents"),
        ("class C(str, int):\n    pass\nprint(1)\n".into(), "lay-out conflict"),
        ("class C(OSError, SystemExit):\n    pass\nprint(1)\n".into(), "lay-out conflict"),
        ("class A:\n    __slots__ = ('a',)\nclass B:\n    __slots__ = ('b',)\nclass C(A, B):\n    pass\nprint(1)\n".into(), "lay-out conflict"),
        ("def f(n: int):\n    class C:\n        def g(self):\n            return n\n    return C().g()\nprint(f(1))\n".into(), "of the function around it"),
        ("def f():\n    class C:\n        pass\n    return isinstance(C(), C)\nprint(f())\n".into(), "makes anew"),
        ("class S:\n    def __enter__(self):\n        return self\n    def __exit__(self, a, b, c):\n        return True\ndef f():\n    with S():\n        return 1\nprint(f())\n".into(), "may stop its exception"),
        ("class S:\n    def __enter__(self):\n        return self\n    def __exit__(self, a, b, c):\n        print(a)\nwith S():\n    pass\n".into(), "beyond `is None`"),
    ] {
        let said = refusal(&program);
        assert!(said.contains(says), "{program}: {said}");
    }
}
