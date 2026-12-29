//! A menu that comes out of a key, as the iPhone's does out of its globe: a card with rows, one word each. A finger that stays down goes over the rows and lifts on one; a tap leaves it open, and a second one chooses. A touch beside it closes it,
//! and does nothing else. (The keyboard's two signs open one: ../keyboard/choose.rs.)
//!
//! Its measures are the rules for a container in a container (docs/design/os-store/v27.md, measured on the iPhone): a row is a capsule, `ROW` high, no gap between two; the card stands `ROUND` round them on every side, so its corner is the
//! capsule's and that, about one centre; a word begins twice as far from its row's end; two groups are `ROUND` further apart. One grey, and what is chosen lies in it in white.
//!
//! It comes out of its key as a drop, with its rows on it, and goes back into that (pours.rs). And it is used as the iPhone's (docs/design/os-store/v29.md, "Measured on the iPhone", 1, "The gesture"):
//! 1. The key is lit and grows under a finger. 2. As that lifts the menu opens; or by itself after `STAYS`, and the finger need not lift. 3. It goes straight on into the menu: one mark goes along with it from row to row, a little behind,
//! so one sees that it is the same one. 4. A soft light is under it. 5. Beyond the menu the mark goes out, and the card clings to the finger. 6. Let go there nothing is chosen, and it stays open; a tap beside it closes it. 7. Let go on a row
//! that is chosen, and the menu goes in the same picture. 8. It takes every touch from its first picture on, and a tap on its key while it goes brings it back.
use crate::faceplate::{self as fp, branch::smooth, pours::{Pour, Shape, STAYS}, spring::{spring, Motion}, tokens::device, Style, Typography, SCALE};
use crate::{device::{TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP}, Canvas, Color};
use std::{cell::RefCell, hash::{Hash, Hasher}};

pub const ROW: f32 = 48.0;
/// Between the card and what lies in it.
pub const ROUND: f32 = 10.0;
/// The card's corner: a row's and the distance between the two.
pub const CORNER: f32 = ROW / 2.0 + ROUND;
/// From a row's end to its word, and to its sign.
const IN: f32 = 18.0;
const SIGN: f32 = 18.0;
/// Between a word and the sign behind it.
const APART: f32 = 14.0;
const LEAST: f32 = 196.0;
/// How far from the side of the glass it stands: as far as the keys do, so that its edge is theirs. (It stood four points further in, and beside it one saw a little of the keys it covers.)
const BESIDE: f32 = fp::interactions::keyboard::SIDE;
/// What is back from under it comes in no fewer than so many steps (a share for each picture).
const BACK: f32 = 0.34;
/// About as wide as a key with a letter: of something it covers at least so much is seen beside it, or nothing.
const LOOKS_OUT: f32 = 30.0;
/// How far under the glass's upper edge at least.
const UNDER_TOP: f32 = 10.0;
/// So far over its lowest row, or beside it, a finger still is on that one: a thumb is not a point.
const NEAR: f32 = 6.0;
const WORD: Style = Style { mono: false, size: 16.0, line: 24.0, weight: 400, tracking_em: 0.0, uppercase: false };
/// The mark goes from row to row like this: four pictures, and it never passes one; and it comes and goes out.
const GOES: fp::tokens::Spring = spring(0.13, 0.95);
const LIGHTS: fp::tokens::Spring = spring(0.30, 1.0);
/// The light under a finger: so wide at first and in the end (points, half of it), so much of the row's tone in its middle, and so long until it is wide and pale (seconds).
const LIGHT: [(f32, f32); 2] = [(72.0, 0.50), (144.0, 0.25)];
const SPREADS: f32 = 0.5;

/// What a row says.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub word: String,
    /// It is in use: a check stands at its end.
    pub on: bool,
    /// It begins another group.
    pub apart: bool,
}
impl Row {
    pub fn new(word: impl Into<String>, on: bool) -> Row {
        Row { word: word.into(), on, apart: false }
    }
    pub fn apart(self) -> Row {
        Row { apart: true, ..self }
    }
}
/// Its tones: what the key's sign stands on, the card, the row a finger is on (or that is chosen), and the words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    pub key: Color,
    pub card: Color,
    pub row: Color,
    pub ink: Color,
}

