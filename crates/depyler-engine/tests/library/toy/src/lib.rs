//! A made-up library, small enough to show how the engine reads a stand-in.

/// python: iter(x, y)
#[derive(Clone, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[allow(non_snake_case)]
pub fn Point(x: i32, y: i32) -> Point {
    Point { x, y }
}

pub struct Counter {
    total: i64,
}

#[allow(non_snake_case)]
pub fn Counter() -> Counter {
    Counter { total: 0 }
}

impl Counter {
    /// python: add(amount=1)
    pub fn add(&mut self, amount: i32) {
        self.total += i64::from(amount);
    }

    pub fn total(&self) -> i64 {
        self.total
    }
}

pub const STEP: u32 = 5;

pub trait Place {
    fn place(&self) -> (i32, i32);
}

impl Place for (i32, i32) {
    fn place(&self) -> (i32, i32) {
        *self
    }
}

impl Place for Point {
    fn place(&self) -> (i32, i32) {
        (self.x, self.y)
    }
}

pub mod draw {
    use super::Place;

    pub fn describe<P: Place>(at: P) -> String {
        let (x, y) = at.place();
        format!("at {x},{y}")
    }
}
