//! A card that comes out of a key and goes back into it, by the law of the iPhone's menus (docs/design/os-store/v29.md, "Measured on the iPhone", 1: read there in every picture; all lengths are times 0.9 here).
//!
//! There are two bodies in one skin. As it comes, the key itself is the drop: it gets small and goes a quarter of the way along, and out of its middle grows the card, softly joined to it for as long as the two are near. As it goes, the
//! card gets as small as a dot, and the key grows again, takes the drop in, is thrown a little past its place by that, and comes back. So at rest there is the one or the other, never both.
//!
//! **One number moves it** (`way`, 0 to 1: a spring that passes its end by 3 %, once): the card's width; its height, for the body is as high as it is wide at first and turns into the card's proportion on its way; its middle; the key; and how
//! much of what is written is seen, and how sharp. So nothing comes loose. Only two things have a time of their own: up or down the card goes farther than its place and comes home (`dips`: a drop with a weight, that falls out of the key and is
//! caught), and its corners come last (`corners`): it is round until nearly all of it is there. Turned round, wherever it is, each of them goes on from where it is and as fast as it is.
//!
//! What is written on the card lies on the body, from its upper left corner on, and as large as that is; out of focus and pale at first. Where the body is still round it melts into the rim. It is drawn once, at its full size, and that picture
//! is carried; where the card rests it is drawn itself, so nothing is left that could jump. It has no shade.
//!
//! ```ignore
//! let mut card = Pour::new(Shape::round([304., 746., 34., 34.], GREY), Shape { at: [124., 500., 226., 232.], corner: 34.0, tone: GREY }); // shut
//! card.presses(true);                             // a finger is on the key: it lights (`lit`) and grows
//! card.opens();                                   // or `closes`: whenever, from wherever it is (`opens_at`, `closes_at`: as fast as a finger threw it)
//! card.pulls(Some([0.0, 80.0]));                  // a finger is so far beyond the open card: it clings to that; None: it has let go
//! if card.step(dt) { /* another picture */ }      // seconds since the last one; every loop has to come back for that as long as `moving`
//! // the page (as much darker as `far` says) WITHOUT the key, then this, then the sign of the key where, as large and as clear as `sign` says
//! card.draw(cv, [0, 0], what, |cv, dx, dy| { /* what is written on the card, at its place on the glass and (dx, dy) device pixels from there */ });
//! if card.gone() { /* the key is itself again: draw that, and forget this */ }
//! ```
//!
//! `what` says which writing it is: a number that is another one whenever `write` would draw something else (the row under a finger, the page's appearance). While the card moves `write` is asked only then.
use super::branch::{smooth, Cover, Liquid, Part, CELL};
use super::spring::{spring, Motion};
use super::tokens::Spring;
use super::SCALE;
use crate::canvas::{blend_slice_w, fill_u32, mix_slices, mix_toward, mix_w};
use crate::{corner::stretch, Canvas, Color, Rect};
use std::{cell::RefCell, sync::atomic::{AtomicU64, Ordering}};

/// It comes, and it goes: half of it is there after 5 pictures, all of it after 12, and it passes that by 3 % once. It goes back in 20, slower than it came.
pub const OPENS: Spring = spring(0.35, 0.75);
pub const CLOSES: Spring = spring(0.49, 0.80);
/// Which of the two one sees, the key or the card: their tones, and what is on them. It never swings.
const GLASS: Spring = spring(0.20, 1.0);
/// A finger that stays on the key for so long opens the card under it (seconds).
pub const STAYS: f32 = 0.18;
/// The first picture of its way is so many seconds on already: a touch is answered in the next picture.
const AHEAD: f32 = 0.008;

/// Something that is pushed one way for a moment and comes home by itself: to where and how it is pushed, for how long, and the spring it comes home by. Its furthest is 1.
struct Push(f32, Spring, f32, Spring);
/// The card on top of its way, away from the key, as it comes and as it goes; and the key, away from the card, as it takes the drop.
const OUT_OF_IT: Push = Push(0.60, spring(0.284, 0.01), 0.094, spring(0.34, 0.70));
const BACK_TO_IT: Push = Push(0.93, spring(0.112, 0.66), 0.081, spring(0.282, 0.92));
const INTO_KEY: Push = Push(4.9, spring(1.40, 0.01), 0.125, spring(0.505, 0.75));
/// That much is all of it: so much of the card's height, and never more than so many points. And of that the key is thrown so much.
const DIPS: [(f32, f32); 2] = [(0.20, 43.0), (0.21, 45.0)];
const THROWN: f32 = 0.37;

/// The corners set off so much later than the rest, on the same spring (0.08 s for a card from the top, 0.1 s for one from the foot); and they come from so round (of the card's width), or on the way back get as round as that.
const CORNERS_LATER: f32 = 0.092;
const CORNERS_FROM: [f32; 2] = [0.75, 0.50];

/// The card begins so wide (of its key), and lies in that. The key gets so small, and goes such a share of the way to the card's middle: there it lies in the card.
const FIRST: f32 = 0.35;
const LAST: f32 = 0.25;
const ALONG: f32 = 0.25;
/// The fastest a finger can throw it (of the way, a second).
const FASTEST: f32 = 12.0;
/// How softly the two run into each other (points): never more softly than so many times what the smaller one looks out of the larger.
const JOINT: f32 = 22.0;
const OUT: f32 = 1.6;

