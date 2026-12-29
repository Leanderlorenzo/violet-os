//! A piece of glass over the page: Violet's button at the foot of Home, for whoever has her of glass (1107 and 1109 of the canvas; the owner, 29 December: "glass violet, and then a glass violet with soft background blur"). The phone's top edge says with each of
//! its frames where it stands and how it bends (apps/open/topedge/src/thumb.rs), and draws the light on it; here the page is seen through it.
//!
//! **It is the page itself that is seen there, in every picture of it**: as a frame is put together its pixels are on the way to the glass anyway (scanout.rs `compose_top`), so what is behind the pane is taken from them just before the edge is laid over it. So it moves
//! as truly as the page does while a finger scrolls it, and nothing is read back from the panel, asked of the application or waited for.
//!
//! Its shape is a pill, or a drop that stands on the glass's lower edge and is one liquid with that (branch.rs `smin`, the same curve). Towards its side one looks at the page further and further in, the faster the nearer the side is; so what lies under the rim is bent round it
//! and pressed together, as in the magnifier (faceplate/loupe.rs). Where each pixel looks is worked out once for a shape (`Page::shapes`) and written down; while the page moves only that list is gone through. For the soft one the page behind is made eight times as small first,
//! and smooth.
//!
//! Host tests: tests/integration/scenarios/topedge.rs; and as it is seen, apps/open/topedge/src/tests.rs.
use super::motion_draw::{math, pixels, H, W};
use alloc::vec::Vec;

/// Where it is and how it bends, as the edge says it in its last words, in sixteenths of a pixel. It stands in the middle of the glass from side to side.
///
/// Y WIDE HIGH: its middle, and half of how wide and how high it is. FOOT MELTS: the line it is one with, and how softly it runs into that (0: it stands alone). RIM INTO: how far in from its side the page is bent, and how much further in one looks at the very side.
/// SOFT: the page behind is out of focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pane([i32; Self::WORDS]);
/// The most each of them may be, in pixels. (So it is never higher than `ROWS`, and what is looked at has room in `pixels::seen`'s words.)
const MOST: [i32; Pane::WORDS] = [2 * H as i32, 160, 130, 2 * H as i32, 160, 160, 160, 1];
/// So far beside it the page is looked at as well, for the soft one.
const BESIDE: u32 = 24;
const NEAR: usize = 8;
const ONE: i32 = 16;

impl Pane {
    pub const WORDS: usize = 8;
    /// None: there is none (nothing is wide).
    pub fn read(n: impl Fn(usize) -> i32) -> Option<Pane> {
        let mut all = [0; Self::WORDS];
        for (k, (to, most)) in all.iter_mut().zip(MOST).enumerate() {
            *to = n(k).clamp(0, most * ONE);
        }
        (all[1] > 0 && all[2] > 0 && all[5] > 0).then_some(Pane(all))
    }
    fn soft(&self) -> bool {
        self.0[7] > 0
    }
    /// The pixels it may be in: left, top, right, bottom.
    pub fn bounds(&self) -> [u32; 4] {
        let [y, wide, high, _, melts, ..] = self.0;
        let half = ((wide + melts) / ONE + 2).min(W as i32 / 2);
        let row = |v: i32| v.clamp(0, H as i32) as u32;
        let low = if melts > 0 { H as i32 } else { (y + high) / ONE + 2 };
        [(W as i32 / 2 - half) as u32, row((y - high - melts / 6) / ONE - 2), (W as i32 / 2 + half) as u32, row(low)]
    }
    /// What of the page is looked at for it.
    pub fn looks(&self) -> [u32; 4] {
        let ([l, t, r, b], more) = (self.bounds(), if self.soft() { BESIDE } else { 0 });
        [l.saturating_sub(more), t.saturating_sub(more), (r + more).min(W as u32), (b + more).min(H as u32)]
    }
    /// The page draws `r` of itself: with that all of the pane is another, if it looks there.
    pub fn with(&self, r: [u32; 4]) -> [u32; 4] {
        let l = self.looks();
        let [x0, y0, x1, y1] = both(l, r);
        if x0 >= x1 || y0 >= y1 {
            return r;
        }
        [r[0].min(l[0]), r[1].min(l[1]), r[2].max(l[2]), r[3].max(l[3])]
    }
}

