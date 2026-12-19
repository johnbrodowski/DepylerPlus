//! `os.path.join` reads its parts; the caller still has them afterwards.

use depyler_core::DepylerPipeline;

#[test]
fn joined_variables_are_lent_not_handed_over() {
    let out = DepylerPipeline::new()
        .transpile(
            r#"
import os

def files(root: str) -> list:
    folder = os.path.join(root, "assets")
    name = "eat.wav"
    a = os.path.join(folder, name)
    b = os.path.join(folder, name)
    return [a, b]
"#,
        )
        .expect("transpile");
    let code: String = out.chars().filter(|c| !c.is_whitespace()).collect();
    // Lent or copied, but never handed over
    assert!(!code.contains("PathBuf::from(folder)") && !code.contains("join(name)"), "{out}");
}

#[test]
fn a_programs_own_location_is_found_when_it_runs() {
    let out = DepylerPipeline::new()
        .transpile(
            r#"
import os

HERE = os.path.dirname(__file__)

def asset() -> str:
    return os.path.join(os.path.dirname(__file__), "eat.wav")
"#,
        )
        .expect("transpile");
    // `file!()` is the source path on the machine that built the program
    assert!(out.contains("current_exe") && !out.contains("file!()"), "{out}");
    assert!(syn::parse_file(&out).is_ok(), "{out}");
}
