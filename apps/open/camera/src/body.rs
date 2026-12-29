//! A picture as one body on the glass: at any place and size, with round corners, softly between the pixels.
//! It is what the live picture becomes when it was taken, what grows out of the corner and goes back into it.
use violet::canvas::Canvas;
use violet::corner::{Cut, CURVE};
use violet::photo::{stretch, Lay};
use violet::{mix, Rect};

/// A picture and smaller ones of itself, each half as large: a small body is drawn out of a small one, or it would shimmer.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    levels: Vec<(Vec<u32>, (usize, usize))>,
}
impl Shown {
    /// `px`: rows of `w`.
    pub fn new(px: Vec<u32>, w: usize) -> Shown {
        let h = px.len() / w.max(1);
        let mut levels = vec![(px, (w, h))];
        while let Some((px, (w, h))) = levels.last().filter(|l| l.1 .0.min(l.1 .1) >= 160) {
            let next = stretch::halved(px, (*w, *h));
            levels.push(next);
        }
        Shown { levels }
    }
    pub fn size(&self) -> (usize, usize) {
        self.levels.first().map_or((0, 0), |l| l.1)
    }
    pub fn px(&self) -> &[u32] {
        self.levels.first().map_or(&[], |l| &l.0)
    }
}

/// Where a body lies (left, top, width, height) and how round its corners are, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: [f32; 4],
    pub corner: f32,
}
impl Place {
    pub const fn new(at: [f32; 4], corner: f32) -> Place {
        Place { at, corner }
    }
    /// So far on the way to `to`: place, size and corner by one number.
    pub fn towards(&self, to: &Place, k: f32) -> Place {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Place { at: std::array::from_fn(|i| m(self.at[i], to.at[i])), corner: m(self.corner, to.corner).max(0.0) }
    }
    /// `size` times as large about its middle, and moved.
    pub fn moved(&self, size: f32, by: (f32, f32)) -> Place {
        let [x, y, w, h] = self.at;
        Place { at: [x + w * (1.0 - size) / 2.0 + by.0, y + h * (1.0 - size) / 2.0 + by.1, w * size, h * size], corner: self.corner * size }
    }
    /// The whole pixels it touches.
    pub fn room(&self) -> Rect {
        let [x, y, w, h] = self.at;
        Rect::new(x.floor() as i32, y.floor() as i32, (x + w - 0.01).ceil() as i32, (y + h - 0.01).ceil() as i32)
    }
}

/// Draws bodies.
#[derive(Default)]
pub struct Bodies(Lay);
impl Bodies {
    /// `picture` in `place`, filling it and cut where it is over; `near` times larger in it, about its own point (0..1 across and
    /// down). `seen`: how much of it is there; `dark`: how much black lies on it.
    pub fn draw(&mut self, cv: &mut Canvas, picture: &Shown, place: &Place, (near, middle): (f32, (f32, f32)), seen: f32, dark: f32) {
        let [x, y, w, h] = place.at;
        let (full_w, full_h) = picture.size();
        let room = place.room();
        let clip = room.intersect(cv.clip());
        if clip.is_empty() || full_w < 2 || full_h < 2 || w < 1.0 || h < 1.0 || seen <= 0.004 {
            return;
        }
        // The part of the picture that fills the place, in shares of it.
        let fill = (w / full_w as f32).max(h / full_h as f32) * near.max(0.01);
        let (part_w, part_h) = (w / (full_w as f32 * fill), h / (full_h as f32 * fill));
        let hold = |v: f32, part: f32| if part >= 1.0 { 0.5 } else { v.clamp(part / 2.0, 1.0 - part / 2.0) };
        let (left, top) = (hold(middle.0, part_w) - part_w / 2.0, hold(middle.1, part_h) - part_h / 2.0);
        // Not less than half its size out of any of them.
        let mut level = 0;
        while level + 1 < picture.levels.len() && fill * (1 << (level + 1)) as f32 <= 1.02 {
            level += 1;
        }
        let (px, size) = &picture.levels[level];
        // The pixels it lies on begin a little before it: so much earlier the picture begins, too.
        let (sx, sy) = (part_w * size.0 as f32 / w, part_h * size.1 as f32 / h);
        let part = [
            left * size.0 as f32 + (room.x0 as f32 - x) * sx,
            top * size.1 as f32 + (room.y0 as f32 - y) * sy,
            room.width() as f32 * sx,
            room.height() as f32 * sy,
        ];
        let cut = Cut::new(room, place.corner.min(w.min(h) / 2.0), if 2.0 * place.corner > w.min(h) - 2.0 { 2.0 } else { CURVE });
        // How much of the first and the last pixel across and down is the body's.
        let share = |before: f32| (1.0 - before).clamp(0.0, 1.0);
        let ends_x = (share(x - room.x0 as f32), share(room.x1 as f32 - x - w));
        let ends_y = (share(y - room.y0 as f32), share(room.y1 as f32 - y - h));
        let plain = seen >= 0.996 && dark <= 0.004;
        let width = cv.w;
        let to = [room.x0, room.y0, room.width(), room.height()];
        self.0.lay(px, *size, part, to, clip.y0..clip.y1, |line, row| {
            let across = if line == room.y0 { ends_y.0 } else if line == room.y1 - 1 { ends_y.1 } else { 1.0 };
            let out = &mut cv.px[line as usize * width..][..width];
            let (from, till) = cut.whole(line);
            // (its first and last column are never whole while it stands between two pixels)
            let (from, till) = (from.max(room.x0 + (ends_x.0 < 1.0) as i32).max(clip.x0), till.min(room.x1 - (ends_x.1 < 1.0) as i32).min(clip.x1));
            let mut one = |x: i32, much: f32| {
                let c = row[(x - room.x0) as usize];
                let c = if dark > 0.0 { mix(c, 0xff00_0000, dark) } else { c };
                let o = &mut out[x as usize];
                *o = if much >= 0.998 { c } else { mix(*o, c, much) };
            };
            let edge = |x: i32| {
                let side = if x == room.x0 { ends_x.0 } else if x == room.x1 - 1 { ends_x.1 } else { 1.0 };
                cut.at(x, line) as f32 / 255.0 * side * across * seen
            };
            for x in (clip.x0..from.min(clip.x1)).chain(till.max(from).max(clip.x0)..clip.x1) {
                one(x, edge(x));
            }
            if from >= till {
                return;
            }
            if plain && across >= 0.998 {
                out[from as usize..till as usize].copy_from_slice(&row[(from - room.x0) as usize..(till - room.x0) as usize]);
            } else {
                let (from, till, at) = (from as usize, till as usize, (from - room.x0) as usize);
                let row = &row[at..at + till - from];
                veiled(&mut out[from..till], row, across * seen, dark);
            }
        });
    }
}

/// A row laid over another: so much of it, and so much black on it.
pub fn veiled(out: &mut [u32], row: &[u32], seen: f32, dark: f32) {
    let weight = |v: f32| (v.clamp(0.0, 1.0) * 256.0).round() as u32;
    let (own, light) = (weight(seen), weight(1.0 - dark));
    for (o, &c) in out.iter_mut().zip(row) {
        let (rb, g) = ((c & 0xff00ff) * light >> 8 & 0xff00ff, (c & 0xff00) * light >> 8 & 0xff00);
        let (ob, og) = (*o & 0xff00ff, *o & 0xff00);
        *o = 0xff00_0000 | (rb * own + ob * (256 - own)) >> 8 & 0xff00ff | (g * own + og * (256 - own)) >> 8 & 0xff00;
    }
}
