//! The black liquid on Home (`faceplate::branch`): how it is laid over a page, and what stands in it, a sign with its word under it. What waits at the foot of the glass while the tiles are moved (bins.rs) is made of it, as Violet
//! at the thumb is (apps/open/topedge/src/thumb.rs), with the same room round everything.
use violet::faceplate::{
    self as fp,
    branch::{Cover, Liquid, CELL},
    carried::Mask,
    dark, line, Style, Typography, SCALE,
};
use violet::{canvas::mix_w, Canvas, Color, Rect};

/// Its ground, and how light the fine line along its edge is. It is black everywhere; on a dark page the line says where it ends. (Until version 28 it was as light as a key there; the owner, 28 December: "on dark mode right now, the mod and remove
/// button at the bottom are like gray. That makes no sense. It should be black. Black liquid, like we have all the other stuff too".)
pub fn tones() -> (Color, f32) {
    (dark::BLACK, if fp::look().settings.dark_appearance() { dark::EDGE } else { 0.0 })
}

/// `l` laid onto `c` within `area`. `inside` holds its ground with what stands on it, its first pixel at `at` on the glass: that is cut by the liquid's edge.
pub fn pour(l: &mut Liquid, c: &mut Canvas, area: Rect, inside: &Canvas, at: (i32, i32)) {
    let (ground, line) = tones();
    let area = area.intersect(c.clip()).intersect(c.bounds());
    if line > 0.0 {
        let edge = mix_w(ground, dark::WHITE, (line * 256.0).round() as u32);
        l.grown = 0.5;
        cells(l, c, area, |_, _, n| std::iter::repeat_n(edge, n));
        l.grown = 0.0;
    }
    let held = inside.bounds().offset(at.0, at.1);
    cells(l, c, area, |x, y, n| {
        let row = if y >= held.y0 && y < held.y1 && x >= held.x0 && x + n as i32 <= held.x1 {
            let from = (y - at.1) as usize * inside.w + (x - at.0) as usize;
            &inside.px[from..from + n]
        } else {
            &[]
        };
        (0..n).map(move |k| row.get(k).copied().unwrap_or(ground))
    });
}

/// Every pixel of it in the colour `of` says for it: for `n` of them side by side from (x, y) on.
fn cells<I: Iterator<Item = Color>>(l: &Liquid, c: &mut Canvas, area: Rect, of: impl Fn(i32, i32, usize) -> I) {
    let w = c.w;
    l.cells(area, |x, y, cover| {
        let (x0, x1) = (x.max(area.x0), (x + CELL).min(area.x1));
        for py in y.max(area.y0)..(y + CELL).min(area.y1) {
            let to = &mut c.px[py as usize * w..][x0 as usize..x1.max(x0) as usize];
            let from = of(x0, py, to.len());
            match &cover {
                Cover::All => to.iter_mut().zip(from).for_each(|(t, s)| *t = s | 0xFF00_0000),
                Cover::Some(mask) => {
                    let much = &mask[((py - y) * CELL + x0 - x) as usize..];
                    for ((t, s), &a) in to.iter_mut().zip(from).zip(much) {
                        match a {
                            0 => {}
                            255 => *t = s | 0xFF00_0000,
                            a => *t = mix_w(*t, s, (u32::from(a) * 257 + 128) >> 8),
                        }
                    }
                }
            }
        }
    });
}

/// The part of the glass outside of which there is nothing of `l` (device px).
pub fn bounds(l: &Liquid) -> Rect {
    let [x0, y0, x1, y1] = l.bounds();
    Rect::new((x0 * SCALE).floor() as i32 - 1, (y0 * SCALE).floor() as i32 - 1, (x1 * SCALE).ceil() as i32 + 1, (y1 * SCALE).ceil() as i32 + 1)
}
/// So far to all sides round (x, y), points, as device px.
pub fn room(x: f32, y: f32, half: (f32, f32)) -> Rect {
    Rect::new(((x - half.0) * SCALE).floor() as i32, ((y - half.1) * SCALE).floor() as i32, ((x + half.0) * SCALE).ceil() as i32, ((y + half.1) * SCALE).ceil() as i32)
}