/// What a touch did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Nothing,
    /// This row is chosen; the menu goes.
    Chose(usize),
    /// It goes, and nothing is chosen.
    Left,
}

pub struct Menu {
    rows: Vec<Row>,
    /// The upper edge of each row, from the card's.
    tops: Vec<f32>,
    /// The place of the key it came out of, where a finger still is on that (left, top, width, height: points of the glass).
    from: [f32; 4],
    pour: Pour,
    at: Option<usize>,
    /// Where the mark is (its upper edge, from the card's), and how much of it is seen.
    mark: Motion,
    seen: Motion,
    /// The finger that is on it, where that is (points of the glass); and its light: where, how old, how much of it is left.
    finger: Option<(f32, f32)>,
    light: Option<((f32, f32), f32, f32)>,
    /// How long until a finger that stays on the key opens it.
    waits: Option<f32>,
    /// A finger came down beside it: as that lifts the menu goes.
    beside: bool,
    turn: u32,
    /// What lies under it and goes with that: where, how much of it is seen, and as of which turn.
    under: RefCell<Vec<([f32; 4], f32, u32)>>,
}
impl Menu {
    /// A finger has come down on `key`, which it has anywhere in `from` (left, top, width, height). The menu that opens out of that stands over it, its lower edge at `foot`: at the side of the glass the key is nearer to.
    pub fn new(f: &Typography, rows: Vec<Row>, key: Shape, from: [f32; 4], foot: f32) -> Menu {
        let (mut tops, mut y) = (Vec::new(), ROUND);
        for (n, row) in rows.iter().enumerate() {
            y += if row.apart && n > 0 { ROUND } else { 0.0 };
            tops.push(y);
            y += ROW;
        }
        let glass = device::HANDSET.width;
        // (where one has a check all leave room for it)
        let sign = if rows.iter().any(|r| r.on) { APART + SIGN } else { 0.0 };
        let words = rows.iter().map(|r| f.width(WORD, &r.word)).fold(0.0, f32::max);
        let wide = (words + sign + 2.0 * (IN + ROUND)).ceil().clamp(LEAST, glass - 2.0 * BESIDE);
        let high = y + ROUND;
        let left = if from[0] + from[2] / 2.0 > glass / 2.0 { glass - BESIDE - wide } else { BESIDE };
        let mut pour = Pour::new(key, Shape { at: [left, (foot - high).max(UNDER_TOP), wide, high], corner: CORNER, tone: key.tone });
        pour.presses(true);
        Menu { rows, tops, from, pour, at: None, mark: Motion::at(0.0), seen: Motion::at(0.0), finger: None, light: None, waits: Some(STAYS), beside: false, turn: 1, under: RefCell::default() }
    }
    /// Its rows say something else (another one is in use): they are as many, and where they were.
    pub fn says(&mut self, rows: Vec<Row>) {
        if rows.len() == self.rows.len() {
            self.rows = rows;
        }
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    /// It is on its way back: no touch is its own any more, but one on its key.
    pub fn goes(&self) -> bool {
        self.pour.goes() && self.waits.is_none()
    }
    pub fn gone(&self) -> bool {
        self.pour.gone()
    }
    pub fn moving(&self) -> bool {
        let on = |m: &Motion| m.value != m.target || m.velocity != 0.0;
        self.pour.moving() || self.waits.is_some() || on(&self.mark) || on(&self.seen) || self.light.is_some_and(|l| l.1 < SPREADS || self.finger.is_none())
    }
    /// How far it is open, 0 to 1.
    pub fn far(&self) -> f32 {
        self.pour.far()
    }
    /// The row a finger is on, or that was chosen.
    pub fn at(&self) -> Option<usize> {
        self.at
    }
    /// How far its key is lit by the finger on it.
    pub fn lit(&self) -> f32 {
        self.pour.lit()
    }
    fn opens(&mut self) {
        self.waits = None;
        self.pour.opens();
    }
    pub fn closes(&mut self) {
        (self.at, self.waits, self.finger) = (None, None, None);
        self.pour.presses(false);
        self.pour.closes();
    }
    /// It is not there any more, at once.
    pub fn leaves(&mut self) {
        self.closes();
        self.pour.at_once();
        [&mut self.mark, &mut self.seen].into_iter().for_each(|m| m.set(m.target));
        self.light = None;
    }
    pub fn step(&mut self, dt: f32) {
        self.turn += u32::from(self.moving());
        if let Some(left) = &mut self.waits {
            *left -= dt;
            if *left <= 0.0 {
                fp::feel::haptic("press");
                self.opens();
            }
        }
        self.pour.step(dt);
        self.seen.target = if self.at.is_some() { 1.0 } else { 0.0 };
        self.mark.step_loose(dt, &GOES, 0.02);
        self.seen.step_loose(dt, &LIGHTS, 0.004);
        if let Some((_, age, left)) = &mut self.light {
            *age = (*age + dt).min(SPREADS);
            if self.finger.is_none() {
                *left -= dt / 0.25;
            }
        }
        self.light = self.light.filter(|l| l.2 > 0.0);
    }
    /// A finger is on that row now, or on none.
    fn marks(&mut self, at: Option<usize>) {
        if at == self.at {
            return;
        }
        self.at = at;
        if let Some(n) = at {
            fp::feel::haptic("tick");
            self.mark.target = self.tops[n];
            if self.seen.value < 0.05 {
                // (it comes where the finger is)
                self.mark.set(self.tops[n]);
                self.seen.value = 1.0;
            }
        }
    }
    /// So much of the mark is seen, and it is there (from the card's upper edge).
    pub fn mark(&self) -> (f32, f32) {
        (self.seen.value.clamp(0.0, 1.0), self.mark.value)
    }
    /// The card and the key as one body, as far as they are now.
    pub fn pour(&self) -> &Pour {
        &self.pour
    }
    /// How much there is to be seen now of something that lies at `place` (left, top, width, height) under it: 1, all of it. What counts is how much of it would look out where the card stands: where that is less than `LOOKS_OUT` it goes, as
    /// fast as the card gets over it, and is back as that leaves; or slivers of it would stand beside the card and in its round corners. Where more of it is seen (the space bar) it stays as it is: that is only covered.
    ///
    /// The card goes a little beyond its place and comes home: what has gone under it stays gone meanwhile, and what is back stays (`under`).
    pub fn spares(&self, place: [f32; 4]) -> f32 {
        let ([x, y, w, h], [left, top, wide, high]) = (place, self.card());
        let out = (left - x).max(x + w - left - wide).max(top - y).max(y + h - top - high);
        let all = if out >= LOOKS_OUT { 0.0 } else { self.pour.card.covers(place) };
        if all <= 0.0 {
            return 1.0;
        }
        let now = 1.0 - smooth(0.30, 0.90, self.pour.body().covers(place) / all);
        let mut under = self.under.borrow_mut();
        let at = under.iter().position(|u| u.0 == place).unwrap_or_else(|| { under.push((place, if self.pour.goes() || self.pour.stands() { now } else { 1.0 }, 0)); under.len() - 1 });
        let (_, seen, turn) = &mut under[at];
        if *turn != self.turn {
            *turn = self.turn;
            *seen = if self.pour.goes() { seen.max(now.min(*seen + BACK)) } else { seen.min(now) };
        }
        *seen
    }
    /// A number that is another one whenever it has moved, or a finger on it has.
    pub fn turn(&self) -> u32 {
        self.turn
    }
    /// Where it stands open: left, top, width, height.
    pub fn card(&self) -> [f32; 4] {
        self.pour.card.at
    }
    /// The middle of a row.
    pub fn middle(&self, n: usize) -> (f32, f32) {
        (self.card()[0] + self.card()[2] / 2.0, self.card()[1] + self.tops[n] + ROW / 2.0)
    }
    fn on(&self, x: f32, y: f32) -> Option<usize> {
        let [left, top, wide, _] = self.card();
        // (a gap between two groups is nobody's; at the outer sides one is a little more generous)
        (left - NEAR..left + wide + NEAR).contains(&x).then(|| self.tops.iter().position(|t| (top + t..top + t + ROW).contains(&y))).flatten()
    }
    fn inside(&self, x: f32, y: f32) -> bool {
        let [left, top, wide, high] = self.card();
        (left - NEAR..left + wide + NEAR).contains(&x) && (top - NEAR..top + high + NEAR).contains(&y)
    }
    fn on_key(&self, x: f32, y: f32) -> bool {
        let [left, top, wide, high] = self.from;
        (left - NEAR..left + wide + NEAR).contains(&x) && (top - NEAR..top + high + NEAR).contains(&y)
    }
    /// Whether a touch is its own: all of them while it is there, and on its way back only one that comes down on its key.
    pub fn has(&self, kind: u16, x: f32, y: f32) -> bool {
        !self.goes() || kind == TOUCH_DOWN && self.on_key(x, y)
    }
    /// A touch, wherever it is.
    pub fn touch(&mut self, kind: u16, x: f32, y: f32) -> Did {
        if !self.has(kind, x, y) {
            return Did::Nothing;
        }
        self.turn += 1;
        match kind {
            TOUCH_DOWN if self.goes() => {
                // (its key again, while it is on its way back into that)
                (self.beside, self.waits) = (false, Some(STAYS));
                self.pour.presses(true);
            }
            TOUCH_DOWN => {
                self.beside = !self.inside(x, y);
                if !self.beside {
                    self.finger = Some((x, y));
                    self.light = Some(((x, y), 0.0, 1.0));
                    self.at = None;
                    self.marks(self.on(x, y));
                }
            }
            TOUCH_MOVE if self.waits.is_some() => {
                // (it has left the key before anything opened: it meant something else)
                if !self.on_key(x, y) {
                    self.closes();
                    return Did::Left;
                }
            }
            TOUCH_MOVE if !self.beside => {
                let (within, was) = (self.inside(x, y), self.finger.is_some());
                self.finger = (within || was).then_some((x, y));
                if let Some(at) = self.finger {
                    match &mut self.light { Some(l) => l.0 = at, None => self.light = Some((at, 0.0, 1.0)) }
                }
                self.marks(self.on(x, y));
                // (until it has been in the menu it is on its way there, and pulls at nothing)
                let [left, top, wide, high] = self.card();
                let beyond = |v: f32, from: f32, long: f32| if v < from { v - from } else { (v - from - long).max(0.0) };
                self.pour.pulls((was && !within).then(|| [beyond(x, left, wide), beyond(y, top, high)]));
            }
            TOUCH_UP => {
                self.pour.presses(false);
                self.pour.pulls(None);
                self.finger = None;
                if self.waits.is_some() {
                    // (a tap: it opens as the finger lifts, and stays)
                    self.opens();
                } else if std::mem::take(&mut self.beside) {
                    self.closes();
                    return Did::Left;
                } else if let Some(n) = self.at.take() {
                    // (chosen, and it goes in the same picture)
                    self.closes();
                    return Did::Chose(n);
                }
            }
            _ => {}
        }
        Did::Nothing
    }

    /// It with its key, everything `down` lower (whole device pixels). The key's sign belongs on top of that.
    pub fn draw(&self, c: &mut Canvas, f: &Typography, down: i32, t: &Tones) {
        // (which writing it is: while it moves another one is made only for what one could see)
        let ((seen, mark), step) = (self.mark(), |v: f32| (v * 2.0).round() as i32);
        let mut what = std::hash::DefaultHasher::new();
        (step(seen * 32.0), step(if seen > 0.0 { mark } else { 0.0 }), [t.card, t.row, t.ink], self.rows.iter().map(|r| r.on).collect::<Vec<_>>()).hash(&mut what);
        if let Some(((x, y), age, left)) = self.light {
            [x, y, age * 20.0, left * 16.0].map(step).hash(&mut what);
        }
        self.pour.toned(t.key, t.card).draw(c, [0, down], what.finish(), |c, dx, dy| c.shifted(dy, |c| {
            let [left, top, wide, _] = self.card();
            let (dx, dy) = (dx as f32 / SCALE, dy as f32 / SCALE);
            if seen > 0.004 {
                c.soft_rect_in(fp::bounds(left + ROUND + dx, top + mark + dy, wide - 2.0 * ROUND, ROW), ROW / 2.0 * SCALE, crate::corner::KEY_CURVE, crate::mix(t.card, t.row, seen) | 0xFF00_0000);
            }
            self.glows(c, [dx, dy], t);
            for (row, at) in self.rows.iter().zip(&self.tops) {
                let (left, top, wide) = (left + ROUND + dx, top + at + dy, wide - 2.0 * ROUND);
                let room = wide - 2.0 * IN - if row.on { SIGN + APART } else { 0.0 };
                f.label(c, WORD, &f.fit(WORD, &row.word, room), left + IN, top + (ROW - WORD.line) / 2.0, t.ink);
                if row.on {
                    check(c, left + wide - IN - SIGN, top + (ROW - SIGN) / 2.0, t.ink);
                }
            }
        }));
    }
    /// The light under the finger, on the card and in its shape: soft, and as it gets wider it gets pale. (In fields of two by two pixels: it has no edge one could see.)
    fn glows(&self, c: &mut Canvas, [dx, dy]: [f32; 2], t: &Tones) {
        let Some(((x, y), age, left)) = self.light else { return };
        let k = 1.0 - (1.0 - age / SPREADS).powi(2);
        let (half, much) = ((LIGHT[0].0 + (LIGHT[1].0 - LIGHT[0].0) * k) * SCALE, (LIGHT[0].1 + (LIGHT[1].1 - LIGHT[0].1) * k) * left * (age / 0.05).min(1.0));
        let (mx, my, card, row) = ((x + dx) * SCALE, (y + dy) * SCALE, self.pour.card, c.toned(t.row));
        let room = fp::bounds(card.at[0] + dx, card.at[1] + dy, card.at[2], card.at[3]);
        let within = room.intersect(c.clip()).intersect(crate::Rect::new((mx - half) as i32, (my - half) as i32, (mx + half) as i32 + 1, (my + half) as i32 + 1));
        // (how much of it there is, so far from its middle)
        let soft: [u32; 65] = std::array::from_fn(|n| { let q = 1.0 - n as f32 / 64.0; (much * q * q * (3.0 - 2.0 * q) * 256.0) as u32 });
        let (wide, scale, r) = (c.w, 64.0 / (half * half), card.corner * SCALE);
        for by in (within.y0..within.y1).step_by(2) {
            let v = (by as f32 + 1.0 - my).powi(2);
            // (the card's round corners have none of it beyond them)
            let over = (r - (by - room.y0) as f32).max(r - (room.y1 - by) as f32).clamp(0.0, r);
            let side = (r - (r * r - over * over).max(0.0).sqrt()).ceil() as i32;
            let (from, to) = (within.x0.max(room.x0 + side), within.x1.min(room.x1 - side));
            for bx in (from..to).step_by(2) {
                let n = ((bx as f32 + 1.0 - mx).powi(2) + v) * scale;
                let m = if n < 64.0 { soft[n as usize] } else { 0 };
                if m > 0 {
                    for py in by..(by + 2).min(within.y1) {
                        for at in &mut c.px[py as usize * wide..][bx as usize..(bx + 2).min(to) as usize] {
                            *at = crate::canvas::mix_w(*at, row, m);
                        }
                    }
                }
            }
        }
    }
}

/// The check at the end of a row, `SIGN` across at (x, y): the one the stores have (shop/parts.rs), which is not there in an application that needs no network.
fn check(c: &mut Canvas, x: f32, y: f32, ink: Color) {
    const WAY: [(f32, f32); 3] = [(5.0, 12.5), (9.7, 17.2), (19.0, 7.5)];
    let side = (SIGN * SCALE) as usize;
    let at = |p: (f32, f32)| (p.0 / 24.0 * side as f32, p.1 / 24.0 * side as f32);
    let mut cover = vec![0u8; side * side];
    for two in WAY.windows(2) {
        super::flower::stroke(&mut cover, side, at(two[0]), at(two[1]), 1.7 * SCALE / 2.0);
    }
    for (n, row) in cover.chunks_exact(side).enumerate() {
        c.blend_row(fp::px(x), fp::px(y) + n as i32, row, ink);
    }
}

#[cfg(test)]
mod tests;