/// Where the key has another tone than its card (`of_two_tones`: a black key and a grey card, 336 wide): what of it is left by so much of the way is nothing, by these curves as the card comes and as it goes, or it would lie on the card as a black dot; it
/// goes a third of the way along, and holds the card by a longer neck. The skin has one tone in every picture, which turns from the one into the other in this part of the way. What is written lies about the card's middle, and is so much
/// smaller in a body that is still round: so low a card would cut off both ends of its first and its last row. And the key is thrown by less: it stands close to the glass's edge.
const ALL_OF_IT: (f32, [f32; 2]) = (0.66, [1.25, 0.8]);
const THIRD: f32 = 0.34;
const NECK: f32 = 44.0;
const TURNS: (f32, f32) = (0.05, 0.52);
const INSIDE: f32 = 0.14;
const LESS: f32 = 0.14;

/// Under a finger the key grows by so many points, on this spring, so much later; its light is there sooner.
const GROWS: f32 = 14.4;
const GROWN: Spring = spring(0.25, 0.64);
const GROWS_LATER: f32 = 0.05;
const LIGHT: Spring = spring(0.085, 1.0);

/// A finger that pulls beyond the open card takes it along by so much of its way, across and down; the card gets longer that way, by so much for each point of it, and as much narrower. Let go it comes home by this, and passes that once.
const CLINGS: [f32; 2] = [0.06, 0.095];
const LONGER: f32 = 0.000_19;
const FOLLOWS: Spring = spring(0.10, 1.0);
const HOME: Spring = spring(0.59, 0.50);

/// What is written is so far out of focus before it comes (device pixels of its own size, as far as that still tells); and it melts into the rim of a body that is still round, over so many points.
const BLUR: f32 = 14.0;
const MELTS: f32 = 9.0;
/// Where a key's words go in one part of the way and come back in another (`signed`).
type Parts = [(f32, f32); 2];
/// The curve of the phone's own corners.
const CURVE: f32 = 2.64;

/// Something round on the glass: left, top, width, height and its corner (points), and its tone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub at: [f32; 4],
    pub corner: f32,
    pub tone: Color,
}
impl Shape {
    /// As round as it can be.
    pub fn round(at: [f32; 4], tone: Color) -> Shape {
        Shape { at, corner: at[2].min(at[3]) / 2.0, tone }
    }
    /// How early its bend may begin: as the phone's own corners do where there is room for that, and as round as a key where there is none.
    fn bend(&self) -> f32 {
        let room = self.at[2].min(self.at[3]) / 2.0 / self.corner.max(0.01);
        if room >= stretch(CURVE) {
            return CURVE;
        }
        let (mut a, mut b) = (2.0, CURVE);
        for _ in 0..12 {
            let n = (a + b) / 2.0;
            if stretch(n) <= room { a = n } else { b = n }
        }
        a
    }
    fn middle(&self) -> [f32; 2] {
        [self.at[0] + self.at[2] / 2.0, self.at[1] + self.at[3] / 2.0]
    }
    /// How far a place is outside it (points).
    pub fn away(&self, x: f32, y: f32) -> f32 {
        let ([mx, my], r) = (self.middle(), self.corner);
        let (a, b) = ((x - mx).abs() - self.at[2] / 2.0 + r, (y - my).abs() - self.at[3] / 2.0 + r);
        a.max(0.0).hypot(b.max(0.0)) + a.max(b).min(0.0) - r
    }
    /// How much of what lies at a place (left, top, width, height) is under it: 0 to 1.
    pub fn covers(&self, [x, y, w, h]: [f32; 4]) -> f32 {
        const N: usize = 8;
        let at = |i: usize| (i as f32 + 0.5) / N as f32;
        (0..N * N).filter(|n| self.away(x + w * at(n % N), y + h * at(n / N)) < 0.0).count() as f32 / (N * N) as f32
    }
    /// It, on the curve `n`.
    fn part(&self, n: f32, size: f32) -> Part {
        let ([x, y], [w, h]) = (self.middle(), [self.at[2] * size, self.at[3] * size]);
        Part::pill_bent(x, y, w, h, self.corner * size * stretch(n), n)
    }
}

/// Where a push is by now: how far, and what is left of the time it is pushed.
#[derive(Clone, Debug, Default)]
struct Pushed {
    far: Motion,
    left: f32,
}
impl Pushed {
    /// It is pushed from now on, by so much of all of it.
    fn sets_off(&mut self, by: &Push, much: f32) {
        self.far.target = by.0 * much;
        self.left = by.2;
    }
    fn step(&mut self, dt: f32, by: &Push) {
        let (first, then) = (dt.min(self.left), (dt - self.left).max(0.0));
        if first > 0.0 {
            self.far.step_loose(first, &by.1, 0.0);
            self.left -= first;
        }
        if self.left <= 0.0 {
            self.far.target = 0.0;
        }
        if then > 0.0 && !self.rests() {
            self.far.step_loose(then, &by.3, 0.002);
        }
    }
    fn rests(&self) -> bool {
        self.left <= 0.0 && self.far.value == 0.0 && self.far.velocity == 0.0
    }
}

