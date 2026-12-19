//! Calls into a library's Rust stand-in are written the way its signatures take them.

use depyler_core::DepylerPipeline;
use std::fs;

const LAYER: &str = r#"
pub struct Rect;
impl Rect {
    pub fn with_center(self, at: (i32, i32)) -> Rect { self }
}
pub struct Sound;
impl Sound {
    pub fn play(&self) {}
}
pub fn Sound(path: &str) -> Sound { Sound }
pub struct Surface;
impl Surface {
    pub fn get_rect(&self) -> Rect { Rect }
    pub fn blit(&self, source: &Surface, at: (i32, i32)) {}
}
pub mod display {
    pub fn open(size: (usize, usize)) -> super::Surface { super::Surface }
}
pub mod draw {
    pub fn dot(surface: &super::Surface, x: u32, width: i32) {}
}
"#;

const STUBS: &[(&str, &str)] = &[
    ("__init__.pyi", "from .surface import Surface as Surface\nclass Sound:\n    def __init__(self, path: str) -> None: ...\n    def play(self) -> None: ...\n"),
    ("surface.pyi", "class Surface:\n    def blit(self, source: Surface, at: tuple) -> None: ...\n"),
    ("display.pyi", "from gfx.surface import Surface\ndef open(size: tuple) -> Surface: ...\n"),
];

const GAME: &str = r#"
import gfx

WIDTH = 8


def paint(screen, image):
    screen.blit(image, (0, 0))
    gfx.draw.dot(screen, WIDTH)


def main():
    screen = gfx.display.open((WIDTH, WIDTH))
    image = gfx.display.open((2, 2))
    paint(screen, image)
"#;

fn converted(with_layer: bool) -> String {
    converted_from(GAME, with_layer)
}

fn converted_from(game: &str, with_layer: bool) -> String {
    let out = transpiled(game, with_layer);
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

fn transpiled(game: &str, with_layer: bool) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let stubs = dir.path().join("stubs/gfx");
    let layer = dir.path().join("layers/gfx/src");
    fs::create_dir_all(&stubs).expect("mkdir");
    fs::create_dir_all(&layer).expect("mkdir");
    for (name, text) in STUBS {
        fs::write(stubs.join(name), text).expect("write");
    }
    fs::write(layer.join("lib.rs"), LAYER).expect("write");
    let mut pipeline = DepylerPipeline::new().with_stubs_dir(dir.path().join("stubs"));
    if with_layer {
        pipeline = pipeline.with_layers_dir(dir.path().join("layers"));
    }
    pipeline.transpile(game).expect("transpile")
}

#[test]
fn reference_inputs_are_borrowed() {
    let out = converted(true);
    assert!(out.contains("screen.blit(&image,"), "{out}");
    assert!(out.contains("gfx::draw::dot(&screen,"), "{out}");
}

#[test]
fn numbers_are_cast_and_missing_inputs_filled() {
    let out = converted(true);
    assert!(out.contains("(WIDTH)asu32,Default::default())"), "{out}");
    assert!(out.contains("asusize"), "{out}");
}

#[test]
fn without_a_layer_calls_are_left_alone() {
    let out = converted(false);
    assert!(out.contains("gfx::draw::dot(screen,WIDTH)"), "{out}");
    assert!(out.contains("screen.blit(image,"), "{out}");
}

const MENU: &str = r#"
import gfx

class Game:
    def __init__(self):
        self.sound = None
        if 1 > 0:
            try:
                self.sound = gfx.Sound("a.wav")
            except Exception as e:
                print(e)

    def update(self, dt):
        if self.sound:
            self.sound.play()

    def run(self):
        dt = 0.5
        self.update(dt)

    def place(self, image):
        return image.get_rect(center=(8 // 2, 8 // 3))
"#;

#[test]
fn keyword_inputs_become_builder_calls() {
    // Two `//` in one tuple once came out with a bracket moved
    let code = transpiled(MENU, true);
    assert!(syn::parse_file(&code).is_ok(), "{code}");
    let out = converted_from(MENU, true);
    assert!(out.contains("get_rect().with_center("), "{out}");
}

#[test]
fn optional_fields_hold_and_unwrap_their_value() {
    let out = converted_from(MENU, true);
    assert!(out.contains("sound=Some(gfx::Sound("), "{out}");
    assert!(!out.contains("self.sound.play()"), "{out}");
}

#[test]
fn a_programs_own_update_is_not_borrowed() {
    let out = converted_from(MENU, true);
    assert!(out.contains("self.update(dt"), "{out}");
}

const SCENE: &str = r#"
import os
import gfx

class Dot:
    def draw(self, surface):
        gfx.draw.dot(surface, 1)

class Scene:
    def __init__(self, screen):
        self.screen = screen
        self.dot = Dot()
        self.count = self.start()
        self.sound = None
        folder = os.path.join("a", "b")
        if os.path.isdir(folder):
            try:
                self.sound = gfx.Sound("a.wav")
            except Exception as e:
                print(e)

    def start(self):
        return 1

    def draw(self):
        self.dot.draw(self.screen)

def main():
    Scene(gfx.display.open((1, 1))).draw()
"#;

#[test]
fn optional_fields_are_wrapped_in_longer_setup_code() {
    let out = converted_from(SCENE, true);
    assert!(out.contains("self_.sound=Some(gfx::Sound("), "{out}");
}

#[test]
fn a_method_name_with_two_shapes_still_borrows() {
    let out = converted_from(SCENE, true);
    assert!(out.contains("self.dot.draw(&self.screen"), "{out}");
}

#[test]
fn a_library_type_named_in_a_note_on_an_input_keeps_its_library() {
    let game = r#"
import gfx

def show(at: gfx.Rect) -> int:
    return 1
"#;
    let out = converted_from(game, true);
    assert!(out.contains("gfx::Rect"), "{out}");
}