/// The pixel `x` beside the middle, in row `y`, of a pane whose words are these in pixels: where it looks (from itself, sixteenths of a pixel), and how much of it is of the pane, of 127. None: nothing.
fn at(&[mid, wide, high, foot, melts, rim, into, _]: &[f32; Pane::WORDS], x: usize, y: usize) -> Option<(i32, i32, u32)> {
    let (x, row) = (x as f32 + 0.5, y as f32 + 0.5);
    let (aside, y) = ((x - wide + high).max(0.0), row - mid);
    let far = math::sqrtf(aside * aside + y * y).max(1e-3);
    let (mut d, mut gx, mut gy) = (far - high, aside / far, y / far);
    if melts > 0.0 {
        // (branch.rs `smin`, and which of the two it is there, for the way out of it)
        let e = foot - row;
        let h = (melts - (d - e).abs()).max(0.0) / melts;
        let less = h * h / 2.0;
        let own = if d < e { 1.0 - less } else { less };
        (gx, gy) = (gx * own, gy * own + own - 1.0);
        d = d.min(e) - h * less * melts / 3.0;
    }
    let there = (0.5 - d).min(1.0);
    if there <= 0.0 {
        return None;
    }
    let t = (1.0 + d.min(0.0) / rim).max(0.0);
    let go = into * t * t * t * ONE as f32 / math::sqrtf(gx * gx + gy * gy).max(1e-3);
    Some(((-gx * go) as i32, (-gy * go) as i32, (there * 127.0 + 0.5) as u32))
}

/// So many rows a pane has at the most (`Pane::read`).
const ROWS: usize = 384;

/// The page behind it.
pub struct Page {
    of: Option<Pane>,
    /// One after the other: the part of the page that is looked at, as it was last; room for that small and smooth; and where each pixel of `Pane::bounds` looks in the one or the other, row by row (`pixels::through`).
    all: Vec<u32>,
    /// How far from its middle there is anything of it in each of those rows.
    rows: [u16; ROWS],
}
impl Default for Page {
    fn default() -> Self {
        Page { of: None, all: Vec::new(), rows: [0; ROWS] }
    }
}

/// How large a part of the glass is.
fn size(r: [u32; 4]) -> (usize, usize) {
    (r[2].saturating_sub(r[0]) as usize, r[3].saturating_sub(r[1]) as usize)
}
/// What of it is in another.
fn both(a: [u32; 4], b: [u32; 4]) -> [usize; 4] {
    [a[0].max(b[0]) as usize, a[1].max(b[1]) as usize, a[2].min(b[2]) as usize, a[3].min(b[3]) as usize]
}
/// `n` of them, `step` apart from `at` on, each evened out with the two beside it.
fn evens(px: &mut [u32], mut at: usize, n: usize, step: usize) {
    let Some(mut was) = px.get(at).copied() else { return };
    for i in 0..n {
        let next = if i + 1 < n { at + step } else { at };
        let (Some(&is), Some(&next)) = (px.get(at), px.get(next)) else { return };
        let of = |mask: u32| ((was & mask) + 2 * (is & mask) + (next & mask) + (mask & 0x0002_0202) >> 2) & mask;
        px[at] = 0xff00_0000 | of(0x00ff_00ff) | of(0x0000_ff00);
        was = is;
        at += step;
    }
}

