//! The soft edges (version 22, plain since version 26): what scrolls goes softly out of sight under what stands at the head and at the foot of a page. The page's own ground lies over it, a little at first and
//! more towards the glass: light on a light page, dark on a dark one.
//!
//! An application draws what scrolls over all of its page, to the glass at both ends, and then, before anything that stands still:
//!
//! ```ignore
//! let soft = edges::Page::new().head(88.0, off).foot(732.0, most - off).under(cv); // what stands at the head ends at 88, the highest thing at the foot begins at 732
//! // … what scrolls …
//! soft.lay(cv);
//! ```
//!
//! Who draws the whole of an edge each time may say only `edges::head(cv, 88.0, off)` and `edges::foot(cv, 732.0, most - off)` after what scrolls.
//!
//! **One share of the ground for a row, and nothing else.** What scrolls was out of focus there as well at first, as on the iPhone. The owner, 28 December, with it in the hand: "top edge universally on the complete OS always runs
//! into some glitches and flashes", and then: "instead of this top edge blur, which seems to run into issues, let's start with a progressive darker or progressive light gradient for the top, like iOS on iPhone does it, and make sure
//! it doesn't reach in too much". So a row needs no neighbour, no second picture of the page and no copy of one: it is drawn with what scrolls, into the same picture, and can be no picture late. A part is exactly the whole.
//!
//! **What is written goes, the light stays.** That is the iPhone's law, measured row by row (docs/design/os-store/v29.md, "The soft edge under the status bar"): small letters are gone 22 points under the first row that changes, broad
//! areas keep three quarters of their tone to the glass, and a plain one is not changed at all. It does that by blur; here it is done by tone. What lies near to the ground's tone is a tile, and keeps half of what makes it one
//! (`KEEPS`); what lies far from it is a letter or a picture, and goes. So there is no darkness that begins somewhere.
//!
//! **Its course** (`course`) is one even run, and has been since version 29: "refine the top edge darkness on the home screen, it reaches far in and looks weird with weird lines, clearly not smooth progressive right now, you can see it
//! starting and then ramping, not one smooth one". It was a table with straight pieces between its sixteen points, so its slope jumped at each of them (its bend was 0.0135 of the ground for a point squared where it is 0.0025 now), and
//! what lay between two of the 23 steps of a dark tile was rounded away. Now neither its slope nor its bend begins or ends anywhere, and `even` lays it down without a step. It is shorter as well: half of it is gone at 31 points instead
//! of 37, all but a tenth at 43 instead of 50. The figures of the time read on whatever passes: 5 to 1 at their foot on the worst page there can be. At the head it is never a wall ("too harsh and brutal", of one that hid all of it down to
//! a line); at the foot nothing is left beside the lower half of what stands there (a tenth of a white picture that stayed was a grey cloud behind the keys in the dark).
use super::{studio::GROUND, SCALE};
use crate::{Canvas, Color, Rect};

pub mod even;

/// Where the line with the time and the charge ends: the head of a page on which nothing else stands there.
pub const TIME: f32 = 36.0;
/// From the glass to here (points) the ground gets less, where only the time stands: from there on the page is itself. So far down the edge of such a page reaches.
const LONG: f32 = 54.0;
pub const TIME_LOW: f32 = LONG;
/// Under a head's keys, wherever they end, the page is itself so far below them, and the way is as long.
const AFTER: f32 = 13.0;
/// At the foot the page is itself down to so far before what stands there, and the way is as long: it ends 30 under the upper edge of that.
pub const BEFORE: f32 = 24.0;
/// So much of the ground there is at the glass, over the head, and so much of its own tone a tile has there yet. (At the foot there is all of the ground.)
const THERE: f32 = 0.94;
const KEEPS: f32 = 0.5;
/// The run stays a little longer where the time is, and is over a little sooner: its way to the power of this.
const LATER: f32 = 1.3;
/// It is all there once so much of the page has gone under it.
const APPEARS: f32 = 16.0;
/// What ends by itself (`head_ends`) goes through all of it in so many points.
const ENDS: f32 = 40.0;