#[derive(Clone, Debug)]
pub struct Pour {
    pub key: Shape,
    pub card: Shape,
    /// How far it is on its way, 0 to 1; and how far one sees the card's glass and no more the key's.
    way: Motion,
    glass: Motion,
    /// How far the card is beyond its way, and how far the key is thrown.
    dips: Pushed,
    thrown: Pushed,
    /// How far its corners are the card's, how long until they set off, and how round they come from (of the card's width).
    corners: Motion,
    wait: f32,
    round: f32,
    /// The key under a finger: how far it has grown, its light, and how long until it grows.
    grown: Motion,
    light: Motion,
    held: f32,
    /// How far the open card has come along with a finger that is beyond it; and that there is one.
    clings: [Motion; 2],
    pulled: bool,
    /// The key has another tone than its card.
    two_tones: bool,
    id: u64,
}
impl Pour {
    /// Shut: nothing of it is seen.
    pub fn new(key: Shape, card: Shape) -> Pour {
        static ALL: AtomicU64 = AtomicU64::new(1);
        let still = Motion::at(0.0);
        Pour { key, card, way: still, glass: still, dips: Pushed::default(), thrown: Pushed::default(), corners: still, wait: 0.0, round: CORNERS_FROM[0], grown: still, light: still, held: 0.0, clings: [still; 2], pulled: false, two_tones: false, id: ALL.fetch_add(1, Ordering::Relaxed) }
    }
    /// The card takes its key's own place. (Since version 29 every key becomes its card: this says nothing any more.)
    pub fn itself(self) -> Pour {
        self
    }
    /// The key has another tone than its card (a black key, a grey card): the two are of one tone all the same, on their way from the one to the other.
    pub fn of_two_tones(self) -> Pour {
        Pour { two_tones: true, ..self }
    }
    /// The same with its key and its card somewhere else, or of another size, by now.
    pub fn placed(&self, key: Shape, card: Shape) -> Pour {
        Pour { key, card, ..self.clone() }
    }
    /// It is so far on its way, and comes.
    pub fn put(&mut self, way: f32) {
        self.rests_at(way);
        // (its glass is there before all of it is)
        self.glass.set((way / 0.75).min(1.0));
        (self.way.target, self.glass.target, self.corners.target) = (1.0, 1.0, 1.0);
    }
    fn rests_at(&mut self, way: f32) {
        [&mut self.way, &mut self.glass, &mut self.corners].into_iter().for_each(|m| m.set(way));
        (self.dips, self.thrown, self.wait, self.round) = (Pushed::default(), Pushed::default(), 0.0, CORNERS_FROM[0]);
    }
    /// The same in other tones: the page it stands on may be another one by now.
    pub fn toned(&self, key: Color, card: Color) -> Pour {
        let mut it = self.clone();
        (it.key.tone, it.card.tone) = (key, card);
        it
    }
    /// A finger is on the key (`on`), or no more. It opens nothing: whoever has the key says when (`opens`: as the finger lifts, or after it has stayed for `STAYS`).
    pub fn presses(&mut self, on: bool) {
        let to = if on { 1.0 } else { 0.0 };
        if self.light.target != to {
            self.held = if on { GROWS_LATER } else { 0.0 };
        }
        self.light.target = to;
    }
    /// How far the key is lit by the finger on it.
    pub fn lit(&self) -> f32 {
        self.light.value.clamp(0.0, 1.0)
    }
    /// A finger is so far beyond the open card's edges (points, across and down). None: it is not, or has let go.
    pub fn pulls(&mut self, by: Option<[f32; 2]>) {
        self.pulled = by.is_some();
        let by = by.unwrap_or_default();
        (0..2).for_each(|k| self.clings[k].target = by[k] * CLINGS[k]);
    }
    pub fn opens(&mut self) {
        self.goes_to(1.0, 0.0);
    }
    pub fn closes(&mut self) {
        self.pulls(None);
        self.goes_to(0.0, 0.0);
    }
    /// The same as fast as a finger threw it: so many points a second along the way between the two middles, towards where it goes.
    pub fn opens_at(&mut self, speed: f32) {
        self.goes_to(1.0, speed);
    }
    pub fn closes_at(&mut self, speed: f32) {
        self.pulls(None);
        self.goes_to(0.0, -speed);
    }
    fn goes_to(&mut self, to: f32, speed: f32) {
        if self.way.target != to {
            let shut = self.way.value == 0.0 && self.way.velocity == 0.0;
            // (its corners are as round as they are, whichever way they go on from here)
            let ([_, _, w, h], was, card) = (self.card.at, self.round, self.card.corner);
            let wide = h + (w - h) * self.wide();
            self.round = CORNERS_FROM[if to > 0.0 { 0 } else { 1 }];
            let (from, now) = (self.round * wide - card, was * wide - card);
            let round = (now * (1.0 - self.corners.value)).min(wide / 2.0 - card);
            if shut {
                self.corners.set(0.0);
            } else if from > 1.0 && self.round != was {
                self.corners.value = 1.0 - round / from;
                self.corners.velocity *= now / from;
            }
            // (it is pushed by as much as there is left of its way)
            let left = (to - self.way.value).abs().min(1.0);
            self.dips.sets_off(if to > 0.0 { &OUT_OF_IT } else { &BACK_TO_IT }, left);
            if to > 0.0 { self.thrown.left = 0.0 } else { self.thrown.sets_off(&INTO_KEY, left) }
            self.wait = if to > 0.0 { CORNERS_LATER * left } else { 0.0 };
            (self.way.target, self.glass.target) = (to, to);
            if speed != 0.0 {
                let ([kx, ky], [cx, cy]) = (self.key.middle(), self.card.middle());
                self.way.velocity += (speed / (cx - kx).hypot(cy - ky).max(20.0)).clamp(-FASTEST, FASTEST);
            }
            if shut {
                self.goes_on(AHEAD);
            }
        }
        if super::look().is("reduce", "on") {
            self.at_once();
        }
    }
    /// It is where it goes to.
    pub fn at_once(&mut self) {
        self.rests_at(self.way.target);
        [&mut self.grown, &mut self.light].into_iter().chain(&mut self.clings).for_each(|m| m.set(m.target));
        self.grown.set(self.light.target);
    }
    /// So many seconds on. True: that is another picture.
    pub fn step(&mut self, dt: f32) -> bool {
        let moves = self.moving();
        if moves {
            self.goes_on(dt);
        }
        moves
    }
    fn goes_on(&mut self, dt: f32) {
        let goes = self.goes();
        let by = if goes { &CLOSES } else { &OPENS };
        self.way.step_loose(dt, by, 0.0006);
        self.glass.step_loose(dt, &GLASS, 0.002);
        self.dips.step(dt, if goes { &BACK_TO_IT } else { &OUT_OF_IT });
        self.thrown.step(dt, &INTO_KEY);
        let then = dt - self.wait;
        self.wait = (self.wait - dt).max(0.0);
        if then > 0.0 {
            self.corners.target = self.way.target;
            self.corners.step_loose(then, by, 0.0006);
        }
        self.light.step_loose(dt, &LIGHT, 0.004);
        let then = dt - self.held;
        self.held = (self.held - dt).max(0.0);
        if then > 0.0 {
            self.grown.target = self.light.target;
            self.grown.step_loose(then, &GROWN, 0.004);
        }
        for m in &mut self.clings {
            m.step_loose(dt, if self.pulled { &FOLLOWS } else { &HOME }, 0.02);
        }
    }
    pub fn moving(&self) -> bool {
        let on = |m: &Motion| m.value != m.target || m.velocity != 0.0;
        on(&self.way) || on(&self.glass) || self.corners.value != self.way.target || on(&self.light) || self.grown.value != self.light.target || self.clings.iter().any(on) || !self.dips.rests() || !self.thrown.rests()
    }
    /// It is on its way back.
    pub fn goes(&self) -> bool {
        self.way.target < 0.5
    }
    /// It is in its key again, and that is still.
    pub fn gone(&self) -> bool {
        self.goes() && self.light.target == 0.0 && !self.moving()
    }
    /// How far it is open: for the page behind it, which gets darker by that.
    pub fn far(&self) -> f32 {
        self.way.value.clamp(0.0, 1.0)
    }
    /// How large the key is now, as a part of itself.
    pub fn key_size(&self) -> f32 {
        let grown = 1.0 + GROWS * self.grown.value / self.key.at[2].min(self.key.at[3]).max(1.0);
        if self.two_tones {
            let ((all, [comes, goes]), glass) = (ALL_OF_IT, self.glass.value.clamp(0.0, 1.0));
            return grown * (1.0 - self.way.value.max(0.0) / all).max(0.0).powf(goes + (comes - goes) * glass);
        }
        grown * (1.0 - (1.0 - LAST) * self.way.value)
    }
    /// How far it has the card's tone and no more the key's.
    fn turned(&self) -> f32 {
        if self.two_tones { smooth(TURNS.0, TURNS.1, self.way.value) } else { self.glass.value.clamp(0.0, 1.0) }
    }
    /// All that the card goes beyond its way, away from the key: across and down.
    fn dip(&self) -> [f32; 2] {
        let ([kx, ky], [cx, cy], [_, _, w, h], (share, most)) = (self.key.middle(), self.card.middle(), self.card.at, DIPS[usize::from(self.goes())]);
        if (cy - ky).abs() >= (cx - kx).abs() * 0.4 { [0.0, (cy - ky).signum() * (share * h).min(most)] } else { [(cx - kx).signum() * (share * w).min(most), 0.0] }
    }
    /// The key now.
    fn key_now(&self) -> Shape {
        let ([kx, ky], [cx, cy], [dx, dy]) = (self.key.middle(), self.card.middle(), self.dip());
        let (size, by) = (self.key_size(), self.thrown.far.value * if self.two_tones { LESS } else { THROWN });
        // (where it goes it lies in the card)
        let small = self.key.at[2].min(self.key.at[3]) * LAST / 2.0 + 1.0;
        let along = if self.two_tones { THIRD } else { (5..20).map(|n| n as f32 / 20.0).find(|a| *a >= ALONG && self.card.away(kx + (cx - kx) * a, ky + (cy - ky) * a) < -small).unwrap_or(1.0) } * self.way.value;
        let ([w, h], x, y) = ([self.key.at[2] * size, self.key.at[3] * size], kx + (cx - kx) * along - dx * by, ky + (cy - ky) * along - dy * by);
        Shape { at: [x - w / 2.0, y - h / 2.0, w, h], corner: self.key.corner * size, tone: self.key.tone }
    }
    /// The side that goes straight along its way, and that everything else about its form is measured by: its width (1), but for a card that is very low (0). A card may get lower or higher while it is open, so the one turns into the other.
    fn wide(&self) -> f32 {
        smooth(0.38, 0.50, self.card.at[3] / self.card.at[2].max(0.01))
    }
    /// The body now.
    pub fn body(&self) -> Shape {
        let k = self.way.value;
        let to = |a: f32, b: f32, k: f32| a + (b - a) * k;
        let ([kx, ky], [cx, cy], [dx, dy], [w, h]) = (self.key.middle(), self.card.middle(), self.dip(), [self.card.at[2], self.card.at[3]]);
        // (what it would be at its full size: as high as wide at first; a card that is very low the other way round, or it would be higher on its way than it is in the end)
        let by = self.wide();
        let (wide, whole) = (to(h, w, by), [to(to(h, w, k), w, by), to(h, to(w, h, k), by)]);
        let (x, y) = (to(kx, cx, k) + dx * self.dips.far.value + self.clings[0].value, to(ky, cy, k) + dy * self.dips.far.value + self.clings[1].value);
        let round = whole[0].min(whole[1]) / 2.0;
        let corner = to(self.round * wide, self.card.corner, self.corners.value).max(0.0).min(round);
        let size = (to(FIRST * self.key.at[2].min(self.key.at[3]), wide, k) / wide).max(0.0);
        // (a finger that pulls it makes it longer that way, and as much narrower: there is not more of it)
        let longer = |k: usize| 1.0 + (self.clings[k].value / CLINGS[k]).abs() * LONGER;
        let (wide, high) = (longer(0) / longer(1), longer(1) / longer(0));
        let [w, h] = [whole[0] * size * wide, whole[1] * size * high];
        Shape { at: [x - w / 2.0, y - h / 2.0, w, h], corner: corner * size, tone: crate::mix(self.key.tone, self.card.tone, self.turned()) | 0xFF00_0000 }
    }
    /// All that it and its key have of the glass now, the joint of the two with them: left, top, right and lower edge. (What is drawn again has to be at least that, in this picture and in the one before it.)
    pub fn reaches(&self) -> [f32; 4] {
        let ([l, t, w, h], [a, b, c, d]) = (self.body().at, self.key_now().at);
        [l.min(a), t.min(b), (l + w).max(a + c), (t + h).max(b + d)].into_iter().enumerate().map(|(n, v)| if n < 2 { v - 4.0 } else { v + 4.0 }).collect::<Vec<_>>().try_into().unwrap()
    }
    /// How large what is written is: as the body.
    pub fn size(&self) -> f32 {
        let (body, all) = (self.body(), self.card.at);
        let (now, round) = (body.at, |s: &Shape| 2.0 * s.corner / s.at[2].min(s.at[3]).max(0.01));
        let rounder = if self.two_tones { ((round(&body) - round(&self.card)) / (1.0 - round(&self.card)).max(0.05)).clamp(0.0, 1.0) } else { 0.0 };
        (1.0 - INSIDE * rounder) * (now[3] / all[3] + (now[2] / all[2] - now[3] / all[3]) * self.wide())
    }
    /// How much of it is seen, and how far out of focus it is (1: as far as it goes).
    pub fn clear(&self) -> (f32, f32) {
        (self.far() * self.glass.value.clamp(0.0, 1.0), 1.0 - self.far())
    }
    /// The key's sign: where the middle of it is, how large it is, and how much of it is seen. It is on the key and goes with that.
    pub fn sign(&self) -> ([f32; 2], f32, f32) {
        // (it grows with the key under a finger, but by half as much: it is a line, and gets thicker by that)
        let grown = 1.0 + 0.5 * GROWS * self.grown.value / self.key.at[2].min(self.key.at[3]).max(1.0);
        (self.key_now().middle(), grown * (1.0 - (1.0 - LAST) * self.way.value).max(0.0), (1.0 - self.far()) * (1.0 - self.glass.value.clamp(0.0, 1.0)))
    }
    /// How much of a key's words is seen, which go in the first of these parts of the way and come back in the second: words are read a little longer than a sign.
    pub fn signed(&self, parts: Parts) -> f32 {
        let [goes, comes] = parts.map(|(a, b)| 1.0 - smooth(a, b, self.way.value));
        comes + (goes - comes) * self.glass.value.clamp(0.0, 1.0)
    }
    /// It stands open and rests.
    pub fn stands(&self) -> bool {
        !self.goes() && !self.moving()
    }

