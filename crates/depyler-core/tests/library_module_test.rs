//! Calls into a library Depyler has no mapping for use Rust paths, and class methods keep
//! the inputs they use.

use depyler_core::DepylerPipeline;

fn flat(code: &str) -> String {
    let out = DepylerPipeline::new().transpile(code).expect("transpile");
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

const GAME: &str = r#"
import pygame


class Box:
    def __init__(self):
        self.count = 0

    def handle_event(self, event):
        if event.type == pygame.KEYDOWN:
            self.count += 1

    def draw(self, surface):
        pygame.draw.rect(surface, (1, 2, 3), (0, 0, 4, 4))


def main():
    screen = pygame.display.set_mode((10, 10))
    box = Box()
    for event in pygame.event.get():
        box.handle_event(event)
    box.draw(screen)
    pygame.display.flip()
"#;

#[test]
fn nested_library_calls_use_paths() {
    let out = flat(GAME);
    assert!(out.contains("pygame::draw::rect("), "{out}");
    assert!(out.contains("pygame::display::set_mode("), "{out}");
    assert!(out.contains("pygame::event::get()"), "{out}");
    assert!(out.contains("pygame::display::flip()"), "{out}");
}

#[test]
fn library_constants_use_paths() {
    let out = flat(GAME);
    assert!(out.contains("pygame::KEYDOWN"), "{out}");
    assert!(!out.contains("pygame."), "{out}");
}

#[test]
fn method_inputs_keep_their_names() {
    let out = flat(GAME);
    assert!(!out.contains("_event:()"), "{out}");
    assert!(!out.contains("_surface:()"), "{out}");
    assert!(out.contains("handle_event(&mutself,event:&"), "{out}");
    assert!(out.contains("draw(&self,surface:&"), "{out}");
}

#[test]
fn local_name_shadowing_a_module_keeps_attribute_access() {
    let out = flat("import shapes\n\ndef f(shapes):\n    return shapes.size\n");
    assert!(out.contains("shapes.size"), "{out}");
    assert!(!out.contains("shapes::size"), "{out}");
}