/// What stands at the two ends of a page that scrolls.
#[derive(Clone, Copy, Default)]
pub struct Page {
    head: Option<[f32; 2]>,
    /// All of the head's course lies before its bar, and what is over that is not touched (`head_ends`).
    ends: bool,
    foot: Option<[f32; 3]>,
    /// By the foot's bar all of what scrolls is out of sight, over so many points before it (`foot_ends`).
    gone: Option<f32>,
    ground: Option<Color>,
}

/// The edge at the head of a page on the system's ground: what stands there ends at `bar` (points from the top), and the page is scrolled by `off`.
pub fn head(cv: &mut Canvas, bar: f32, off: f32) {
    Page::new().head(bar, off).over(cv);
}
/// The edge at its foot: the highest thing that stands there begins at `bar`, and so much of the page (`left`) is still below what is seen.
pub fn foot(cv: &mut Canvas, bar: f32, left: f32) {
    Page::new().foot(bar, left).over(cv);
}
/// The same on another ground (her pages are black).
pub fn head_on(cv: &mut Canvas, bar: f32, off: f32, ground: Color) {
    Page::new().head(bar, off).on(ground).over(cv);
}
pub fn foot_on(cv: &mut Canvas, bar: f32, left: f32, ground: Color) {
    Page::new().foot(bar, left).on(ground).over(cv);
}

/// How much of the ground is left at `t` of the way from where it is whole (0) to where the page is itself (1): a run whose slope and whose bend are nothing at both ends.
pub fn course(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0).powf(LATER);
    1.0 - t * t * t * (10.0 - 15.0 * t + 6.0 * t * t)
}
/// The ground over the rows from `from` (none) to `to` (all of it, or so much of all as `there` says), and no further: for a view that ends there.
pub fn between(cv: &mut Canvas, from: f32, to: f32, there: f32) {
    Page { foot: Some([to, to, there]), gone: Some(to - from), ..Page::default() }.over(cv);
}

/// How much of an edge there is when so much of the page has gone under it.
pub fn there(gone: f32) -> f32 {
    super::spring::smoothstep(0.0, APPEARS, gone)
}

impl Page {
    pub fn new() -> Self {
        Self::default()
    }
    /// What stands at the head ends at `bar`; the page is scrolled by `off`.
    pub fn head(mut self, bar: f32, off: f32) -> Self {
        (self.head, self.ends) = (Some([bar, there(off)]), false);
        self
    }
    /// The same for a place in the middle of a page, where something stands over what scrolls but does not hide it (Violet's ring, over what is said): by `bar` all of it is out of sight. It
    /// is the same course over `ENDS` points before that; what is over `bar` is left alone, and nothing that scrolls may be drawn there.
    pub fn head_ends(mut self, bar: f32, off: f32) -> Self {
        (self.head, self.ends) = (Some([bar, there(off)]), true);
        self
    }
    /// The highest thing at the foot begins at `bar`; so much of the page is still below what is seen.
    pub fn foot(self, bar: f32, left: f32) -> Self {
        self.foot_to(bar, f32::MAX, left)
    }
    /// The same where the glass ends at `low` for the page: something stands there from side to side (a keyboard).
    pub fn foot_to(mut self, bar: f32, low: f32, left: f32) -> Self {
        self.foot = Some([bar, low, there(left)]);
        self
    }
    /// The same where something stands that has to be told from every page by what is beside it: by `bar` what scrolls is out of sight, all of it, over `long` points before that, and from there to `low` there is only the ground.
    pub fn foot_ends(mut self, bar: f32, low: f32, long: f32) -> Self {
        (self.foot, self.gone) = (Some([bar, low, 1.0]), Some(long));
        self
    }
    /// The same, and so much of it (0 to 1), whatever is still below.
    pub fn foot_there(mut self, bar: f32, there: f32) -> Self {
        self.foot = Some([bar, f32::MAX, there]);
        self
    }
    pub fn on(mut self, ground: Color) -> Self {
        self.ground = Some(ground);
        self
    }

