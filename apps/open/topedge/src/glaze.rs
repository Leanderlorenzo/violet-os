//! **Violet of glass** (1107 and 1109 of the canvas; the owner, 29 December 2026: "glass violet, and then a glass violet with soft background blur"): the drop at the foot of Home (lit.rs `Is::Drop`), and one sees the page through it.
//!
//! The page itself is the system's: with every picture of it that bends what lies under the glass, and for the soft one puts it out of focus (runtime/open/pane.rs, which hears in `Pane`'s words where the glass is and how it bends). Here is what is **on** the glass, and all of that
//! is light: a hair of white in it, or a little milk; a breath of shade towards its side; one fine line in the page's ink where it ends, or one would not see it on white; one of light just inside that, brighter where her ring lights it, which goes round with her; and her dust.
//! No shadow under it and no spot of shine: glass is seen by what it does to what is behind it.
//!
//! **Her dust stands out from whatever is behind it.** It is dark on what is light and white on what is dark, and there may be a picture with both: so there are eight places round her line, and each has the ink that is seen there (`Inks`; the system says how light the page is there, `top ground`).
//!
//! Touched it opens as the drop does: it fills with black while it lets go of the edge, before there is anything else in it.
use crate::lit::Is;
use violet::{Canvas, Color, Rect};
use violet::faceplate::{spring::smoothstep, SCALE};

/// What is on it, by day and in the dark: how much white there is in it; how much shade at its side. Then the line where it ends, the light inside that, and so much more of it where hers is.
pub struct Kind {
    milk: [f32; 2],
    shade: [f32; 2],
    line: [f32; 2],
    light: f32,
    hers: f32,
}
const CLEAR: Kind = Kind { milk: [0.10, 0.055], shade: [0.07, 0.05], line: [0.30, 0.15], light: 0.34, hers: 0.62 };
const SOFT: Kind = Kind { milk: [0.42, 0.06], shade: [0.06, 0.05], line: [0.26, 0.13], light: 0.34, hers: 0.62 };
/// How far in the page is bent from its side, and how much further in one looks at the very side (points).
const RIM: f32 = 8.0;
const INTO: f32 = 12.0;
/// So much further round it the page is looked at for the soft one (device pixels: pane.rs `BESIDE`), and two for its edge.
const BESIDE: f32 = 26.0;
/// How far out her line is, and how far her light reaches on the glass round it.
const LINE: f32 = 13.5;
const POOL: f32 = 5.0;

/// Where the glass is (points): its middle, half of how wide and how high it is; the line it is one with, and how softly it runs into that; and how much of it is glass still, and not black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub y: f32,
    pub wide: f32,
    pub high: f32,
    pub foot: f32,
    pub melts: f32,
    pub clear: f32,
    pub soft: bool,
}
impl Figure {
    /// The words the system hears of it.
    pub fn words(&self) -> [i32; 8] {
        let of = |points: f32| (points * SCALE * 16.0).round() as i32;
        [of(self.y), of(self.wide), of(self.high), of(self.foot), of(self.melts), of(RIM), of(INTO * self.clear), i32::from(self.soft)]
    }
    /// The first row of the page that is looked at for it.
    pub fn first_row(&self) -> i32 {
        ((self.y - self.high - self.melts / 6.0) * SCALE - 3.0 - if self.soft { BESIDE } else { 0.0 }).floor() as i32
    }
    /// How far in it a point is that lies so far beside the middle of the glass, and so far down on it. (The same as branch.rs has for this pill and this edge: `liquid` in thumb.rs, whose black it turns into.)
    pub fn inside(&self, x: f32, y: f32) -> f32 {
        let d = ((x.abs() - self.wide + self.high).max(0.0)).hypot(y - self.y) - self.high;
        if self.melts <= 0.0 {
            return -d;
        }
        let e = self.foot - y;
        let h = (self.melts - (d - e).abs()).max(0.0);
        h * h * h / (6.0 * self.melts * self.melts) - d.min(e)
    }
}