    /// How softly the two run into each other now (points): never more than the smaller one looks out of the larger. As long as the one lies in the other they are one round thing already, and any softness between them would blow that up.
    fn joint(&self, key: &Shape, body: &Shape) -> f32 {
        let half = |s: &Shape| s.at[2].min(s.at[3]) / 2.0;
        let (small, large) = if half(key) < half(body) { (key, body) } else { (body, key) };
        let [x, y] = small.middle();
        (if self.two_tones { NECK } else { JOINT }).min((large.away(x, y) + half(small)).max(0.0) * OUT)
    }

    /// It and its key, everything `by` so many device pixels from its place. The sign of the key belongs on top of that.
    pub fn draw(&self, cv: &mut Canvas, by: [i32; 2], what: u64, write: impl FnOnce(&mut Canvas, i32, i32)) {
        let rests = self.stands();
        if self.gone() {
            return;
        }
        let (key_now, body, (seen, soft)) = (self.key_now(), self.body(), self.clear());
        let joint = self.joint(&key_now, &body);
        let key_bend = if 2.0 * self.key.corner > self.key.at[2].min(self.key.at[3]) - 0.5 { 2.0 } else { CURVE };
        let bend = 2.0 + (self.card.bend() - 2.0) * self.corners.value.clamp(0.0, 1.0);
        let (one, other) = ((!rests && key_now.at[2] > 0.4).then(|| key_now.part(key_bend, 1.0)), (body.at[2] > 0.4).then(|| body.part(bend, 1.0)));
        let two = one.is_some() && other.is_some();
        let mut all = match (one, other) {
            (Some(key), body) => { let mut all = Liquid::new(key, 0.0); if let Some(body) = body { all.add(body.runs(joint, joint)) } all }
            (None, Some(body)) => Liquid::new(body, 0.0),
            _ => return,
        };
        // (as they are on this page: in the dark, or in the tones of a look, each of the two is another one, and what lies between them lies between those)
        let [key, ground] = [self.key.tone, self.card.tone].map(|c| cv.toned(c));
        let tone = mix_w(key, ground, (self.turned() * 256.0).round() as u32);
        let (carried, mut write) = (!rests && seen > 0.002, Some(write));
        KEPT.with(|kept| {
            let kept = &mut *kept.borrow_mut();
            if let Some(write) = write.take_if(|_| carried) {
                kept.is((self.id, what, ground), self.room(), cv, write);
            }
            // where the body is, and which place of the picture lies on a pixel of it (device pixels)
            let ([l, t, w, h], size, room) = (body.at.map(|v| v * SCALE), self.size(), self.room());
            let span = (l.floor() as i32 - 1, (l + w).ceil() as i32 + 1);
            let own = [self.card.at[0] * SCALE - room.x0 as f32, self.card.at[1] * SCALE - room.y0 as f32];
            // (from its upper left corner on; or about its middle)
            let (from, own) = if self.two_tones { ([l + w / 2.0, t + h / 2.0], [own[0] + self.card.at[2] / 2.0 * SCALE, own[1] + self.card.at[3] / 2.0 * SCALE]) } else { ([l, t], own) };
            let mut rows = Rows::new(span, from, own, size, soft, (seen, tone, ground), body);
            let (clip, mut band) = (cv.clip(), i32::MIN);
            let two = two && key != tone && !self.two_tones;
            all.cells(clip.offset(-by[0], -by[1]), |x, y, cover| {
                if band != y {
                    band = y;
                    rows.fill(kept, y, carried);
                }
                for j in 0..CELL {
                    let on = y + j + by[1];
                    let (a, b) = ((x + by[0]).max(clip.x0), (x + CELL + by[0]).min(clip.x1));
                    if on < clip.y0 || on >= clip.y1 || a >= b {
                        continue;
                    }
                    let to = &mut cv.px[on as usize * cv.w..][a as usize..b as usize];
                    if let (Cover::All, false) = (&cover, two) {
                        rows.lay(to, a - by[0], j);
                        continue;
                    }
                    for (n, to) in to.iter_mut().enumerate() {
                        let at = a - by[0] + n as i32;
                        let m = match &cover {
                            Cover::All => 256,
                            Cover::Some(mask) => { let m = u32::from(mask[(j * CELL + at - x) as usize]); m + (m >> 7) }
                        };
                        if m > 0 {
                            let c = rows.at(at, j);
                            // (between the two, along the neck, it turns from the key's tone into the body's)
                            let c = if two { mix_w(key, c, (share(&key_now, &body, joint / JOINT, (at as f32 + 0.5) / SCALE, ((y + j) as f32 + 0.5) / SCALE) * 256.0) as u32) } else { c };
                            *to = if m >= 256 { c } else { mix_w(*to, c, m) };
                        }
                    }
                }
            });
        });
        if let Some(write) = write.filter(|_| rests) {
            let clip = cv.clip();
            cv.set_clip(self.room().offset(by[0], by[1]).intersect(clip));
            write(cv, by[0], by[1]);
            cv.set_clip(clip);
        }
    }
    /// The card on the glass (device pixels).
    fn room(&self) -> Rect {
        let [l, t, w, h] = self.card.at.map(|v| (v * SCALE).round() as i32);
        Rect::new(l & !1, t & !1, l + w, t + h)
    }
}
/// How much of a place is the body's in its tone: nothing on the key, and more and more on the way to the body; as long as a neck joins the two (`neck`, of all of it) the one runs into the other.
fn share(key: &Shape, body: &Shape, neck: f32, x: f32, y: f32) -> f32 {
    smooth(0.0, 1.0, key.away(x, y).max(0.0) / (body.away(x, y).max(0.0) + 0.5 + 14.0 * neck))
}