    /// The two edges on a canvas so many pixels wide and high, none where there is none now.
    fn bands(&self, w: usize, h: usize) -> [Option<Band>; 2] {
        let high = h as f32 / SCALE;
        // `whole`: there is as much of the ground there as there is at all; `clear`: none; `glass`: where the page ends
        let band = |whole: f32, clear: f32, glass: f32, there: f32, tiles: f32| {
            let (a, b) = (clear.min(glass).max(0.0), clear.max(glass).min(high));
            (there > 0.0 && b > a).then(|| Band { whole: whole * SCALE, clear: clear * SCALE, there, tiles: tiles * there, on: Rect::new(0, (a * SCALE).floor() as i32, w as i32, (b * SCALE).ceil() as i32) })
        };
        let head = self.head.and_then(|[bar, there]| {
            if self.ends {
                // (where it ends by itself nothing at all is left)
                return band(bar, bar + ENDS, bar, there, 1.0);
            }
            let clear = LONG.max(bar + AFTER);
            band(clear - LONG, clear, 0.0, there * THERE, (1.0 - KEEPS) / THERE)
        });
        let foot = self.foot.and_then(|[bar, low, there]| {
            if let Some(long) = self.gone {
                return band(bar, bar - long, low.min(high), there, 1.0);
            }
            let clear = bar - BEFORE;
            band(clear + LONG, clear, low.min(high), there, 1.0)
        });
        [head, foot]
    }

    /// The rows between its two edges (points), in which what scrolls is as it is.
    pub fn clear(&self) -> (f32, f32) {
        let [head, foot] = self.bands(crate::W, crate::H).map(|b| b.map(|b| b.on));
        (head.map_or(0.0, |r| r.y1 as f32 / SCALE), foot.map_or(crate::H as f32 / SCALE, |r| r.y0 as f32 / SCALE))
    }

    /// Before what scrolls is drawn: what the canvas is clipped to now is what `lay` goes over.
    pub fn under(self, cv: &mut Canvas) -> Soft {
        Soft { page: self, clip: cv.clip() }
    }
    /// Over what scrolls, within what the canvas is clipped to.
    pub fn over(self, cv: &mut Canvas) {
        let (clip, ground) = (cv.clip(), self.ground.unwrap_or_else(|| cv.toned(GROUND)));
        for band in self.bands(cv.w, cv.h).iter().flatten() {
            let part = clip.intersect(band.on);
            if part.is_empty() {
                continue;
            }
            for y in part.y0..part.y1 {
                let at = y as usize * cv.w;
                let [all, tiles] = band.ground(y);
                even::lay_soft(&mut cv.px[at + part.x0 as usize..at + part.x1 as usize], ground, all, tiles, (part.x0 as usize, y as usize));
            }
        }
    }
}

/// `page` where there is an edge at all: for an application that has other looks as well.
pub fn when(on: bool, page: Page, cv: &mut Canvas) -> Option<Soft> {
    on.then(|| page.under(cv))
}

/// The edges of a page whose scrolling part is being drawn.
#[must_use = "once what scrolls is drawn, `lay` it"]
pub struct Soft {
    page: Page,
    clip: Rect,
}
impl Soft {
    pub fn lay(self, cv: &mut Canvas) {
        cv.set_clip(self.clip);
        self.page.over(cv);
    }
}

/// One edge: from where to where the ground gets less (device pixels), how much of it there is at the most, over all and over a tile, and what it lies on.
struct Band {
    whole: f32,
    clear: f32,
    there: f32,
    tiles: f32,
    on: Rect,
}
impl Band {
    /// How much of row `y` is the ground, of all that passes there and of a tile (of `even::ALL`).
    fn ground(&self, y: i32) -> [u32; 2] {
        let t = (y as f32 + 0.5 - self.whole) / (self.clear - self.whole);
        [self.there, self.tiles].map(|there| (course(t) * there * even::ALL as f32).round() as u32)
    }
}

#[cfg(test)]
mod tests;
