//! Class methods go through the main generator: `__init__` code runs in `new`,
//! fields are changed in place, and field types reach expressions.

use depyler_core::DepylerPipeline;

fn flat(code: &str) -> String {
    let out = DepylerPipeline::new().transpile(code).expect("transpile");
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

const GAME: &str = r#"
class Snake:
    def __init__(self):
        start = 5
        self.segments = [(start, start)]
        self.direction = (0, -1)
        self.growing = False

    @property
    def head(self):
        return self.segments[0]

    def change_direction(self, new_dir):
        opp = (-self.direction[0], -self.direction[1])
        if new_dir != opp:
            self.direction = new_dir

    def move(self):
        new_head = (self.head[0] + self.direction[0], self.head[1] + self.direction[1])
        self.segments.insert(0, new_head)
        if not self.growing:
            self.segments.pop()

    def hits_self(self):
        return self.head in self.segments[1:]

    def hits_wall(self):
        x, y = self.head
        return not (0 <= x < 20 and 0 <= y < 12)


class Food:
    def __init__(self, taken):
        self.position = (0, 0)
        self.spawn(taken)

    def spawn(self, taken):
        self.position = (1, 1)


class Game:
    def __init__(self):
        self.snake = Snake()
        self.food = Food(self.snake.segments)
        self.score = 0

    def turn(self):
        self.snake.change_direction((1, 0))

    def step(self):
        self.snake.move()
        self.score = 0
        self.food.spawn(self.snake.segments)


def main():
    game = Game()
    game.step()
"#;

#[test]
fn test_init_body_sets_fields_from_its_own_code() {
    let out = flat(GAME);
    assert!(out.contains("letself_segments:Vec<(i32,i32)>=vec![(start,start)];"), "{out}");
    assert!(out.contains("segments:self_segments"), "{out}");
}

#[test]
fn test_init_that_calls_a_method_builds_the_object_first() {
    let out = flat(GAME);
    assert!(out.contains("letmutself_=Self{position:self_position}"), "{out}");
    assert!(out.contains("self_.spawn(taken)"), "{out}");
}

#[test]
fn test_methods_change_fields_in_place_not_on_a_copy() {
    let out = flat(GAME);
    assert!(out.contains("self.snake.change_direction((1,0))"), "{out}");
    assert!(!out.contains(".clone().change_direction"), "{out}");
    // turn() changes the snake, so it needs &mut self
    assert!(out.contains("pubfnturn(&mutself)"), "{out}");
}

#[test]
fn test_field_passed_by_value_is_cloned() {
    let out = flat(GAME);
    assert!(out.contains("self.food.spawn(self.snake.segments.clone())"), "{out}");
    assert!(out.contains("Food::new(self_snake.segments.clone())"), "{out}");
}

#[test]
fn test_tuple_field_and_property_are_indexed_as_tuples() {
    let out = flat(GAME);
    assert!(out.contains("-self.direction.0"), "{out}");
    assert!(out.contains("self.head().0"), "{out}");
}

#[test]
fn test_membership_in_a_slice_of_a_list_field_uses_contains() {
    let out = flat(GAME);
    assert!(out.contains(".contains(&self.head())"), "{out}");
}

#[test]
fn test_not_of_and_keeps_its_parentheses() {
    let out = flat(GAME);
    assert!(out.contains("!(((0<=x)&&(x<20))&&((0<=y)&&(y<12)))"), "{out}");
    assert!(!out.contains("!((0<=x)&&(x<20))&&((0<=y)"), "{out}");
}

#[test]
fn test_bool_field_negation_and_int_field_assignment_stay_typed() {
    let out = flat(GAME);
    assert!(out.contains("if!self.growing"), "{out}");
    assert!(out.contains("self.score=0;"), "{out}");
}