/// So many copies of what is written, each half as large as the one before: the smaller it is and the farther out of focus, the smaller the one it is taken from.
const COPIES: usize = 4;
#[derive(Default)]
struct Copy {
    w: usize,
    h: usize,
    px: Vec<Color>,
    /// In which rows there is anything.
    full: Vec<bool>,
}
impl Copy {
    /// The one that is half as large as `of`: every pixel of it from sixteen, so nothing in it has a corner. Beyond its sides is `ground`.
    fn half(&mut self, of: &Copy, ground: Color, sums: &mut Vec<[u32; 2]>) {
        let parts = |c: Color| [c & 0xFF_00FF, c >> 8 & 0xFF_00FF];
        (self.w, self.h) = (of.w.div_ceil(2), of.h.div_ceil(2));
        self.px.clear();
        self.px.resize(self.w * self.h, ground);
        self.full.clear();
        for y in 0..self.h {
            let rows: [Option<usize>; 4] = std::array::from_fn(|n| (2 * y + n).checked_sub(1).filter(|r| *r < of.h && of.full[*r]));
            self.full.push(rows.iter().any(Option::is_some));
            if !self.full[y] {
                continue;
            }
            // (first down, then across, 1 3 3 1 each way: 64 altogether)
            let beyond = parts(ground).map(|v| v * 8);
            sums.clear();
            sums.resize(of.w + 4, [0; 2]);
            for (row, w) in rows.iter().zip([1, 3, 3, 1]) {
                match row {
                    Some(r) => sums[1..].iter_mut().zip(&of.px[r * of.w..(r + 1) * of.w]).for_each(|(s, p)| { let [a, b] = parts(*p); s[0] += a * w; s[1] += b * w; }),
                    None => { let [a, b] = parts(ground); sums[1..of.w + 1].iter_mut().for_each(|s| { s[0] += a * w; s[1] += b * w; }) }
                }
            }
            sums[0] = beyond;
            sums[of.w + 1..].fill(beyond);
            for (x, to) in self.px[y * self.w..(y + 1) * self.w].iter_mut().enumerate() {
                let q: &[[u32; 2]; 4] = sums[2 * x..2 * x + 4].try_into().unwrap();
                let all = |i: usize| (q[0][i] + 3 * (q[1][i] + q[2][i]) + q[3][i] + 0x20_0020) >> 6 & 0xFF_00FF;
                *to = 0xFF00_0000 | all(0) | all(1) << 8;
            }
        }
    }
}
/// What is written on the card that moves, as it stands there open. (There is one of it: two seldom move at once, and the memory stays from one opening to the next.)
#[derive(Default)]
struct Kept {
    whose: Option<(u64, u64, Color)>,
    all: [Copy; COPIES],
    sums: Vec<[u32; 2]>,
}
thread_local!(static KEPT: RefCell<Kept> = RefCell::default());
impl Kept {
    fn is(&mut self, whose: (u64, u64, Color), room: Rect, like: &Canvas, write: impl FnOnce(&mut Canvas, i32, i32)) {
        if self.whose == Some(whose) || room.is_empty() {
            return;
        }
        let first = &mut self.all[0];
        (first.w, first.h) = (room.width() as usize, room.height() as usize);
        first.px.clear();
        first.px.resize(first.w * first.h, whose.2);
        {
            // SAFETY: the canvas has these pixels alone, and is gone before anybody else asks for them.
            let mut own = unsafe { Canvas::from_raw(first.px.as_mut_ptr(), first.w, first.h) };
            own.toned_as(like);
            write(&mut own, -room.x0, -room.y0);
        }
        first.full.clear();
        first.full.extend(first.px.chunks_exact(first.w).map(|row| row.iter().any(|p| *p != whose.2)));
        for n in 1..COPIES {
            let (before, after) = self.all.split_at_mut(n);
            after[0].half(&before[n - 1], whose.2, &mut self.sums);
        }
        self.whose = Some(whose);
    }
}