/// One pixel of it: where it is, how much of it is glass; what of the shade, the line and the light is there; which way it lies from her middle, and how much of her light round her ring there is.
#[derive(Clone, Copy)]
struct Dot {
    at: (u16, u16),
    there: f32,
    shade: f32,
    line: f32,
    light: f32,
    hers: f32,
    way: (f32, f32),
    pool: f32,
}
#[derive(Default)]
pub struct Glaze {
    of: Option<(Figure, (f32, f32), bool)>,
    dots: Vec<Dot>,
}
fn bump(v: f32, w: f32) -> f32 {
    (-(v / w).powi(2)).exp()
}
pub fn kind(is: Is) -> Option<&'static Kind> {
    match is {
        Is::Glass => Some(&CLEAR),
        Is::Mist => Some(&SOFT),
        _ => None,
    }
}

impl Glaze {
    /// It is there from now on, her middle at `her` (points). Worked out once for as long as nothing of it moves: her light that goes round in it is not part of that.
    pub fn stands(&mut self, figure: Figure, her: (f32, f32), night: bool, kind: &Kind) {
        if self.of == Some((figure, her, night)) {
            return;
        }
        self.of = Some((figure, her, night));
        self.dots.clear();
        let n = usize::from(night);
        let across = ((figure.wide + figure.melts) * SCALE).ceil().min(360.0) as i32 + 1;
        for row in figure.first_row().max(0)..1600 {
            let y = (row as f32 + 0.5) / SCALE;
            for x in 0..across.min(360) {
                // (its two sides are each other's mirror, and it has no gap from its middle outwards)
                let aside = (x as f32 + 0.5) / SCALE;
                let inside = figure.inside(aside, y);
                let there = (inside * SCALE + 0.5).min(1.0);
                if there <= 0.0 {
                    break;
                }
                let t = (1.0 - inside.max(0.0) / RIM).max(0.0);
                let near = inside < 3.0;
                let clear = figure.clear;
                // (along the glass's own edge hers gets less, and is none where nothing of it is drawn again as her light goes round: lit.rs `runs_out`)
                let light = if near { bump(inside - if night { 0.55 } else { 1.15 }, 0.46) * clear } else { 0.0 };
                let dot = Dot {
                    at: (0, row as u16), there, light,
                    shade: kind.shade[n] * t * t * clear,
                    line: if near { kind.line[n] * bump(inside - 0.3, 0.42) * clear } else { 0.0 },
                    hers: light * (1.0 - smoothstep(26.0, 35.0, aside)) * kind.hers,
                    way: (0.0, 0.0), pool: 0.0,
                };
                for (px, x) in [(360 + x, aside), (359 - x, -aside)] {
                    let (dx, dy) = (180.0 + x - her.0, y - her.1);
                    let far = dx.hypot(dy).max(0.01);
                    let pool = if (far - LINE).abs() < 3.0 * POOL { 0.10 * bump(far - LINE, POOL) * clear } else { 0.0 };
                    self.dots.push(Dot { at: (px as u16, row as u16), way: (dx / far, dy / far), pool, light: dot.light * kind.light, ..dot });
                }
            }
        }
    }
    /// How many pixels of it there are.
    #[cfg(test)]
    pub fn dots(&self) -> usize {
        self.dots.len()
    }

