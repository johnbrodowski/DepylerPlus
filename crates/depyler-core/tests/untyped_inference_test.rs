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
