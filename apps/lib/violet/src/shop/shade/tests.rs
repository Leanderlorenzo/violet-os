use super::*;
use crate::Rect;

const CARD: [f32; 4] = [12.0, 508.0, 336.0, 280.0];
const LIES: Lies = Lies { down: 6.0, soft: 20.0, much: 0.10 };

fn white() -> Canvas {
    let mut cv = Canvas::new(crate::W, crate::H);
    cv.px.fill(0xFFFF_FFFF);
    cv
}

/// It is soft everywhere: no pixel round the card differs from its neighbour by more than a step, there is more of it under the card than over it, and twenty points further there is nothing.
#[test]
fn it_is_soft_and_ends() {
    let mut cv = white();
    under(&mut cv, CARD, 35.0, LIES, 1.0);
    let at = |x: i32, y: i32| 255 - (cv.get(x, y) & 255) as i32;
    let (top, foot) = (at(360, 1014), at(360, 1577));
    assert!((3..=9).contains(&top) && (14..=22).contains(&foot), "{top} over it, {foot} under it");
    assert!((0..720).all(|x| at(x, 1016 - 32) == 0), "nothing further up");
    // (what is under the card itself is not touched, but in its corners)
    assert!((1017..1575).step_by(9).all(|y| at(360, y) == 0));
    let inside = |x: i32, y: i32| Rect::new(24, 1016, 696, 1576).contains(x, y);
    for y in 960..1599 {
        for x in 0..719 {
            if !inside(x, y) && !inside(x + 1, y) {
                assert!((at(x, y) - at(x + 1, y)).abs() <= 2, "{x} {y}");
            }
            if !inside(x, y) && !inside(x, y + 1) {
                assert!((at(x, y) - at(x, y + 1)).abs() <= 2, "{x} {y}");
            }
        }
    }
    // (left and right are the same)
    assert!((960..1600).all(|y| (0..30).all(|x| at(x, y) == at(719 - x, y))));
}

/// A part of it is what the whole is there, and nothing beside that is touched.
#[test]
fn a_part_is_the_whole_there() {
    let mut whole = white();
    under(&mut whole, CARD, 35.0, LIES, 0.6);
    for part in [Rect::new(3, 990, 61, 1100), Rect::new(300, 1500, 720, 1600), Rect::new(0, 0, 720, 1003)] {
        let mut cv = white();
        cv.set_clip(part);
        under(&mut cv, CARD, 35.0, LIES, 0.6);
        assert!((0..1600).all(|y| (0..720).all(|x| cv.get(x, y) == if part.contains(x, y) { whole.get(x, y) } else { 0xFFFF_FFFF })), "{part:?}");
    }
}
