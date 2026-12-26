//! A stand-in for the parts of pygame that this Snake program uses.
//! Window and input come from minifb, text rasterisation from fontdue.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::sync::{Arc, Mutex, OnceLock};

pub const FONT_DIR: &str = "C:/Windows/Fonts";

/// Colours are either `(r, g, b)` or `(r, g, b, a)`.
#[derive(Clone, Copy)]
pub enum Color {
    Rgb(u8, u8, u8),
    Rgba(u8, u8, u8, u8),
}

impl From<(u8, u8, u8)> for Color {
    fn from(c: (u8, u8, u8)) -> Color {
        Color::Rgb(c.0, c.1, c.2)
    }
}

impl From<(u8, u8, u8, u8)> for Color {
    fn from(c: (u8, u8, u8, u8)) -> Color {
        Color::Rgba(c.0, c.1, c.2, c.3)
    }
}

impl From<(i32, i32, i32)> for Color {
    fn from(c: (i32, i32, i32)) -> Color {
        Color::Rgb(c.0 as u8, c.1 as u8, c.2 as u8)
    }
}

impl From<(i32, i32, i32, i32)> for Color {
    fn from(c: (i32, i32, i32, i32)) -> Color {
        Color::Rgba(c.0 as u8, c.1 as u8, c.2 as u8, c.3 as u8)
    }
}

impl From<(u32, u32, u32)> for Color {
    fn from(c: (u32, u32, u32)) -> Color {
        Color::Rgb(c.0 as u8, c.1 as u8, c.2 as u8)
    }
}

impl From<(u32, u32, u32, u32)> for Color {
    fn from(c: (u32, u32, u32, u32)) -> Color {
        Color::Rgba(c.0 as u8, c.1 as u8, c.2 as u8, c.3 as u8)
    }
}

/// Anything that can be read as a colour; lets callers pass plain tuples.
pub trait IntoColor {
    fn color_of(&self) -> Color;
}

impl<T: Clone + Into<Color>> IntoColor for T {
    fn color_of(&self) -> Color {
        self.clone().into()
    }
}

/// Anything that can be read as a point.
pub trait Point2 {
    fn px(&self) -> i32;
    fn py(&self) -> i32;
}

impl Point2 for (i32, i32) {
    fn px(&self) -> i32 {
        self.0
    }
    fn py(&self) -> i32 {
        self.1
    }
}

impl Point2 for (u32, u32) {
    fn px(&self) -> i32 {
        self.0 as i32
    }
    fn py(&self) -> i32 {
        self.1 as i32
    }
}

impl Point2 for (usize, usize) {
    fn px(&self) -> i32 {
        self.0 as i32
    }
    fn py(&self) -> i32 {
        self.1 as i32
    }
}

impl Point2 for [i32; 2] {
    fn px(&self) -> i32 {
        self[0]
    }
    fn py(&self) -> i32 {
        self[1]
    }
}

impl Point2 for Rect {
    fn px(&self) -> i32 {
        self.x
    }
    fn py(&self) -> i32 {
        self.y
    }
}

impl<T: Point2> Point2 for &T {
    fn px(&self) -> i32 {
        (*self).px()
    }
    fn py(&self) -> i32 {
        (*self).py()
    }
}

impl Point2 for Vector2 {
    fn px(&self) -> i32 {
        self.x.round() as i32
    }
    fn py(&self) -> i32 {
        self.y.round() as i32
    }
}

/// Anything that can be read as a rectangle: tuples, `Rect`, or the game's own type.
pub trait RectLike {
    fn rx(&self) -> i32;
    fn ry(&self) -> i32;
    fn rw(&self) -> i32;
    fn rh(&self) -> i32;
}

impl<T: RectLike> RectLike for &T {
    fn rx(&self) -> i32 {
        (*self).rx()
    }
    fn ry(&self) -> i32 {
        (*self).ry()
    }
    fn rw(&self) -> i32 {
        (*self).rw()
    }
    fn rh(&self) -> i32 {
        (*self).rh()
    }
}

impl RectLike for Rect {
    fn rx(&self) -> i32 {
        self.x
    }
    fn ry(&self) -> i32 {
        self.y
    }
    fn rw(&self) -> i32 {
        self.w
    }
    fn rh(&self) -> i32 {
        self.h
    }
}

impl RectLike for (i32, i32, i32, i32) {
    fn rx(&self) -> i32 {
        self.0
    }
    fn ry(&self) -> i32 {
        self.1
    }
    fn rw(&self) -> i32 {
        self.2
    }
    fn rh(&self) -> i32 {
        self.3
    }
}

impl RectLike for (u32, u32, u32, u32) {
    fn rx(&self) -> i32 {
        self.0 as i32
    }
    fn ry(&self) -> i32 {
        self.1 as i32
    }
    fn rw(&self) -> i32 {
        self.2 as i32
    }
    fn rh(&self) -> i32 {
        self.3 as i32
    }
}

/// A game-side rect (used by the program's own `cell_rect`); converts into a `Rect`.
pub trait RectInto {
    fn to_rect(&self) -> Rect;
}

impl<T: RectLike> RectInto for T {
    fn to_rect(&self) -> Rect {
        Rect::new(self.rx(), self.ry(), self.rw(), self.rh())
    }
}

/// pygame.math.Vector2 / pygame.Vector2
/// python: iter(x, y)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vector2 {
    pub x: f32,
    pub y: f32,
}