    /// It into the edge's picture, within `r`: multiplied by how much of it is there, as all of that. `dust`: her ring, white on black, its first row at `from`; `lamp`: where her soft light is on it (rad); `pressed`: a finger is on it.
    pub fn lay(&self, kind: &Kind, dust: &Canvas, from: i32, inks: &Inks, lamp: f32, pressed: f32, out: &mut [Color], r: Rect) {
        let Some((figure, _, night)) = self.of else { return };
        let (s, c) = lamp.sin_cos();
        let (n, black) = (usize::from(night), 1.0 - figure.clear);
        let milk = (kind.milk[n] + if night { 0.05 * pressed } else { 0.0 }) * (1.0 - black);
        let white = inks.white();
        for d in &self.dots {
            let (x, y) = (i32::from(d.at.0), i32::from(d.at.1));
            if y < r.y0 || y >= r.y1 || x < r.x0 || x >= r.x1 {
                continue;
            }
            // (how light it is and how much of it is there, one over the other)
            let (mut v, mut a) = (milk, milk);
            let mut over = |tone: f32, there: f32| (v, a) = (v + (tone - v) * there, a + (1.0 - a) * there);
            over(0.0, (d.shade + if night { 0.0 } else { 0.05 * pressed * (1.0 - black) }).min(1.0));
            over(if night { 0.0 } else { 0.06 }, d.line);
            let h = (0.5 + 0.5 * (d.way.0 * c + d.way.1 * s)).powi(2);
            over(1.0, (d.light + d.hers * h * h + d.pool * (0.3 + h) * white).min(1.0));
            over(0.0, black);
            let i = (y - from) as usize * dust.w + x as usize;
            let grain = dust.px.get(i).map_or(0, |p| p & 255);
            if grain > 0 {
                let ink = inks.at(d.way, 1.0 - black);
                over(ink, (grain as f32 / 255.0 * if ink < 0.5 { 1.2 } else { 1.0 }).min(1.0));
            }
            let [v, a] = [v, a].map(|n| (n * d.there * 255.0 + 0.5) as u32);
            let v = v.min(a);
            out[y as usize * 720 + x as usize] = a << 24 | v << 16 | v << 8 | v;
        }
    }
}

/// The ink of her dust in each of eight places round her line, from the right on clockwise: 0 dark, 1 white.
#[derive(Clone, Copy, Debug)]
pub struct Inks {
    is: [f32; 8],
    /// How light it is there with the milk in it.
    page: [f32; 8],
    known: bool,
}
impl Default for Inks {
    fn default() -> Self {
        Inks { is: [0.0; 8], page: [255.0; 8], known: false }
    }
}
/// Under this it is dark there (of 255); and where it was dark or light before it has to be so by this much more, or a page between the two would change it all the time.
const DARK: f32 = 118.0;
const SAME: f32 = 14.0;
impl Inks {
    /// So light the page is there now (0 to 255), `dt` after it was looked at last. The first time all of them have it at once.
    pub fn hears(&mut self, light: [f32; 8], milk: f32, dt: f32) {
        self.page = light.map(|page| page + (255.0 - page) * milk);
        for (is, page) in self.is.iter_mut().zip(self.page) {
            let to = if page < DARK + if !self.known { 0.0 } else if *is > 0.5 { SAME } else { -SAME } { 1.0 } else { 0.06 };
            *is = if self.known { to + (*is - to) * (-16.0 * dt).exp() } else { to };
        }
        self.known = true;
    }
    pub fn forgets(&mut self) {
        self.known = false;
    }
    /// How much of her is white.
    fn white(&self) -> f32 {
        ((self.is.iter().sum::<f32>() / 8.0 - 0.3) / 0.5).clamp(0.0, 1.0)
    }
    /// It that way from her middle, with so much of the page still seen. It is dark or white, and hardly ever between the two: on a grey page she would not be there. (So as the glass fills with black she is white from the moment it is dark.)
    fn at(&self, way: (f32, f32), clear: f32) -> f32 {
        let v = (way.1.atan2(way.0) / std::f32::consts::TAU).rem_euclid(1.0) * 8.0;
        let (i, k) = (v as usize % 8, v.fract());
        let between = |all: &[f32; 8]| all[i] + (all[(i + 1) % 8] - all[i]) * k;
        if between(&self.page) * clear < DARK && clear < 1.0 { 1.0 } else { 0.06 + 0.94 * smoothstep(0.44, 0.60, between(&self.is)) }
    }
}
/// How much milk is in it, for what is seen of the page through it.
pub fn milk(is: Is, night: bool) -> f32 {
    kind(is).map_or(0.0, |k| k.milk[usize::from(night)])
}
