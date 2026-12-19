//! Module constants keep their values, and an optional tuple field can be read and compared.

use depyler_core::DepylerPipeline;

fn flat(code: &str) -> String {
    let out = DepylerPipeline::new().transpile(code).expect("transpile");
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

const CONSTANTS: &str = r#"
WIDTH = 800
CELL = 20
COLS = WIDTH // CELL
HALF = COLS / 2
BG = (30, 30, 30)
SIZES = [1, 2, 3]

def main():
    print(COLS, HALF, BG[0], SIZES[2])
"#;

const FOOD: &str = r#"
class Food:
    def __init__(self, taken):
        self.position = None
        self.spawn(taken)

    def spawn(self, taken):
        i = 0
        while i < 10:
            pos = (i, i + 1)
            i += 1
            if pos not in taken:
                self.position = pos
                break

    def show(self):
        print(self.position[0], self.position[1])

def main():
    food = Food([(0, 1)])
    head = (1, 2)
    if head == food.position:
        print("eat")
    food.show()
"#;

#[test]
fn computed_constant_is_a_number() {
    let code = flat(CONSTANTS);
    assert!(code.contains("pubconstCOLS:i32="), "{code}");
    assert!(code.contains("i32::div_euclid"), "{code}");
    assert!(code.contains("pubconstHALF:f64="), "{code}");
}

#[test]
fn tuple_constant_keeps_its_values_and_is_indexed_as_a_tuple() {
    let code = flat(CONSTANTS);
    assert!(code.contains("pubconstBG:(i32,i32,i32)=(30,30,30);"), "{code}");
    assert!(code.contains("BG.0"), "{code}");
}

#[test]
fn list_constant_is_not_emptied() {
    let code = flat(CONSTANTS);
    assert!(code.contains("vec![1,2,3]"), "{code}");
}

#[test]
fn optional_tuple_field_is_unwrapped_and_compared() {
    let code = flat(FOOD);
    assert!(code.contains("Some(head)==food.position"), "{code}");
    assert!(code.contains(r#".expect("valueisNone").0"#), "{code}");
}

#[test]
fn several_constants_named_on_one_line_are_all_kept() {
    let out = flat(
        r#"
CELL = 24
COLS, ROWS = 30, 22
WIDTH, HEIGHT = COLS * CELL, ROWS * CELL + 56

def area() -> int:
    return WIDTH * HEIGHT + COLS + ROWS
"#,
    );
    for name in ["COLS:i32=30", "ROWS:i32=22", "WIDTH:", "HEIGHT:"] {
        assert!(out.contains(&format!("const{name}")) || out.contains(&format!("static{name}")), "{name}: {out}");
    }
}
