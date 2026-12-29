//! Where things stand on the glass (points), and how they move.
//!
//! One picture and one row under it: the live picture, a picture that was taken and what is said about it stand in the very same
//! place, and the shutter stands under all of them. So nothing of the page changes but what one looks at.
use crate::body::Place;
use violet::faceplate::{spring::spring, tokens::device::HANDSET, tokens::Spring, SCALE};
use violet::Color;

pub const W: f32 = HANDSET.width;
pub const H: f32 = HANDSET.height;
/// The picture: from side to side, three by four, under the line of the time.
pub const TOP: f32 = 52.0;
pub const HIGH: f32 = W / 3.0 * 4.0;
pub const FOOT: f32 = TOP + HIGH;
pub const CORNER: f32 = 26.0;
/// The live picture in pixels.
pub const LIVE: (usize, usize) = ((W * SCALE) as usize, (HIGH * SCALE) as usize);

/// Between the picture and the row of the shutter: the line one pulls up, what it holds, and what is said.
pub const GAP_Y: f32 = FOOT + 49.0;
pub const LINE: (f32, f32) = (26.0, 3.5);
pub const TRAY: (f32, f32) = (208.0, 44.0);

/// The shutter: its ring and what is in it. A finger that comes down anywhere about it means it: it is found without looking.
pub const ROW_Y: f32 = 668.0;
pub const RING: f32 = 38.0;
pub const RING_LINE: f32 = 4.0;
pub const DISC: f32 = 31.0;
pub const MEANT: f32 = 92.0;
/// The key at its left and the one at its right: 54 across, and the picture in the left one.
pub const SIDE: f32 = 54.0;
pub const LEFT: f32 = 60.0;
pub const RIGHT: f32 = W - LEFT;
pub const KEY_CORNER: f32 = 17.0;

/// How near it is, on the picture's foot.
pub const NEAR_Y: f32 = FOOT - 32.0;
pub const NEAR: (f32, f32) = (52.0, 36.0);
pub const NEAREST: f32 = 4.0;

/// All pictures: three across, 8 in from the glass.
pub const ACROSS: usize = 3;
pub const TILE_GAP: f32 = 4.0;
pub const TILE: f32 = (W - 16.0 - 2.0 * TILE_GAP) / 3.0;
pub const TILE_CORNER: f32 = 12.0;
/// Between two pictures that follow each other.
pub const BESIDE: f32 = 16.0;

pub const BLACK: Color = 0xff00_0000;
pub const KEY: Color = 0xff17_1717;
pub const KEY_DOWN: Color = 0xff2b_2b2b;
pub const WHITE: Color = 0xffff_ffff;
pub const SECOND: Color = 0xff9a_9a9a;
pub const QUIET: Color = 0xff3a_3a3a;

/// A picture that goes to its corner, comes out of it, or to its tile: one body, one spring, never past its place.
pub const BODY: Spring = spring(0.40, 1.0);
/// The live picture gets out of focus and clear again.
pub const VEIL: Spring = spring(0.26, 1.0);
/// What appears and goes where it stands.
pub const SEEN: Spring = spring(0.22, 1.0);
/// From one picture to the next, and a picture that is let go of.
pub const SLIDE: Spring = spring(0.34, 1.0);
/// Nearer by a touch.
pub const ZOOM: Spring = spring(0.32, 1.0);
/// The sign that turns the camera round turns once itself.
pub const ROUND: Spring = spring(0.46, 0.86);

fn px(v: [f32; 4]) -> [f32; 4] {
    v.map(|v| v * SCALE)
}
/// The picture's own place.
pub fn picture() -> Place {
    Place::new(px([0.0, TOP, W, HIGH]), CORNER * SCALE)
}
/// Where a picture of this size stands on it: all of it seen, in the middle.
pub fn whole((w, h): (usize, usize)) -> Place {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    // (a sensor is a hair wider than three by four: that is cut rather than leaves a line)
    let by = (W / w).min(HIGH / h);
    let (mut wide, mut high) = (w * by, h * by);
    if W - wide < 4.0 && HIGH - high < 4.0 {
        (wide, high) = (W, HIGH);
    }
    Place::new(px([(W - wide) / 2.0, TOP + (HIGH - high) / 2.0, wide, high]), CORNER * SCALE)
}
/// The last picture's corner, and the key at the other side.
pub fn left_key() -> Place {
    Place::new(px([LEFT - SIDE / 2.0, ROW_Y - SIDE / 2.0, SIDE, SIDE]), KEY_CORNER * SCALE)
}
pub fn right_key() -> Place {
    Place::new(px([RIGHT - SIDE / 2.0, ROW_Y - SIDE / 2.0, SIDE, SIDE]), KEY_CORNER * SCALE)
}
/// Inside of that: where a picture is that was thrown into it.
pub fn in_the_can() -> Place {
    Place::new(px([RIGHT - 9.0, ROW_Y - 9.0, 18.0, 18.0]), 6.0 * SCALE)
}
/// Picture `i` among all of them, `scrolled` so far.
pub fn tile(i: usize, scrolled: f32) -> Place {
    let step = TILE + TILE_GAP;
    let (x, y) = (8.0 + (i % ACROSS) as f32 * step, TOP + (i / ACROSS) as f32 * step - scrolled);
    Place::new(px([x, y, TILE, TILE]).map(f32::round), TILE_CORNER * SCALE)
}
/// How high all of `n` pictures are, with the row of the shutter under them.
pub fn roll_height(n: usize) -> f32 {
    TOP + n.div_ceil(ACROSS) as f32 * (TILE + TILE_GAP) + H - ROW_Y + RING + 20.0
}