impl Vector2 {
    pub fn new(x: f32, y: f32) -> Vector2 {
        Vector2 { x, y }
    }
    pub fn length(&self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn distance_to(&self, other: &Vector2) -> f32 {
        let dx = other.x - self.x;
        let dy = other.y - self.y;
        (dx * dx + dy * dy).sqrt()
    }
    pub fn rotate(&self, angle_deg: f32) -> Vector2 {
        let a = angle_deg.to_radians();
        Vector2 {
            x: self.x * a.cos() - self.y * a.sin(),
            y: self.x * a.sin() + self.y * a.cos(),
        }
    }
}

impl From<(i32, i32)> for Vector2 {
    fn from(v: (i32, i32)) -> Vector2 {
        Vector2::new(v.0 as f32, v.1 as f32)
    }
}

impl From<[i32; 2]> for Vector2 {
    fn from(v: [i32; 2]) -> Vector2 {
        Vector2::new(v[0] as f32, v[1] as f32)
    }
}

impl std::ops::Add for Vector2 {
    type Output = Vector2;
    fn add(self, rhs: Vector2) -> Vector2 {
        Vector2::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Vector2 {
    type Output = Vector2;
    fn sub(self, rhs: Vector2) -> Vector2 {
        Vector2::new(self.x - rhs.x, self.y - rhs.y)
    }
}

pub trait IntoF32 {
    fn to_f32(self) -> f32;
}

impl IntoF32 for f32 {
    fn to_f32(self) -> f32 {
        self
    }
}

impl IntoF32 for f64 {
    fn to_f32(self) -> f32 {
        self as f32
    }
}

impl IntoF32 for i32 {
    fn to_f32(self) -> f32 {
        self as f32
    }
}

impl IntoF32 for u32 {
    fn to_f32(self) -> f32 {
        self as f32
    }
}

#[allow(non_snake_case)]
pub fn Vector2(x: impl IntoF32, y: impl IntoF32) -> Vector2 {
    Vector2::new(x.to_f32(), y.to_f32())
}

/// pygame.Rect. `w`/`h` are sizes like pygame's; they may be negative.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[allow(non_snake_case)]
pub fn Rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(x, y, w, h)
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn with_center(mut self, center: impl Point2) -> Rect {
        self.x = center.px() - self.w / 2;
        self.y = center.py() - self.h / 2;
        self
    }
    pub fn with_topright(mut self, pos: impl Point2) -> Rect {
        self.x = pos.px() - self.w;
        self.y = pos.py();
        self
    }
    /// pygame.Rect((x, y), (w, h))
    pub fn from_pos_size(pos: impl Point2, size: impl Point2) -> Rect {
        Rect::new(pos.px(), pos.py(), size.px(), size.py())
    }
    pub fn left(&self) -> i32 {
        self.x.min(self.x + self.w)
    }
    pub fn right(&self) -> i32 {
        (self.x + self.w).max(self.x)
    }
    pub fn top(&self) -> i32 {
        self.y.min(self.y + self.h)
    }
    pub fn bottom(&self) -> i32 {
        (self.y + self.h).max(self.y)
    }
    pub fn width(&self) -> i32 {
        self.w.abs()
    }
    pub fn height(&self) -> i32 {
        self.h.abs()
    }
    /// pygame.Rect.inflate_ip(dx, dy)
    pub fn inflate_ip(&mut self, dx: i32, dy: i32) {
        let cx = self.x + self.w / 2;
        let cy = self.y + self.h / 2;
        self.w += dx;
        self.h += dy;
        self.x = cx - self.w / 2;
        self.y = cy - self.h / 2;
    }
    pub fn clamp(&self, other: &Rect) -> Rect {
        let l = self.left().max(other.left());
        let t = self.top().max(other.top());
        let r = self.right().min(other.right());
        let b = self.bottom().min(other.bottom());
        if r < l || b < t {
            return Rect::new(r, b, 0, 0);
        }
        Rect::new(l, t, r - l, b - t)
    }
}

impl From<Rect> for (i32, i32, i32, i32) {
    fn from(r: Rect) -> (i32, i32, i32, i32) {
        (r.x, r.y, r.w, r.h)
    }
}

/// pygame.time.Clock
#[derive(Clone, Debug)]
pub struct Clock {
    last: std::time::Instant,
    epoch: std::time::Instant,
    limit_secs: f64,
}

#[allow(non_snake_case)]
pub fn Clock() -> Clock {
    Clock::new()
}

impl Clock {
    pub fn new() -> Clock {
        let now = std::time::Instant::now();
        Clock {
            last: now,
            epoch: now,
            limit_secs: 0.0,
        }
    }
    /// Seconds since the clock was created (pygame.time.get_ticks() / 1000).
    pub fn elapsed_secs(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }
    /// Block so frames run at `fps`, then return the milliseconds since the last tick.
    pub fn tick(&mut self, fps: u32) -> i32 {
        let limit = if fps == 0 { 0.0 } else { 1.0 / fps as f64 };
        self.limit_secs = limit;
        let dt = self.last.elapsed().as_secs_f64();
        if limit > 0.0 && dt < limit {
            std::thread::sleep(std::time::Duration::from_secs_f64(limit - dt));
        }
        let elapsed = self.last.elapsed();
        self.last = std::time::Instant::now();
        elapsed.as_millis() as i32
    }
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::new()
    }
}

pub const SRCALPHA: u32 = 0x0001_0000;

pub trait SurfaceSize {
    fn to_wh(self) -> (usize, usize);
}

impl SurfaceSize for (i32, i32) {
    fn to_wh(self) -> (usize, usize) {
        (self.0.max(0) as usize, self.1.max(0) as usize)
    }
}

impl SurfaceSize for (u32, u32) {
    fn to_wh(self) -> (usize, usize) {
        (self.0 as usize, self.1 as usize)
    }
}

impl SurfaceSize for (usize, usize) {
    fn to_wh(self) -> (usize, usize) {
        (self.0, self.1)
    }
}

#[allow(non_snake_case)]
pub fn Surface(size: impl SurfaceSize, _flags: u32) -> Surface {
    let (w, h) = size.to_wh();
    Surface::new(w, h)
}

#[derive(Debug, Default)]
struct SurfaceData {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

/// A pygame surface. A shared handle to pixel data.
#[derive(Clone, Debug, Default)]
pub struct Surface {
    data: Arc<Mutex<SurfaceData>>,
}

impl Surface {
    pub fn new(width: usize, height: usize) -> Surface {
        Surface {
            data: Arc::new(Mutex::new(SurfaceData {
                width,
                height,
                pixels: vec![0; width * height],
            })),
        }
    }

    pub fn get_width(&self) -> usize {
        self.data.lock().unwrap().width
    }

    pub fn get_height(&self) -> usize {
        self.data.lock().unwrap().height
    }

    pub fn get_size(&self) -> (usize, usize) {
        let guard = self.data.lock().unwrap();
        (guard.width, guard.height)
    }

    pub fn get_rect(&self) -> Rect {
        let guard = self.data.lock().unwrap();
        Rect::new(0, 0, guard.width as i32, guard.height as i32)
    }

    pub fn pixels(&self) -> Vec<u32> {
        self.data.lock().unwrap().pixels.clone()
    }

    /// Fill the whole surface (or `area`, when given). Alpha in the colour blends.
    pub fn fill<C: IntoColor>(&self, color: C) {
        self.fill_area(color, None);
    }

