//! The Camera's own signs, on a field of 24: one line, round ends, as thick as the phone's others.
use std::cell::RefCell;
use violet::faceplate::SCALE;
use violet::{Canvas, Color};

const FIELD: f32 = 24.0;
/// How thick a line is on a sign of 24 points.
const LINE: f32 = 1.75;

thread_local! {
    static COVER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Lines on the field, their middle at `at` (points), `side` across, turned by `turn` (a whole turn is 1), so much of them `there`.
fn draw(cv: &mut Canvas, at: (f32, f32), side: f32, turn: f32, there: f32, ink: Color, lines: &[&[(f32, f32)]]) {
    if there < 0.01 || side < 1.0 {
        return;
    }
    let (k, half) = (side / FIELD * SCALE, side * SCALE * 0.75 + 3.0);
    let corner = ((at.0 * SCALE - half).floor(), (at.1 * SCALE - half).floor());
    let w = (2.0 * half).ceil() as usize + 1;
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    let on = |p: (f32, f32)| {
        let (x, y) = ((p.0 - FIELD / 2.0) * k, (p.1 - FIELD / 2.0) * k);
        (x * cos - y * sin + at.0 * SCALE - corner.0, x * sin + y * cos + at.1 * SCALE - corner.1)
    };
    let reach = LINE * k / 2.0 + 0.5;
    COVER.with_borrow_mut(|cover| {
        cover.clear();
        cover.resize(w * w, 0);
        for s in lines.iter().flat_map(|l| l.windows(2)) {
            let (a, b) = (on(s[0]), on(s[1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let over = 1.0 / (dx * dx + dy * dy).max(1e-6);
            let span = |a: f32, b: f32| ((a.min(b) - reach).floor().max(0.0) as usize, ((a.max(b) + reach).ceil().max(0.0) as usize).min(w));
            let ((x0, x1), (y0, y1)) = (span(a.0, b.0), span(a.1, b.1));
            for y in y0..y1 {
                for x in x0..x1 {
                    let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                    let u = ((px * dx + py * dy) * over).clamp(0.0, 1.0);
                    let far = (px - u * dx).hypot(py - u * dy);
                    if far < reach {
                        let c = &mut cover[y * w + x];
                        *c = (*c).max(((reach - far).min(1.0) * 255.0 * there.min(1.0)) as u8);
                    }
                }
            }
        }
        for (row, line) in cover.chunks_exact(w).enumerate() {
            cv.blend_row(corner.0 as i32, corner.1 as i32 + row as i32, line, ink);
        }
    });
}
fn bow(r: f32, from: f32, to: f32) -> [(f32, f32); 17] {
    std::array::from_fn(|i| {
        let (s, c) = (from + (to - from) * i as f32 / 16.0).to_radians().sin_cos();
        (12.0 + r * c, 12.0 + r * s)
    })
}

/// The other camera: two arrows, each half way round after the other.
pub fn round(cv: &mut Canvas, at: (f32, f32), side: f32, turn: f32, there: f32, ink: Color) {
    let bows = [bow(8.0, 195.0, 332.0), bow(8.0, 15.0, 152.0)];
    let heads = bows.map(|b| {
        let (x, y) = b[16];
        // (the head's two lines, one back along the way it came and one to the outside)
        let up = if y < 12.0 { -1.0 } else { 1.0 };
        [(x, y + up * 4.6), (x, y), (x + up * 4.6, y)]
    });
    let heads = heads.map(|h| h.map(|p| p));
    draw(cv, at, side, turn, there, ink, &[&bows[0], &bows[1], &heads[0], &heads[1]]);
}
/// All pictures: three across.
pub fn all(cv: &mut Canvas, at: (f32, f32), side: f32, there: f32, ink: Color) {
    let square = |x: f32, y: f32| -> [(f32, f32); 5] { [(x, y), (x + 5.6, y), (x + 5.6, y + 5.6), (x, y + 5.6), (x, y)] };
    let four = [square(4.6, 4.6), square(13.8, 4.6), square(4.6, 13.8), square(13.8, 13.8)];
    draw(cv, at, side, 0.0, there, ink, &[&four[0], &four[1], &four[2], &four[3]]);
}
/// The self-timer: a clock whose hand stands at `share` of a round.
pub fn timer(cv: &mut Canvas, at: (f32, f32), side: f32, share: f32, there: f32, ink: Color) {
    let (s, c) = ((share - 0.25) * std::f32::consts::TAU).sin_cos();
    draw(cv, at, side, 0.0, there, ink, &[&bow(8.2, -90.0, 90.0), &bow(8.2, 90.0, 270.0), &[(12.0, 12.0), (12.0 + 4.6 * c, 12.0 + 4.6 * s)]]);
}
/// Lines over the picture at its thirds.
pub fn thirds(cv: &mut Canvas, at: (f32, f32), side: f32, there: f32, ink: Color) {
    draw(cv, at, side, 0.0, there, ink, &[&[(9.0, 4.0), (9.0, 20.0)], &[(15.0, 4.0), (15.0, 20.0)], &[(4.0, 9.0), (20.0, 9.0)], &[(4.0, 15.0), (20.0, 15.0)]]);
}
