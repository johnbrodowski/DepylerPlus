//! Types of an unmapped library are read from its `.pyi` stubs.

use depyler_core::DepylerPipeline;
use std::fs;

const STUBS: &[(&str, &str)] = &[
    (
        "__init__.pyi",
        "from gfx import display as display\nfrom .surface import Surface as Surface\n",
    ),
    (
        "surface.pyi",
        "class Surface:\n    def copy(self) -> Surface: ...\n    def width(self) -> int: ...\n",
    ),
    ("display.pyi", "from gfx.surface import Surface\ndef open() -> Surface: ...\n"),
];

const GAME: &str = r#"
import gfx


class Game:
    def __init__(self, screen):
        self.screen = screen
        self.back = gfx.display.open()

    def draw(self, surface):
        surface.width()


def main():
    screen = gfx.display.open()
    game = Game(screen)
    game.draw(screen.copy())
"#;

fn flat(pipeline: &DepylerPipeline) -> String {
    let out = pipeline.transpile(GAME).expect("transpile");
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

fn with_stubs() -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir(dir.path().join("gfx")).expect("mkdir");
    for (name, text) in STUBS {
        fs::write(dir.path().join("gfx").join(name), text).expect("write");
    }
    flat(&DepylerPipeline::new().with_stubs_dir(dir.path()))
}

#[test]
fn fields_take_the_stub_types() {
    let out = with_stubs();
    assert!(out.contains("pubscreen:gfx::Surface"), "{out}");
    assert!(out.contains("pubback:gfx::Surface"), "{out}");
}

#[test]
fn method_inputs_take_the_stub_types() {
    let out = with_stubs();
    assert!(out.contains("surface:&gfx::Surface"), "{out}");
}

#[test]
fn without_stubs_no_library_type_appears() {
    let out = flat(&DepylerPipeline::new());
    assert!(!out.contains("gfx::Surface"), "{out}");
}
