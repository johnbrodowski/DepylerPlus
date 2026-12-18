//! Type inference for unannotated Python: dictionaries filled inside loops and
//! slices of lists.

use depyler_core::DepylerPipeline;

fn flat(code: &str) -> String {
    let out = DepylerPipeline::new().transpile(code).expect("transpile");
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn test_counting_dict_filled_in_for_loop_is_typed() {
    let out = flat(
        "def tally(text):\n    seen = {}\n    for w in text.split():\n        seen[w] = seen.get(w, 0) + 1\n    return seen\n",
    );
    assert!(out.contains("->std::collections::HashMap<String,i32>"), "{out}");
    assert!(!out.contains("HashMap<(),()>"), "{out}");
}

#[test]
fn test_float_dict_returned_in_tuple_is_typed() {
    let out = flat(
        "def add_up(pairs):\n    sums = {}\n    n = 0\n    for name, x in pairs:\n        sums[name] = sums.get(name, 0.0) + x\n        n += 1\n    return sums, n\n",
    );
    assert!(out.contains("HashMap<String,f64>,i32)"), "{out}");
}

#[test]
fn test_slice_of_list_parameter_does_not_become_string() {
    let out = flat("def first(n):\n    items = [3, 1, 2]\n    return items[:n]\n");
    assert!(out.contains("->Vec<i32>"), "{out}");
}

#[test]
fn test_truthiness_check_does_not_make_local_a_bool() {
    let out = flat(
        "def keep(text):\n    out = []\n    for raw in text.split():\n        word = raw.strip()\n        if word:\n            out.append(word)\n    return out\n",
    );
    assert!(!out.contains("letword:bool"), "{out}");
}

#[test]
fn test_slicing_a_local_list_does_not_make_it_a_string() {
    let out = flat(
        "def head(table, n):\n    items = list(table.items())\n    return items[:n]\n",
    );
    let signature = out.split("fnhead(").nth(1).and_then(|rest| rest.split('{').next());
    assert!(signature.is_some_and(|sig| sig.contains("->Vec<")), "{out}");
}

#[test]
fn test_types_follow_calls_between_unannotated_functions() {
    let out = flat(
        "def shout(text):\n    return text.upper()\n\ndef count(words):\n    n = 0\n    for w in words:\n        n += len(shout(w))\n    return n\n\ndef run():\n    return count(\"a b\".split())\n",
    );
    assert!(out.contains("fnshout(text:&str)->String"), "{out}");
    assert!(out.contains("->i32"), "{out}");
}

#[test]
fn test_optional_tuple_return_is_inferred() {
    let out = flat(
        "def pair(line):\n    parts = line.split(\",\")\n    if len(parts) != 2:\n        return None\n    return (parts[0], float(parts[1]))\n\ndef run():\n    return pair(\"a,1\")\n",
    );
    assert!(out.contains("->Option<(String,f64)>"), "{out}");
}

const GRADES: &str = r#"
def load(rows):
    scores = {}
    for row in rows.splitlines():
        parts = row.split(",")
        name = parts[0]
        if name not in scores:
            scores[name] = []
        scores[name].append(int(parts[1]))
    return scores

def letter(average):
    if average >= 90:
        return "A"
    return "F"

def averages(scores):
    result = []
    for name, values in scores.items():
        result.append((name, sum(values) / len(values)))
    return result

def run():
    for name, average in averages(load("ann,91")):
        print(f"{name}: {average:.1f} {letter(average)}")
"#;

#[test]
fn test_lists_inside_a_dict_and_their_sum_are_typed() {
    let out = flat(GRADES);
    assert!(out.contains("HashMap<String,Vec<i32>>"), "{out}");
    assert!(out.contains("Vec<(String,f64)>"), "{out}");
}

#[test]
fn test_call_inside_fstring_types_the_parameter() {
    let out = flat(GRADES);
    assert!(out.contains("fnletter(average:f64)"), "{out}");
}

#[test]
fn test_list_append_becomes_push() {
    let out = flat(GRADES);
    assert!(out.contains("result.push("), "{out}");
    assert!(out.contains("scores.get_mut(&name)"), "{out}");
    assert!(!out.contains(".append("), "{out}");
}

#[test]
fn test_sorting_by_a_float_key_compares_partially() {
    let out = flat(
        "def top(pairs):\n    items = []\n    for name in pairs.split():\n        items.append((name, len(name) / 2))\n    items.sort(key=lambda kv: -kv[1])\n    return items\n",
    );
    assert!(out.contains("partial_cmp"), "{out}");
}

#[test]
fn test_indexed_argument_is_borrowed_for_a_str_parameter() {
    let out = flat(
        "import sys\n\ndef size(text):\n    return len(text)\n\ndef run():\n    return size(sys.argv[1])\n",
    );
    assert!(out.contains("size(&std::env::args()"), "{out}");
}

const SNAKE: &str = r#"
from enum import Enum

COLS = 40

class State(Enum):
    MENU = 1
    PLAYING = 2

class Snake:
    def __init__(self):
        x = COLS // 2
        self.segments = [(x, 3)]
        self.direction = (0, -1)

    @property
    def head(self):
        return self.segments[0]

    def turn(self, new_dir):
        if new_dir != self.direction:
            self.direction = new_dir

    def off(self):
        return self.head[0] >= COLS

class Game:
    def __init__(self):
        self.state = State.MENU
        self.snake = Snake()

    def step(self, command):
        if command == "w":
            self.snake.turn((0, -1))

    def run(self):
        self.step(input("> "))
"#;

#[test]
fn test_class_fields_and_method_parameters_are_typed() {
    let out = flat(SNAKE);
    assert!(out.contains("pubsegments:Vec<(i32,i32)>"), "{out}");
    assert!(out.contains("pubdirection:(i32,i32)"), "{out}");
    assert!(out.contains("pubsnake:Snake"), "{out}");
    assert!(out.contains("pubstate:State"), "{out}");
    assert!(out.contains("new_dir:(i32,i32)"), "{out}");
    assert!(out.contains("command:String") || out.contains("command:&str"), "{out}");
}