/// Sixteen rows of the body with what is written on it, between its two sides.
struct Rows {
    span: (i32, i32),
    /// The body, a place in it (device pixels), and where that is in the picture.
    body: Shape,
    from: [f32; 2],
    own: [f32; 2],
    size: f32,
    /// How much of the writing is seen (256ths), the body's tone, and the one the writing stands on.
    seen: u32,
    tone: Color,
    ground: Color,
    /// The body where nothing is written.
    plain: Color,
    px: Vec<Color>,
    full: [bool; CELL as usize],
    /// The two copies it is taken from, how much of the second (256ths), and for each column which place of each.
    of: [(usize, u32); 2],
    across: [Vec<(u32, u32)>; 2],
    row: Vec<Color>,
    two: Vec<Color>,
}
impl Rows {
    #[allow(clippy::too_many_arguments)]
    fn new(span: (i32, i32), from: [f32; 2], own: [f32; 2], size: f32, soft: f32, (seen, tone, ground): (f32, Color, Color), body: Shape) -> Rows {
        let seen = (seen * 256.0).round() as u32;
        // (out of focus it is taken from a smaller copy than its size asks for)
        let depth = (0.5 * ((1.0 / size.clamp(0.01, 1.0)).powi(2) + (BLUR * soft).powi(2)).log2()).clamp(0.0, (COPIES - 1) as f32);
        let first = (depth as usize).min(COPIES - 2);
        let second = ((depth - first as f32) * 256.0).round() as u32;
        let wide = (span.1 - span.0).max(0) as usize;
        Rows { span, body, from, own, size, seen, tone, ground, plain: mix_w(tone, ground, seen), px: vec![0; wide * CELL as usize], full: [false; CELL as usize], of: [(first, 256 - second), (first + 1, second)], across: [Vec::new(), Vec::new()], row: Vec::new(), two: Vec::new() }
    }
    /// The place of a pixel in a copy, from its first one on: which, and how far to the next (256ths).
    fn place(&self, v: f32, k: usize, copy: usize) -> (i32, u32) {
        let at = (((v + 0.5 - self.from[k]) / self.size + self.own[k]) / (1 << copy) as f32 - 0.5) * 256.0;
        let at = at.round() as i32;
        (at >> 8, (at & 255) as u32)
    }
    fn fill(&mut self, kept: &Kept, y: i32, carried: bool) {
        self.full = [false; CELL as usize];
        if !carried {
            return;
        }
        let wide = (self.span.1 - self.span.0) as usize;
        for n in 0..2 {
            let ((copy, share), w) = (self.of[n], kept.all[self.of[n].0].w as i32);
            if self.across[n].is_empty() && share > 0 {
                self.across[n] = (self.span.0..self.span.1).map(|x| self.place(x as f32, 0, copy)).map(|(i, f)| if i < 0 { (0, 0) } else if i >= w - 1 { ((w - 2).max(0) as u32, 256) } else { (i as u32, f) }).collect();
            }
        }
        self.two.resize(wide, 0);
        for j in 0..CELL as usize {
            let row = &mut self.px[j * wide..(j + 1) * wide];
            // one row out of each of the two copies. False: there is nothing in it
            let mut take = |n: usize, to: &mut [Color]| {
                let ((copy, share), of) = (self.of[n], &kept.all[self.of[n].0]);
                let at = ((((y + j as i32) as f32 + 0.5 - self.from[1]) / self.size + self.own[1]) / (1 << copy) as f32 - 0.5) * 256.0;
                let (v, f) = (at.round() as i32 >> 8, (at.round() as i32 & 255) as u32);
                let there = |r: i32| (0..of.h as i32).contains(&r) && of.full[r as usize];
                if share == 0 || !there(v) && !there(v + 1) {
                    return false;
                }
                let line = |r: i32| &of.px[r.clamp(0, of.h as i32 - 1) as usize * of.w..][..of.w];
                self.row.resize(of.w, 0);
                mix_slices(&mut self.row, line(v), line(v + 1), f);
                for (to, (i, f)) in to.iter_mut().zip(&self.across[n]) {
                    *to = mix_w(self.row[*i as usize], self.row[*i as usize + 1], *f);
                }
                true
            };
            let (one, two) = (take(0, row), take(1, &mut self.two));
            if !one && !two {
                continue;
            }
            if !one {
                fill_u32(row, self.ground);
            }
            if two { mix_toward(row, &self.two, self.of[1].1) } else { blend_slice_w(row, self.ground, self.of[1].1) }
            blend_slice_w(row, self.tone, 256 - self.seen);
            // (it melts into the rim, where that is round: how far this row of the body goes)
            let ([l, t, w, h], r) = (self.body.at, self.body.corner);
            let down = ((y + j as i32) as f32 + 0.5) / SCALE - t - h / 2.0;
            let over = (down.abs() - h / 2.0 + r).clamp(0.0, r);
            let (half, soft) = ((w / 2.0 - r + (r * r - over * over).max(0.0).sqrt()) * SCALE, MELTS * SCALE);
            let middle = (l + w / 2.0) * SCALE - self.span.0 as f32;
            let (a, b) = (middle - half, middle + half);
            for x in (0..wide.min((a + soft).max(0.0) as usize)).chain(((b - soft).max(0.0) as usize).min(wide)..wide) {
                let k = ((x as f32 + 0.5 - a).min(b - x as f32 - 0.5) / soft).clamp(0.0, 1.0);
                row[x] = mix_w(self.plain, row[x], (k * k * (3.0 - 2.0 * k) * 256.0) as u32);
            }
            self.full[j] = true;
        }
    }
    fn at(&self, x: i32, j: i32) -> Color {
        if self.full[j as usize] && (self.span.0..self.span.1).contains(&x) { self.px[j as usize * (self.span.1 - self.span.0) as usize + (x - self.span.0) as usize] } else { self.plain }
    }
    /// The same for a row of a cell, which begins at `x`.
    fn lay(&self, to: &mut [Color], x: i32, j: i32) {
        if !self.full[j as usize] {
            return fill_u32(to, self.plain);
        }
        let from = x - self.span.0;
        if from >= 0 && x + to.len() as i32 <= self.span.1 {
            let row = j as usize * (self.span.1 - self.span.0) as usize + from as usize;
            return to.copy_from_slice(&self.px[row..row + to.len()]);
        }
        to.iter_mut().enumerate().for_each(|(n, to)| *to = self.at(x + n as i32, j));
    }
}

#[cfg(test)]
mod tests;