// ---------------------------------------------------------------- a tile that lies over something

/// How much of each pixel of a box so large is a tile (its corners are round).
pub fn cover(w: usize, h: usize) -> Vec<u8> {
    let mut shape = Canvas::new(w, h);
    fp::tile(&mut shape, Rect::new(0, 0, w as i32, h as i32), 0xFFFF_FFFF);
    shape.px.iter().map(|p| *p as u8).collect()
}
/// A tile's picture without the ground that was mixed into its edge: a pixel half of the tile has the tile's colour, and `mask` says it is half.
/// Where nothing of it is the tile, it has the colour of the nearest one that is.
pub fn without_ground(mut tile: Canvas, mask: &[u8], ground: Color) -> Canvas {
    let (w, h) = (tile.w, tile.h);
    let own = |p: Color, m: u32| {
        let of = |shift: u32| {
            let (p, g) = ((p >> shift & 255) as i32, (ground >> shift & 255) as i32);
            ((p - g) * 255 / m as i32 + g).clamp(0, 255) as u32
        };
        0xFF00_0000 | of(16) << 16 | of(8) << 8 | of(0)
    };
    for y in 0..h {
        let (row, much) = (&mut tile.px[y * w..(y + 1) * w], &mask[y * w..(y + 1) * w]);
        let (first, last) = (much.iter().position(|m| *m >= 128), much.iter().rposition(|m| *m >= 128));
        let (Some(first), Some(last)) = (first, last) else { continue };
        for x in first..=last {
            if much[x] < 255 {
                row[x] = own(row[x], u32::from(much[x]));
            }
        }
        let (l, r) = (row[first], row[last]);
        row[..first].fill(l);
        row[last + 1..].fill(r);
    }
    tile
}

// ---------------------------------------------------------------- what stands in it

/// The line signs, by one hand with those of the top edge: 24 by 24, one line with round ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    /// `< >`
    Code,
    Bin,
    Undo,
    Check,
    /// The one there is everywhere for Mod (faceplate/line.rs): two that come out of one.
    Fork,
}
/// How large it is over a word, how thick its line; how far over the middle it begins, and how far under it the word's line. Between the trash and its word is as much as its capital is high, nine and a half. (It was six, with the word at 14 and the line at
/// 1.8, twice as heavy as the letters. The owner, 29 December: "seems to me slightly too close to the icon", "make sure this whole thing has optimized design and looks more neat, maybe also slightly smaller font size".)
const SIGN: f32 = 22.0;
const LINE: f32 = 1.5;
const OVER: f32 = 22.0;
const UNDER: f32 = 3.0;
pub const T13: Style = Style { mono: false, size: 13.0, line: 16.0, weight: 400, tracking_em: -0.006, uppercase: false };