    /// python: fill(color, rect=None)
    pub fn fill_area<C: IntoColor>(&self, color: C, area: Option<Rect>) {
        let c = color.color_of();
        let (r, g, b, a) = unpack(c);
        if a == 0 {
            return;
        }
        let r8 = clamp_i32(r as i32);
        let g8 = clamp_i32(g as i32);
        let b8 = clamp_i32(b as i32);
        let mut guard = self.data.lock().unwrap();
        let w = guard.width;
        let h = guard.height;
        if w == 0 || h == 0 {
            return;
        }
        let (x0, y0, x1, y1) = match area {
            None => (0, 0, w as i32, h as i32),
            Some(r) => {
                let x0 = r.left().max(0);
                let y0 = r.top().max(0);
                let x1 = r.right().min(w as i32);
                let y1 = r.bottom().min(h as i32);
                if x1 < x0 || y1 < y0 {
                    (0, 0, 0, 0)
                } else {
                    (x0, y0, x1, y1)
                }
            }
        };
        for py in y0..y1 {
            let row = py as usize * w;
            for px in x0..x1 {
                let idx = row + px as usize;
                if a == 255 {
                    guard.pixels[idx] = ((r8 as u32) << 16) | ((g8 as u32) << 8) | b8 as u32 | 0xFF00_0000;
                } else {
                    blend_at(&mut guard.pixels[idx], r8, g8, b8, a);
                }
            }
        }
    }

    pub fn set_at(&self, x: i32, y: i32, color: impl IntoColor) {
        let mut guard = self.data.lock().unwrap();
        let w = guard.width;
        let h = guard.height;
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            return;
        }
        let (r, g, b, a) = unpack(color.color_of());
        let idx = (y as usize) * w + (x as usize);
        if a == 255 {
            guard.pixels[idx] = ((r as u32) << 16) | ((g as u32) << 8) | b as u32 | 0xFF00_0000;
        } else if a > 0 {
            blend_at(&mut guard.pixels[idx], r, g, b, a);
        }
    }

    pub fn get_at(&self, x: i32, y: i32) -> Option<u32> {
        let guard = self.data.lock().unwrap();
        let w = guard.width;
        let h = guard.height;
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            return None;
        }
        Some(guard.pixels[(y as usize) * w + (x as usize)])
    }

    /// pygame.Surface.blit(source, dest). Negative destinations clip.
    pub fn blit(&self, source: &Surface, dest: impl Point2) {
        let (sw, sh, source_pixels) = {
            let guard = source.data.lock().unwrap();
            (guard.width as i32, guard.height as i32, guard.pixels.clone())
        };
        let dx = dest.px();
        let dy = dest.py();

        let mut guard = self.data.lock().unwrap();
        let dw = guard.width as i32;
        let dh = guard.height as i32;
        if dw == 0 || dh == 0 {
            return;
        }

        let sx_start = 0.max(-dx);
        let sx_end = sw.min(dw - dx);
        let sy_start = 0.max(-dy);
        let sy_end = sh.min(dh - dy);

        for sy in sy_start..sy_end {
            for sx in sx_start..sx_end {
                let sp = source_pixels[(sy as usize) * sw as usize + (sx as usize)];
                let a = (sp >> 24) & 0xFF;
                if a == 0 {
                    continue;
                }
                let idx = (dy + sy) as usize * guard.width + (dx + sx) as usize;
                if a == 255 {
                    guard.pixels[idx] = sp | 0xFF00_0000;
                } else {
                    blend_at(
                        &mut guard.pixels[idx],
                        ((sp >> 16) & 0xFF) as i32,
                        ((sp >> 8) & 0xFF) as i32,
                        (sp & 0xFF) as i32,
                        a as i32,
                    );
                }
            }
        }
    }

    /// Copy an area of this surface into a new one.
    pub fn sub_surface(&self, area: Rect) -> Surface {
        let (width, height, pixels) = {
            let guard = self.data.lock().unwrap();
            (guard.width, guard.height, guard.pixels.clone())
        };
        let r = area.clamp(&Rect::new(0, 0, width as i32, height as i32));
        let w = (r.right() - r.left()).max(0);
        let h = (r.bottom() - r.top()).max(0);
        let out = Surface::new(w as usize, h as usize);
        let mut out_guard = out.data.lock().unwrap();
        for sy in r.top().max(0)..r.bottom().max(0) {
            for sx in r.left().max(0)..r.right().max(0) {
                out_guard.pixels[(sy - r.top()) as usize * w as usize + (sx - r.left()) as usize] =
                    pixels[sy as usize * width + sx as usize];
            }
        }
        drop(out_guard);
        out
    }
}

fn unpack(c: Color) -> (i32, i32, i32, i32) {
    match c {
        Color::Rgb(r, g, b) => (r as i32, g as i32, b as i32, 255),
        Color::Rgba(r, g, b, a) => (r as i32, g as i32, b as i32, a as i32),
    }
}

fn clamp_i32(v: i32) -> i32 {
    v.clamp(0, 255)
}

/// Alpha-blend `src` over the colour already stored in `dst`.
fn blend_at(dst: &mut u32, sr: i32, sg: i32, sb: i32, sa: i32) {
    let da = ((*dst >> 24) & 0xFF) as i32;
    let a = sa + (da * (255 - sa)) / 255;
    if a == 0 {
        return;
    }
    let dr = ((*dst >> 16) & 0xFF) as i32;
    let dg = ((*dst >> 8) & 0xFF) as i32;
    let db = (*dst & 0xFF) as i32;
    let nr = (sr * sa + dr * da * (255 - sa) / 255) / a;
    let ng = (sg * sa + dg * da * (255 - sa) / 255) / a;
    let nb = (sb * sa + db * da * (255 - sa) / 255) / a;
    *dst = ((clamp_i32(nr) as u32) << 16) | ((clamp_i32(ng) as u32) << 8) | clamp_i32(nb) as u32
        | ((a.clamp(0, 255) as u32) << 24);
}

/// pygame.draw
pub mod draw {
    use super::{unpack, Color, IntoColor, Point2, RectInto, RectLike, Surface};