impl Page {
    /// It over the pixels `r` of a frame, which its writer has just put there and nobody has laid anything over yet. (`screen`: all of the frame.)
    pub fn lay(&mut self, pane: &Pane, screen: &mut [u32], r: [u32; 4]) {
        let (looks, on) = (pane.looks(), pane.bounds());
        let (wide, high) = size(looks);
        let [x0, y0, x1, y1] = both(looks, r);
        if x0 >= x1 || y0 >= y1 || screen.len() < W * H || !self.shapes(pane) {
            return;
        }
        let (kept, rest) = self.all.split_at_mut(wide * high);
        let (small, map) = rest.split_at_mut(wide * high / 4);
        for (y, row) in (looks[1] as usize..).zip(kept.chunks_exact_mut(wide)).filter(|(y, _)| (y0..y1).contains(y)) {
            pixels::copy(&mut row[x0 - looks[0] as usize..], &screen[y * W + x0..y * W + x1]);
        }
        let (from, w, shift) = if pane.soft() { (softens(kept, small, wide, high), wide / NEAR, 7) } else { (&*kept, wide, 4) };
        let [x0, y0, x1, y1] = both(on, r);
        let (first, across) = (on[0] as usize, size(on).0);
        for ((y, map), half) in (on[1] as usize..).zip(map.chunks_exact(across)).zip(self.rows).filter(|((y, _), _)| (y0..y1).contains(y)) {
            let (a, z) = (x0.max(W / 2 - half as usize), x1.min(W / 2 + half as usize));
            if a < z {
                pixels::through(&mut screen[y * W + a..y * W + z], from, w, &map[a - first..], shift);
            }
        }
    }

    /// Where each pixel of it looks, if that is not written down yet. Its two sides are one the other's mirror. False: there was no room for it.
    fn shapes(&mut self, pane: &Pane) -> bool {
        if self.of == Some(*pane) {
            return true;
        }
        self.of = None;
        let (looks, on) = (pane.looks(), pane.bounds());
        let ((wide, high), (across, down)) = (size(looks), size(on));
        let before = wide * high + wide * high / 4;
        self.all.clear();
        if down > ROWS || self.all.try_reserve(before + across * down).is_err() {
            return false;
        }
        self.all.resize(before + across * down, 0);
        // (looking stays within what is kept: one pixel, or one of the small ones, from its end. `pixels::seen` sees to that as well)
        let end = |n: usize| ((n as i32 - if pane.soft() { 9 } else { 1 }) * ONE - 1).max(0);
        let one = |at: usize, by: i32, end: i32| (at as i32 * ONE + by).clamp(0, end) as u32;
        let words = pane.0.map(|v| v as f32 / ONE as f32);
        let (aside, over, half) = ((on[0] - looks[0]) as usize, (on[1] - looks[1]) as usize, across / 2);
        for ((row, map), far) in self.all[before..].chunks_exact_mut(across).enumerate().zip(&mut self.rows) {
            // (it has no gap from its middle outwards)
            let mut n = 0;
            while n < half {
                let Some((dx, dy, there)) = at(&words, n, on[1] as usize + row) else { break };
                let of = one(over + row, dy, end(high)) << 7 | there;
                map[half + n] = one(aside + half + n, dx, end(wide)) << 19 | of;
                map[half - 1 - n] = one(aside + half - 1 - n, -dx, end(wide)) << 19 | of;
                n += 1;
            }
            *far = n as u16;
        }
        self.of = Some(*pane);
        true
    }
}

/// The page as it is kept, eight times as small and smooth: each of its small ones the mean of 64, and that evened out three times with those beside it.
fn softens<'a>(kept: &[u32], small: &'a mut [u32], mut w: usize, mut h: usize) -> &'a [u32] {
    let mut row = [0u32; W / 2];
    for n in 0..3 {
        for y in 0..h / 2 {
            // (by way of a row of its own: the first one lies where it is made from)
            let two = &(if n == 0 { kept } else { &*small })[2 * y * w..][..2 * w];
            pixels::halve_row(two, &two[w..], &mut row[..w / 2]);
            pixels::copy(&mut small[y * (w / 2)..], &row[..w / 2]);
        }
        (w, h) = (w / 2, h / 2);
    }
    for _ in 0..3 {
        (0..h).for_each(|y| evens(small, y * w, w, 1));
        (0..w).for_each(|x| evens(small, x, h, w));
    }
    small
}