fn arc((cx, cy): (f32, f32), r: f32, from: f32, to: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..=24).map(move |i| (from + (to - from) * i as f32 / 24.0).to_radians()).map(move |a| (cx + r * a.cos(), cy + r * a.sin()))
}
/// Its lines (the fork has none of its own). As large as they look, not as they measure: `< >` is all air and stands wider than the trash.
fn lines(sign: Sign) -> Vec<Vec<(f32, f32)>> {
    let both = |run: &[(f32, f32)]| vec![run.to_vec(), run.iter().map(|&(x, y)| (24.0 - x, y)).collect()];
    match sign {
        Sign::Code => both(&[(8.4, 7.2), (3.6, 12.0), (8.4, 16.8)]),
        Sign::Bin => {
            // (its lid and its foot lie on whole pixels)
            let mut lid: Vec<_> = vec![(9.4, 7.0)];
            lid.extend(arc((10.8, 5.76), 1.4, 180.0, 270.0));
            lid.extend(arc((13.2, 5.76), 1.4, 270.0, 360.0));
            lid.push((14.6, 7.0));
            let mut body: Vec<_> = vec![(6.9, 7.09)];
            body.extend(arc((9.75, 17.54), 2.1, 176.0, 90.0));
            body.extend(arc((14.25, 17.54), 2.1, 90.0, 4.0));
            body.push((17.1, 7.09));
            vec![vec![(5.0, 7.09), (19.0, 7.09)], lid, body]
        }
        Sign::Undo => vec![vec![(5.45, 4.8), (5.45, 9.27), (9.9, 9.27)], arc((12.05, 12.55), 7.35, 206.4, 526.0).collect()],
        Sign::Check => vec![vec![(5.2, 12.6), (9.9, 17.2), (18.8, 7.4)]],
        Sign::Fork => Vec::new(),
    }
}
/// It in white, `side` across from (x, y) on (points).
fn draw_sign(cv: &mut Canvas, sign: Sign, x: f32, y: f32, side: f32) {
    let (k, half) = (side * SCALE / 24.0, LINE * SCALE / 2.0);
    // (a line three pixels wide has its middle in one: so a straight one is as sharp as a letter)
    let (x, y) = (x + 0.5 / SCALE, y + 0.5 / SCALE);
    let runs: Vec<Vec<(f32, f32)>> = lines(sign).into_iter().map(|run| run.into_iter().map(|(a, b)| (x * SCALE + a * k, y * SCALE + b * k)).collect()).collect();
    let on = Rect::new((x * SCALE) as i32 - 2, (y * SCALE) as i32 - 2, ((x + side) * SCALE) as i32 + 3, ((y + side) * SCALE) as i32 + 3).intersect(cv.clip());
    // (how near each pixel is to a line: asked of each piece of a line only for those beside it. Asked of all of them for every pixel, two signs were a third of the turn in which a tile was taken)
    let (wide, reach) = (on.width().max(0) as usize, half + 1.0);
    let mut near = vec![f32::MAX; wide * on.height().max(0) as usize];
    for w in runs.iter().flat_map(|run| run.windows(2)) {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let long = dx * dx + dy * dy;
        let of = |a: f32, b: f32, from: i32, to: i32| ((a.min(b) - reach) as i32).max(from)..((a.max(b) + reach) as i32 + 1).min(to);
        for py in of(ay, by, on.y0, on.y1) {
            for px in of(ax, bx, on.x0, on.x1) {
                let (a, b) = (px as f32 + 0.5, py as f32 + 0.5);
                let t = if long > 0.0 { (((a - ax) * dx + (b - ay) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
                let far = &mut near[(py - on.y0) as usize * wide + (px - on.x0) as usize];
                *far = far.min((a - ax - t * dx).powi(2) + (b - ay - t * dy).powi(2));
            }
        }
    }
    for (i, far) in near.into_iter().enumerate() {
        let (px, py) = (on.x0 + (i % wide) as i32, on.y0 + (i / wide) as i32);
        let away = match sign {
            Sign::Fork => line::fork_away((px as f32 + 0.5 - x * SCALE) / k, (py as f32 + 0.5 - y * SCALE) / k, half / k) * k,
            _ => far.sqrt() - half,
        };
        let much = (0.5 - away).clamp(0.0, 1.0);
        if much > 0.0 {
            cv.blend(px, py, dark::WHITE, much);
        }
    }
}

/// A sign with its word under it, drawn once where it stands.
pub struct Item(Mask);
impl Item {
    /// Their middle at (x, y), points; whole ones, or the word would stand between two pixels.
    pub fn new(f: &Typography, sign: Sign, word: &str, x: f32, y: f32) -> Item {
        let wide = f.width(T13, word);
        Item(Mask::of(room(x, y, (wide.max(SIGN) / 2.0 + 4.0, 26.0)), |cv, dx, dy| {
            let (x, y) = (x + dx as f32 / SCALE, y + dy as f32 / SCALE);
            draw_sign(cv, sign, x - SIGN / 2.0, y - OVER, SIGN);
            f.label(cv, T13, word, ((x - wide / 2.0) * SCALE).round() / SCALE, y + UNDER, dark::WHITE);
        }))
    }
    /// `by` so far from its place (device pixels), `seen` of it there, `size` times as large about (x, y), points on the glass: it gets clear where it stands.
    pub fn lay_sized(&self, cv: &mut Canvas, about: [f32; 2], size: f32, by: [f32; 2], seen: f32) {
        self.0.lay_sized(cv, about.map(|v| v * SCALE), size, by, seen, dark::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use violet::faceplate::branch::Part;

    /// What is laid is the liquid itself, and in it what stands there; nothing of that is seen beyond its edge.
    #[test]
    fn what_stands_in_it_is_cut_by_its_edge() {
        let _held = fp::look::hold_worn();
        fp::look::wear(fp::look::settings_from(fp::look::PHONE_BASE));
        let mut l = Liquid::new(Part::disc(60.0, 50.0, 30.0), 60.0);
        let mut inside = Canvas::new(160, 160);
        inside.fill(inside.bounds(), dark::BLACK);
        inside.fill(Rect::new(0, 70, 160, 80), dark::WHITE);
        let mut c = Canvas::new(240, 200);
        c.fill(c.bounds(), 0xFFF0_F0F0);
        let all = c.bounds();
        pour(&mut l, &mut c, all, &inside, (40, 20));
        assert_eq!((c.get(120, 95), c.get(120, 120), c.get(20, 95)), (dark::WHITE, dark::BLACK, 0xFFF0_F0F0));
        // (its outline is where the field says, in the white as in the black)
        for y in [96, 60] {
            let first = (0..240).find(|&x| c.get(x, y) != 0xFFF0_F0F0).unwrap();
            let half = ((60f32 * 60.0 - (y as f32 + 0.5 - 100.0).powi(2)).sqrt()) as i32;
            assert!((first - (120 - half)).abs() <= 1, "{first} {half}");
        }
    }

    /// Every sign has its middle where it stands, is as heavy as the others, and none is cut. (SIGNS_SHOT=FILE writes them large.)
    #[test]
    fn the_signs_are_of_one_hand() {
        const ALL: [Sign; 5] = [Sign::Code, Sign::Bin, Sign::Undo, Sign::Check, Sign::Fork];
        let mut sheet = Canvas::new(ALL.len() * 220, 220);
        sheet.fill(sheet.bounds(), dark::BLACK);
        for (i, sign) in ALL.into_iter().enumerate() {
            let mut cv = Canvas::new(68, 68);
            cv.fill(cv.bounds(), dark::BLACK);
            draw_sign(&mut cv, sign, 6.0, 6.0, SIGN);
            let lit: Vec<(i32, i32)> = (0..68 * 68).filter(|&i| cv.px[i as usize] & 255 > 60).map(|i| (i % 68, i / 68)).collect();
            let (x0, x1) = (lit.iter().map(|p| p.0).min().unwrap(), lit.iter().map(|p| p.0).max().unwrap());
            let (y0, y1) = (lit.iter().map(|p| p.1).min().unwrap(), lit.iter().map(|p| p.1).max().unwrap());
            assert!(x0 >= 12 && x1 <= 55 && y0 >= 12 && y1 <= 55, "{sign:?} is within its field: {x0} {y0} {x1} {y1}");
            assert!((x0 + x1 - 67).abs() <= 3, "{sign:?} stands in the middle: {x0} {x1}");
            for y in 0..220 {
                for x in 0..220 {
                    let p = cv.get(12 + x / 5, 12 + y / 5);
                    sheet.px[(y * sheet.w as i32 + i as i32 * 220 + x) as usize] = p;
                }
            }
        }
        if let Ok(file) = std::env::var("SIGNS_SHOT") {
            let mut out = format!("P6 {} {} 255\n", sheet.w, sheet.h).into_bytes();
            out.extend(sheet.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
            std::fs::write(file, out).unwrap();
        }
    }
}