    /// pygame.draw.rect(surface, color, rect, width=0, border_radius=0).
    /// python: rect(surface, color, rect, width=0, border_radius=0)
    pub fn rect<S: RectLike, C: IntoColor + Copy>(
        surface: &Surface,
        color: C,
        r: S,
        width: i32,
        border_radius: i32,
    ) {
        let mut rr = r.to_rect();
        if rr.w < 0 {
            rr.x += rr.w;
            rr.w = -rr.w;
        }
        if rr.h < 0 {
            rr.y += rr.h;
            rr.h = -rr.h;
        }
        if rr.w <= 0 || rr.h <= 0 {
            return;
        }
        let rad = border_radius.min(rr.w / 2).min(rr.h / 2);
        let (sw, sh) = (surface.get_width() as i32, surface.get_height() as i32);

        // Fill the interior, optionally rounded at the corners.
        if width == 0 || rad > 0 {
            let _inner_w = rr.w - 2 * width;
            let _inner_h = rr.h - 2 * width;
            for py in (rr.top().max(0))..rr.bottom().min(sh) {
                for px in (rr.left().max(0))..rr.right().min(sw) {
                    let inside = if rad > 0 && width == 0 {
                        rounded_contains(rr.x, rr.y, rr.w, rr.h, rad, px, py)
                    } else if width > 0 {
                        // outside the outer rect is already excluded; keep the inner hole empty
                        !(px >= rr.left() + width
                            && px < rr.right() - width
                            && py >= rr.top() + width
                            && py < rr.bottom() - width)
                    } else {
                        true
                    };
                    if inside {
                        surface.set_at(px, py, color);
                    }
                }
            }
        }

        // Outline (pygame draws the border after filling).
        if width > 0 {
            let w = width.min(rr.w / 2 + 1).min(rr.h / 2 + 1);
            for i in 0..w {
                for px in rr.left()..rr.right() {
                    surface.set_at(px, rr.top() + i, color);
                    surface.set_at(px, rr.bottom() - 1 - i, color);
                }
                for py in rr.top()..rr.bottom() {
                    surface.set_at(rr.left() + i, py, color);
                    surface.set_at(rr.right() - 1 - i, py, color);
                }
            }
        }
    }

    fn rounded_contains(x: i32, y: i32, w: i32, h: i32, rad: i32, px: i32, py: i32) -> bool {
        if px < x || py < y || px >= x + w || py >= y + h {
            return false;
        }
        let in_x = px < x + rad || px >= x + w - rad;
        let in_y = py < y + rad || py >= y + h - rad;
        if !(in_x && in_y) {
            return true;
        }
        let cx = if px < x + rad { x + rad } else { x + w - rad - 1 };
        let cy = if py < y + rad { y + rad } else { y + h - rad - 1 };
        let dx = (px - cx).pow(2);
        let dy = (py - cy).pow(2);
        dx + dy <= ((rad as i64) * (rad as i64) + rad as i64) as i32
    }

    /// pygame.draw.circle(surface, color, center, radius, width=0)
    /// python: circle(surface, color, center, radius)
    pub fn circle<P: Point2, C: IntoColor + Clone>(
        surface: &Surface,
        color: C,
        center: P,
        radius: i32,
    ) {
        let cx = center.px();
        let cy = center.py();
        if radius < 0 {
            return;
        }
        let r2 = (radius as i64) * (radius as i64);
        let (sw, sh) = (surface.get_width() as i32, surface.get_height() as i32);
        for py in (cy - radius).max(0)..(cy + radius).min(sh) {
            for px in (cx - radius).max(0)..(cx + radius).min(sw) {
                let dx = (px - cx) as i64;
                let dy = (py - cy) as i64;
                if dx * dx + dy * dy <= r2 {
                    surface.set_at(px, py, color.clone());
                }
            }
        }
    }

    /// pygame.draw.line(surface, color, start, end, width=1)
    /// python: line(surface, color, start_pos, end_pos, width=1)
    pub fn line<S: Point2, E: Point2, C: IntoColor + Clone>(
        surface: &Surface,
        color: C,
        start: S,
        end: E,
        width: i32,
    ) {
        let (x0, y0) = (start.px(), start.py());
        let (x1, y1) = (end.px(), end.py());
        let half = width / 2;
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let cx = (x0 as f64 + (x1 - x0) as f64 * t).round() as i32;
            let cy = (y0 as f64 + (y1 - y0) as f64 * t).round() as i32;
            for oy in 0..width.max(1) {
                for ox in 0..width.max(1) {
                    surface.set_at(cx - half + ox, cy - half + oy, color.clone());
                }
            }
        }
    }

    /// pygame.draw.lines(surface, color, closed, points, width=1)
    pub fn polyline<P: Point2 + Clone, C: IntoColor + Clone>(
        surface: &Surface,
        color: C,
        points: &[P],
        width: i32,
    ) {
        for pair in points.windows(2) {
            line(surface, color.clone(), pair[0].clone(), pair[1].clone(), width);
        }
    }

    /// pygame.draw.aaline / thick lines with antialiasing are not needed here.
    pub fn aaline<S: Point2, E: Point2, C: IntoColor + Clone>(
        surface: &Surface,
        color: C,
        start: S,
        end: E,
    ) {
        line(surface, color, start, end, 1);
    }

    /// pygame.draw.polygon
    pub fn polygon<P: Point2, C: IntoColor>(surface: &Surface, color: C, points: &[P]) {
        if points.len() < 3 {
            return;
        }
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        for p in points {
            min_y = min_y.min(p.py());
            max_y = max_y.max(p.py());
        }
        for py in min_y..=max_y {
            let mut xs: Vec<i32> = Vec::new();
            for i in 0..points.len() {
                let a = &points[i];
                let b = &points[(i + 1) % points.len()];
                let (ay, by) = (a.py(), b.py());
                if (ay <= py && by > py) || (by <= py && ay > py) {
                    let t = (py - ay) as f32 / (by - ay) as f32;
                    xs.push((a.px() as f32 + (b.px() - a.px()) as f32 * t).round() as i32);
                }
            }
            xs.sort_unstable();
            for pair in xs.chunks(2) {
                if pair.len() == 2 {
                    let c = color_parts(color.color_of());
                    let actual_color = Color::Rgba(c.0 as u8, c.1 as u8, c.2 as u8, c.3 as u8);
                    for px in pair[0]..=pair[1] {
                        surface.set_at(px, py, actual_color);
                    }
                }
            }
        }
    }

    /// Exposed so `font` can reuse the same unpacking.
    pub fn color_parts(c: Color) -> (i32, i32, i32, i32) {
        unpack(c)
    }
}
/// pygame.font
pub mod font {
    use super::{clamp_i32, Surface};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    /// A loaded face. `metrics` is (advance, ascent, descent).
    struct FaceData {
        face: fontdue::Font,
        metrics: HashMap<u32, (fontdue::Metrics, Vec<u8>, usize)>,
    }

