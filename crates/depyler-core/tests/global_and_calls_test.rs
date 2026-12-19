//! `global` statements, and calls to a program's own functions from its classes

use depyler_core::DepylerPipeline;

fn transpile(source: &str) -> String {
    let out = DepylerPipeline::new().transpile(source).expect("transpile");
    assert!(syn::parse_file(&out).is_ok(), "{out}");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_value_set_once_at_start_up_through_global_becomes_a_constant() {
    let out = transpile(
        r#"
WIDTH = 600
CELL = 20

class Game:
    def __init__(self):
        global COLUMNS
        COLUMNS = WIDTH // CELL
        self.middle = COLUMNS // 2

def last_column() -> int:
    return COLUMNS - 1
"#,
    );
    assert!(out.contains("COLUMNS: i32"), "{out}");
    assert!(!out.contains("let COLUMNS"), "a local would hide the value: {out}");
}

#[test]
fn a_global_that_keeps_changing_inside_a_class_is_refused_with_its_name() {
    let err = DepylerPipeline::new()
        .transpile(
            r#"
TOTAL = 0

class Till:
    def add(self, n: int):
        global TOTAL
        TOTAL = TOTAL + n
"#,
        )
        .expect_err("changing shared values are not supported");
    let message = format!("{err:#}");
    assert!(message.contains("global") && message.contains("TOTAL"), "{message}");
}

const CALLS: &str = r#"
TEXT = (255, 255, 255)

def pick(taken: list) -> int:
    return len(taken)

def label(prefix: str, size: int = 36, colour=TEXT) -> str:
    return f"{prefix} {size} {colour[0]}"

class Game:
    def __init__(self):
        self.cells = [(1, 1), (2, 1)]
        self.count = 0

    def measure(self) -> int:
        return pick(self.cells)

    def title(self) -> str:
        return label("GAME OVER", size=48)
"#;

#[test]
fn a_class_lends_its_list_to_a_function_that_borrows_it() {
    let out = transpile(CALLS);
    assert!(out.contains("pick(&self.cells)"), "{out}");
}

#[test]
fn a_class_fills_in_the_inputs_it_leaves_out() {
    let out = transpile(CALLS);
    // `prefix` is kept by the function, so the literal becomes its own copy
    assert!(out.contains(r#"label("GAME OVER".to_string(), 48, TEXT.clone())"#), "{out}");
}

#[test]
fn an_input_takes_its_type_from_its_default() {
    let out = transpile(CALLS);
    let signature = out.split("fn label").nth(1).and_then(|s| s.split('{').next());
    assert!(!signature.unwrap_or_default().contains("DepylerValue"), "{out}");
}

#[test]
fn looping_over_a_list_kept_on_the_object_leaves_it_there() {
    let out = transpile(
        r#"
class Game:
    def __init__(self):
        self.cells = [(1, 1), (2, 1)]

    def total(self) -> int:
        result = 0
        for cell in self.cells:
            x, y = cell
            result += x + y
        return result
"#,
    );
    assert!(out.contains("in self.cells.clone()"), "{out}");
}