    fn faces() -> &'static Mutex<HashMap<String, Option<FaceData>>> {
        static FACES: OnceLock<Mutex<HashMap<String, Option<FaceData>>>> = OnceLock::new();
        FACES.get_or_init(|| Mutex::new(HashMap::new()))
    }

    const CANDIDATES: &[&str] = &[
        "consola.ttf",
        "Consola.ttf",
        "couriernew.ttf",
        "CourierNew.ttf",
        "DejaVuSansMono.ttf",
        "arial.ttf",
        "Arial.ttf",
        "segoeui.ttf",
    ];

    fn load_face(name: &str, _size: f32) -> Option<FaceData> {
        let mut paths: Vec<String> = Vec::new();
        let n = name.trim().to_lowercase();
        for alias in n.split(|c| c == ',' || c == ':' || c == ' ') {
            let a = alias.trim();
            if a.is_empty() {
                continue;
            }
            paths.push(format!("{}/{}.ttf", super::FONT_DIR, a));
            paths.push(format!("{}/{}.ttf", super::FONT_DIR, capitalize(a)));
        }
        for c in CANDIDATES {
            paths.push(format!("{}/{}", super::FONT_DIR, c));
        }

        let mut settings = fontdue::FontSettings::default();
        for p in &paths {
            if !std::path::Path::new(p).exists() {
                continue;
            }
            settings.collection_index = 0;
            if let Ok(bytes) = std::fs::read(p) {
                match fontdue::Font::from_bytes(bytes, settings.clone()) {
                    Ok(f) => return Some(FaceData { face: f, metrics: HashMap::new() }),
                    Err(_) => {}
                }
            }
        }

        // Last resort: any .ttf we can find.
        let mut fallback = None;
        for c in CANDIDATES {
            let p = format!("{}/{}", super::FONT_DIR, c);
            if std::path::Path::new(&p).exists() {
                fallback = Some(p);
                break;
            }
        }
        let path = fallback?;
        settings.collection_index = 0;
        let data = std::fs::read(&path).ok()?;
        let face = fontdue::Font::from_bytes(data, settings).ok()?;
        Some(FaceData { face, metrics: HashMap::new() })
    }

    fn capitalize(s: &str) -> String {
        let mut c = s.chars();
        match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    }
    pub trait FontName {
        fn to_font_name(&self) -> Option<String>;
    }

    impl FontName for &str {
        fn to_font_name(&self) -> Option<String> {
            Some(self.to_string())
        }
    }

    impl FontName for &String {
        fn to_font_name(&self) -> Option<String> {
            Some((*self).clone())
        }
    }

    impl FontName for String {
        fn to_font_name(&self) -> Option<String> {
            Some(self.clone())
        }
    }

    impl FontName for Option<&str> {
        fn to_font_name(&self) -> Option<String> {
            self.map(|s| s.to_string())
        }
    }

    pub fn init() {}

    struct SysFontWorker<'a> {
        name: &'a str,
        size: i32,
        bold: bool,
    }

    impl<'a> SysFontWorker<'a> {
        pub fn render<C: super::IntoColor>(&self, text: &str, antialias: bool, color: C) -> Surface {
            let size = self.size.max(4) as f32;
            self.ensure_face(size);
            let (r, g, b, a) = crate::draw::color_parts(color.color_of());

            // Layout pass first so the surface is exactly the right size.
            let mut lines: Vec<&str> = text.split('\n').collect();
            if lines.is_empty() {
                lines.push("");
            }
            let (mut max_w, mut asc, mut desc) = (0i32, 0f32, 0f32);
            for line in &lines {
                let lw = self.measure_line(line, size);
                if lw > max_w {
                    max_w = lw;
                }
                let (a, d) = self.face_metrics(size).unwrap_or((size * 0.8, size * 0.2));
                asc = asc.max(a);
                desc = desc.max(d);
            }
            let w = max_w;
            let ascent = asc;
            let descent = desc;

            let sw = (w + 4).max(1) as usize;
            let line_h = ascent + descent + 4.0;
            let sh = ((ascent + descent + 6.0) + (lines.len().saturating_sub(1) as f32) * line_h)
                .ceil()
                .max(1.0) as usize;
            let out = Surface::new(sw, sh);
            if a == 0 {
                return out;
            }

            let baseline = ascent.round();
            for (li, line) in lines.iter().enumerate() {
                let y_base = baseline + li as f32 * line_h;
                self.render_line(
                    &out,
                    line,
                    size,
                    antialias,
                    r,
                    g,
                    b,
                    a,
                    y_base,
                );
            }
            let _ = (w, descent);
            out
        }

        fn measure_line(&self, line: &str, size: f32) -> i32 {
            self.ensure_face(size);
            let mut total = 0f32;
            for ch in line.chars() {
                if let Some((m, _, _)) = self.glyph(ch, size) {
                    total += m.advance_width;
                } else {
                    total += size * 0.5;
                }
            }
            total.round() as i32
        }

        fn face_metrics(&self, size: f32) -> Option<(f32, f32)> {
            self.ensure_face(size);
            let guard = faces().lock().ok()?;
            let k = key(self.name, self.size, self.bold);
            let fd = guard.get(&k).or_else(|| guard.get(&key(self.name, self.size, false)))?.as_ref()?;
            let m = fd.face.horizontal_line_metrics(size)?;
            Some((m.ascent, m.descent))
        }

        fn ensure_face(&self, size: f32) {
            let mut guard = match faces().lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let k = key(self.name, self.size, self.bold);
            if guard.get(&k).and_then(|opt| opt.as_ref()).is_some() {
                return;
            }
            let mut fd = load_face(self.name, size);
            if fd.is_none() && self.name.ends_with('s') {
                fd = load_face(&self.name[..self.name.len() - 1], size);
            }
            if fd.is_none() {
                for &cand in CANDIDATES {
                    fd = load_face(cand, size);
                    if fd.is_some() {
                        break;
                    }
                }
            }
            guard.insert(k, fd);
        }

        fn render_line(
            &self,
            out: &Surface,
            line: &str,
            size: f32,
            antialias: bool,
            r: i32,
            g: i32,
            b: i32,
            a: i32,
            y_base: f32,
        ) {
            self.ensure_face(size);
            let mut pen = 0f32;
            for ch in line.chars() {
                if let Some((m, bitmap, _)) = self.glyph(ch, size) {
                    let w = m.width as i32;
                    let h = m.height as i32;
                    let ox = (pen + m.xmin as f32).round() as i32;
                    let oy = y_base.round() as i32 - m.ymin as i32 - h;
                    for gy in 0..h {
                        for gx in 0..w {
                            let cov = bitmap[(gy * w + gx) as usize];
                            if cov == 0 || (!antialias && cov < 128) {
                                continue;
                            }
                            let alpha = if antialias {
                                ((cov as u32 * a as u32) / 255) as u8
                            } else {
                                a as u8
                            };
                            if alpha == 0 {
                                continue;
                            }
                            out.set_at(ox + gx, oy + gy, super::Color::Rgba(r as u8, g as u8, b as u8, alpha));
                        }
                    }
                    pen += m.advance_width;
                } else {
                    pen += size * 0.5;
                }
            }
        }

        fn glyph(&self, ch: char, size: f32) -> Option<(fontdue::Metrics, Vec<u8>, usize)> {
            self.ensure_face(size);
            let k = key(self.name, self.size, self.bold);
            let mut guard = faces().lock().ok()?;
            let fd = guard.get_mut(&k)?.as_mut()?;
            if let Some(hit) = fd.metrics.get(&(ch as u32)) {
                return Some((hit.0.clone(), hit.1.clone(), hit.2));
            }
            let (metrics, bitmap) = fd.face.rasterize(ch, size);
            let adv = metrics.advance_width as usize;
            let val = (metrics, bitmap, adv);
            fd.metrics.insert(ch as u32, val.clone());
            Some(val)
        }
    }

    fn key(name: &str, size: i32, bold: bool) -> String {
        format!("{}:{}:{}", name.to_lowercase(), size, bold as u8)
    }

    #[derive(Clone, Debug, Default)]
    pub struct Font {
        pub name: Option<String>,
        pub size: i32,
        pub bold: bool,
        pub italic: bool,
    }

    impl Font {
        pub fn render<C: super::IntoColor>(&self, text: &str, antialias: bool, color: C) -> Surface {
            let name = self.name.as_deref().unwrap_or("consolas");
            let worker = SysFontWorker {
                name,
                size: self.size,
                bold: self.bold,
            };
            worker.render(text, antialias, color)
        }
    }

    pub type SysFont = Font;

    #[allow(non_snake_case)]
    pub fn SysFont(name: impl FontName, size: i32, bold: bool) -> Font {
        Font {
            name: name.to_font_name(),
            size,
            bold,
            italic: false,
        }
    }

    #[allow(non_snake_case)]
    pub fn Font(name: impl FontName, size: i32) -> Font {
        Font {
            name: name.to_font_name(),
            size,
            bold: false,
            italic: false,
        }
    }

    /// Keep the unused-import warning honest for clamp_i32 users of this module.
    pub fn clamp(v: i32) -> i32 {
        clamp_i32(v)
    }
}

// ---------------------------------------------------------------------------
// Events and keyboard state (shared across display/key/event/quit)
// ---------------------------------------------------------------------------

pub const QUIT: u32 = 0x1001;
pub const KEYDOWN: u32 = 0x1002;
pub const KEYUP: u32 = 0x1003;

pub const K_UP: u32 = 0x4000_0052;
pub const K_DOWN: u32 = 0x4000_0051;
pub const K_LEFT: u32 = 0x4000_0050;
pub const K_RIGHT: u32 = 0x4000_004F;
pub const K_RETURN: u32 = 0x000D;
pub const K_SPACE: u32 = 0x0020;
pub const K_ESCAPE: u32 = 0x001B;

#[allow(non_upper_case_globals)]
pub const K_a: u32 = 'a' as u32;
#[allow(non_upper_case_globals)]
pub const K_d: u32 = 'd' as u32;
#[allow(non_upper_case_globals)]
pub const K_m: u32 = 'm' as u32;
#[allow(non_upper_case_globals)]
pub const K_p: u32 = 'p' as u32;
#[allow(non_upper_case_globals)]
pub const K_r: u32 = 'r' as u32;
#[allow(non_upper_case_globals)]
pub const K_s: u32 = 's' as u32;
#[allow(non_upper_case_globals)]
pub const K_w: u32 = 'w' as u32;

fn minifb_key(code: minifb::Key) -> Option<u32> {
    use minifb::Key::*;
    Some(match code {
        Up => K_UP,
        Down => K_DOWN,
        Left => K_LEFT,
        Right => K_RIGHT,
        Enter | NumPadEnter => K_RETURN,
        Space => K_SPACE,
        Escape => K_ESCAPE,
        A => K_a,
        D => K_d,
        M => K_m,
        P => K_p,
        R => K_r,
        S => K_s,
        W => K_w,
        B => 'b' as u32,
        C => 'c' as u32,
        E => 'e' as u32,
        F => 'f' as u32,
        G => 'g' as u32,
        H => 'h' as u32,
        I => 'i' as u32,
        J => 'j' as u32,
        K => 'k' as u32,
        L => 'l' as u32,
        N => 'n' as u32,
        O => 'o' as u32,
        Q => 'q' as u32,
        T => 't' as u32,
        U => 'u' as u32,
        V => 'v' as u32,
        X => 'x' as u32,
        Y => 'y' as u32,
        Z => 'z' as u32,
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
pub struct Event {
    pub r#type: u32,
    pub key: u32,
    pub mod_: u32,
}

impl Event {
    pub fn new(type_: u32) -> Event {
        Event {
            r#type: type_,
            key: 0,
            mod_: 0,
        }
    }

    pub fn dict(&self) -> HashMap<&'static str, i32> {
        let mut d = HashMap::new();
        d.insert("type", self.r#type as i32);
        d.insert("key", self.key as i32);
        d
    }
}

#[allow(non_snake_case)]
pub fn Event(type_: u32) -> Event {
    Event::new(type_)
}

struct Shared {
    events: Vec<Event>,
    pressed: HashSet<u32>,
    window_open: bool,
    initialized: bool,
}

impl Shared {
    fn new() -> Shared {
        Shared {
            events: Vec::new(),
            pressed: HashSet::new(),
            window_open: false,
            initialized: false,
        }
    }
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Shared::new()))
}

/// pygame.init — opens the window on first use. Safe to call again.
pub fn init() -> i32 {
    let mut s = shared().lock().unwrap();
    if !s.initialized {
        s.initialized = true;
        s.window_open = false; // display.set_mode creates it lazily
        s.pressed.clear();
        let _ = std::io::stdout().flush();
    }
    0
}

/// pygame.quit — closes the window and drops queued events.
pub fn quit() -> () {
    if let Ok(mut s) = shared().lock() {
        s.window_open = false;
        s.events.clear();
        s.pressed.clear();
    }
    mixer_stop();
}

/// pygame.display
pub mod display {
    use super::{minifb_key, shared, Surface, K_RETURN};
    use std::sync::{Mutex, OnceLock};
    use minifb::{KeyRepeat, Window, WindowOptions};

    struct Win {
        window: Window,
    }
    struct UnsafeWinWrapper(Option<Win>);
    unsafe impl Send for UnsafeWinWrapper {}
    unsafe impl Sync for UnsafeWinWrapper {}

    static SCREEN: OnceLock<Mutex<Option<Surface>>> = OnceLock::new();
    static PRESENTED: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();

    fn screen_storage() -> &'static Mutex<Option<Surface>> {
        SCREEN.get_or_init(|| Mutex::new(None))
    }

    fn presented_storage() -> &'static Mutex<Vec<u32>> {
        PRESENTED.get_or_init(|| Mutex::new(Vec::new()))
    }

    pub fn presented() -> Vec<u32> {
        presented_storage().lock().unwrap().clone()
    }

    fn win() -> &'static mut Option<Win> {
        static mut WIN_PTR: *mut Option<Win> = std::ptr::null_mut();
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            let wrapper = Box::leak(Box::new(UnsafeWinWrapper(None)));
            unsafe {
                WIN_PTR = &mut wrapper.0;
            }
        });
        unsafe { &mut *WIN_PTR }
    }

    fn ensure(size: (usize, usize), _caption: Option<&str>) {
        let mut s = shared().lock().unwrap();
        if !s.initialized {
            s.initialized = true;
        }
        if s.window_open {
            return;
        }
        s.window_open = true;
        drop(s);

        let opts = WindowOptions::default();
        let window = match Window::new("Snake", size.0, size.1, opts) {
            Ok(w) => w,
            Err(_) => return,
        };
        *win() = Some(Win { window });
    }

    /// pygame.display.set_mode((w, h)) -> Surface. The surface is the back buffer;
    /// `display.flip()` shows it. If no window can be opened this still returns a
    /// usable surface so drawing code runs unchanged.
    pub fn set_mode(size: (usize, usize)) -> Surface {
        ensure(size, None);
        poll();
        let surf = Surface::new(size.0, size.1);
        *screen_storage().lock().unwrap() = Some(surf.clone());
        surf
    }

    pub fn set_caption(title: &str) -> Option<String> {
        if let Some(w) = win().as_mut() {
            w.window.set_title(title);
        }
        Some(title.to_string())
    }

    pub fn get_caption() -> String {
        match win() {
            Some(_w) => String::new(),
            None => "Snake".to_string(),
        }
    }

    /// Show the back buffer and pump input into the event queue.
    pub fn flip() {
        if let Some(surf) = screen_storage().lock().unwrap().as_ref() {
            let pixels = surf.pixels();
            let (w, h) = surf.get_size();
            if let Some(w_ref) = win().as_mut() {
                let _ = w_ref.window.update_with_buffer(&pixels, w, h);
            }
            *presented_storage().lock().unwrap() = pixels;
        }
        poll();
    }

    pub fn record_close() {
        if let Ok(mut s) = shared().lock() {
            s.window_open = false;
            s.events.push(crate::Event {
                r#type: crate::QUIT,
                key: 0,
                mod_: 0,
            });
        }
    }

    pub fn get_size() -> (usize, usize) {
        if let Some(surf) = screen_storage().lock().unwrap().as_ref() {
            return surf.get_size();
        }
        match win() {
            Some(w) => {
                let (width, height) = w.window.get_size();
                (width, height)
            }
            None => (0, 0),
        }
    }

    fn poll() {
        let mut s = shared().lock().unwrap();
        if !s.initialized {
            s.initialized = true;
        }
        // Drain minifb's queue.
        loop {
            let item = match win() {
                Some(w) => {
                    w.window.update();
                    if !w.window.is_open() && s.window_open {
                        drop(s);
                        record_close();
                        s = shared().lock().unwrap();
                    } else if !w.window.is_open() {
                        s.window_open = false;
                    }
                    let keys = w.window.get_keys_pressed(KeyRepeat::No);
                    let mouse_pos = w.window.get_mouse_pos(minifb::MouseMode::Clamp);
                    let left_mouse = w.window.get_mouse_down(minifb::MouseButton::Left);
                    struct MouseStateWrapper { left: bool }
                    Ok::<(Vec<minifb::Key>, Option<(f32, f32)>, MouseStateWrapper), minifb::Error>((
                        keys,
                        mouse_pos,
                        MouseStateWrapper { left: left_mouse },
                    ))
                }
                None => break,
            };
            match item {
                Ok((keys, _mouse_pos, mouse)) => {
                    drop(s);
                    for k in keys {
                        if let Some(code) = minifb_key(k) {
                            super::key::record_down(code);
                        }
                    }
                    if mouse.left {
                        if let Ok(mut s) = shared().lock() {
                            s.events.push(crate::Event { r#type: 0x1004, key: 0, mod_: 0 });
                        }
                    }
                    break;
                }
                Err(_) => break,
            }
        }
        let _ = K_RETURN;
    }
}

/// pygame.event
pub mod event {
    use super::shared;
    pub use super::Event;

    pub fn post(event: Event) {
        if let Ok(mut s) = shared().lock() {
            s.events.push(event);
        }
    }

    /// All queued events since the last call (pygame drains its queue).
    pub fn get() -> Vec<Event> {
        match shared().lock() {
            Ok(mut s) => std::mem::take(&mut s.events),
            Err(_) => Vec::new(),
        }
    }

    /// Clear the queue without consuming events.
    pub fn clear() {
        if let Ok(mut s) = shared().lock() {
            s.events.clear();
        }
    }

    pub fn pump() {}

    pub fn set_allowed_types(_types: &[u32]) -> bool {
        true
    }
}

/// pygame.key
pub mod key {
    use super::{shared, K_RETURN};
    use std::collections::HashSet;

    /// Snapshot of currently held keys. Index with `keys[K_UP]` like pygame's sequence.
    pub struct PressedKeys {
        state: HashSet<u32>,
    }

    impl std::ops::Index<u32> for PressedKeys {
        type Output = bool;
        fn index(&self, i: u32) -> &bool {
            if self.state.contains(&i) {
                &true
            } else {
                &false
            }
        }
    }

    impl std::ops::Index<usize> for PressedKeys {
        type Output = bool;
        fn index(&self, i: usize) -> &bool {
            &self[i as u32]
        }
    }

    pub fn record_down(code: u32) {
        if let Ok(mut s) = shared().lock() {
            s.pressed.insert(code);
            s.events.push(crate::Event {
                r#type: super::KEYDOWN,
                key: code,
                mod_: 0,
            });
        }
    }

    pub fn record_up(code: u32) {
        if let Ok(mut s) = shared().lock() {
            s.pressed.remove(&code);
            s.events.push(crate::Event {
                r#type: super::KEYUP,
                key: code,
                mod_: 0,
            });
        }
    }

    pub fn is_down(code: u32) -> bool {
        if let Ok(s) = shared().lock() {
            s.pressed.contains(&code)
        } else {
            false
        }
    }

    pub fn get_pressed() -> PressedKeys {
        let state = match shared().lock() {
            Ok(s) => s.pressed.clone(),
            Err(_) => HashSet::new(),
        };
        PressedKeys { state }
    }

    /// A key that was pressed since the last frame (approximation of pygame's K_*.
    /// held-state semantics used by the program).
    pub fn get_pressed_key(k: u32) -> bool {
        let _ = K_RETURN;
        is_down(k)
    }

    pub fn set_repeat(_delay: i32, _interval: i32) {}
}

struct MixerGlobal {
    handle: Option<rodio::OutputStreamHandle>,
    sinks: Vec<rodio::Sink>,
}

fn mixer_global() -> &'static Mutex<MixerGlobal> {
    static MIXER: OnceLock<Mutex<MixerGlobal>> = OnceLock::new();
    MIXER.get_or_init(|| {
        let handle = match rodio::OutputStream::try_default() {
            Ok((stream, h)) => {
                std::mem::forget(stream);
                Some(h)
            }
            Err(e) => {
                eprintln!("Audio output device not available: {e}");
                None
            }
        };
        Mutex::new(MixerGlobal {
            handle,
            sinks: Vec::new(),
        })
    })
}

pub fn mixer_get_busy() -> bool {
    let mut g = mixer_global().lock().unwrap();
    g.sinks.retain(|s| !s.empty());
    !g.sinks.is_empty()
}

pub fn mixer_stop() {
    let mut g = mixer_global().lock().unwrap();
    for s in &g.sinks {
        s.stop();
    }
    g.sinks.clear();
}

#[derive(Clone, Debug, Default)]
pub struct Sound {
    bytes: Arc<Vec<u8>>,
    length: f64,
}

impl Sound {
    pub fn new(path: impl AsRef<std::path::Path>) -> Sound {
        let path = path.as_ref();
        match std::fs::read(path) {
            Ok(bytes) => {
                let cursor = std::io::Cursor::new(bytes.clone());
                match rodio::Decoder::new(cursor) {
                    Ok(decoder) => {
                        use rodio::Source as _;
                        let length = decoder
                            .total_duration()
                            .map(|d| d.as_secs_f64())
                            .unwrap_or(0.0);
                        Sound {
                            bytes: Arc::new(bytes),
                            length,
                        }
                    }
                    Err(e) => {
                        eprintln!("Cannot decode sound file {}: {e}", path.display());
                        Sound {
                            bytes: Arc::new(Vec::new()),
                            length: 0.0,
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("Cannot read sound file {}: {e}", path.display());
                Sound {
                    bytes: Arc::new(Vec::new()),
                    length: 0.0,
                }
            }
        }
    }

    pub fn get_length(&self) -> f64 {
        self.length
    }

    pub fn play(&self) {
        if self.bytes.is_empty() || self.length <= 0.0 {
            return;
        }
        let mut g = mixer_global().lock().unwrap();
        if let Some(ref handle) = g.handle {
            match rodio::Sink::try_new(handle) {
                Ok(sink) => {
                    let cursor = std::io::Cursor::new(self.bytes.as_ref().clone());
                    match rodio::Decoder::new(cursor) {
                        Ok(decoder) => {
                            sink.append(decoder);
                            g.sinks.push(sink);
                        }
                        Err(e) => {
                            eprintln!("Cannot decode sound for playback: {e}");
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Cannot create sink for playback: {e}");
                }
            }
        } else {
            eprintln!("No audio device available to play sound");
        }
    }

    pub fn stop(&self) {}
}

#[allow(non_snake_case)]
pub fn Sound(path: impl AsRef<std::path::Path>) -> Sound {
    Sound::new(path)
}

pub use font::Font;

/// pygame.mixer
pub mod mixer {
    pub use super::Sound;

    pub fn get_busy() -> bool {
        super::mixer_get_busy()
    }

    pub fn stop() {
        super::mixer_stop();
    }

    pub fn init() {}
    pub fn quit() {}
}

/// pygame.time
pub mod time {
    use std::sync::OnceLock;
    use std::time::SystemTime;

    /// Milliseconds since an arbitrary process epoch.
    pub fn get_ticks() -> i64 {
        static EPOCH: OnceLock<SystemTime> = OnceLock::new();
        let base = *EPOCH.get_or_init(SystemTime::now);
        match SystemTime::now().duration_since(base) {
            Ok(d) => d.as_millis() as i64,
            Err(_) => 0,
        }
    }

    pub fn delay(ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    pub use super::Clock;
}

/// pygame.math
pub mod math {
    pub use super::Vector2;
}

#[cfg(test)]
mod extra_tests {
    #[test]
    fn vector_rotate_matches_pygame() {
        let v = super::Vector2(1, 0).rotate(90.0);
        assert!((v.x + 1.0).abs() < 1e-3 && (v.y - 1.0).abs() < 1e-3);
    }

    #[test]
    fn rect_and_draw_rounded() {
        let s = super::Surface::new(20, 20);
        super::draw::rect(&s, (255u8, 0u8, 0u8), super::Rect::new(2, 2, 16, 16), 0, 4);
        assert!(s.pixels().iter().any(|p| *p & 0x00FF_FFFF != 0));
    }

    #[test]
    fn clock_ticks() {
        let mut c = super::Clock::new();
        let dt = c.tick(60);
        assert!(dt >= 0 && dt < 1000);
    }
}
