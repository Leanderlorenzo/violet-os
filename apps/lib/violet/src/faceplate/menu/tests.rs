use super::*;
use crate::{Rect, H, W};

const KEY: [f32; 4] = [16.0, 742.0, 44.0, 44.0];
const TONES: Tones = Tones { key: 0xFFD2_D2D2, card: 0xFFD2_D2D2, row: 0xFFFF_FFFF, ink: 0xFF0F_0F0F };
fn menu(words: &[&str]) -> (Menu, Typography) {
    let f = Typography::load();
    let rows = words.iter().enumerate().map(|(n, w)| { let r = Row::new(*w, n == 1); if n + 1 == words.len() { r.apart() } else { r } }).collect();
    (Menu::new(&f, rows, Shape::round([21.0, 747.0, 34.0, 34.0], 0), KEY, 737.0), f)
}
fn goes(m: &mut Menu, pictures: usize) {
    (0..pictures).for_each(|_| m.step(1.0 / 60.0));
}
const ON_KEY: (f32, f32) = (KEY[0] + 20.0, KEY[1] + 24.0);
/// A tap on its key opens it.
fn open(m: &mut Menu) {
    assert_eq!(m.touch(TOUCH_UP, ON_KEY.0, ON_KEY.1), Did::Nothing);
    goes(m, 60);
    assert!(m.far() == 1.0 && !m.moving());
}
fn drawn(m: &Menu, f: &Typography) -> Canvas {
    let mut c = Canvas::new(W, H);
    c.fill(c.bounds(), 0xFF00_00FF);
    m.draw(&mut c, f, 0, &TONES);
    c
}
/// What of the glass it and its key have: left, top, right and lower edge.
fn room(c: &Canvas) -> Option<Rect> {
    let all: Vec<(i32, i32)> = (0..H as i32).flat_map(|y| (0..W as i32).map(move |x| (x, y))).filter(|(x, y)| c.get(*x, *y) != 0xFF00_00FF).collect();
    let (x, y) = (all.iter().map(|p| p.0), all.iter().map(|p| p.1));
    Some(Rect::new(x.clone().min()?, y.clone().min()?, x.max()? + 1, y.max()? + 1))
}

/// The card's corner and the row's go about one centre, and there is as much between them on all sides; words begin further in than the row does; two groups are further apart than two rows. It is as wide as its longest word needs.
#[test]
fn what_lies_in_it_lies_even() {
    let (mut m, f) = menu(&["One", "Two", "Three"]);
    open(&mut m);
    let [left, top, wide, high] = m.card();
    assert_eq!((CORNER - ROW / 2.0, m.tops.clone(), high), (ROUND, vec![10.0, 58.0, 116.0], 174.0));
    assert!(left == BESIDE && (top + high - 737.0).abs() < 0.01 && wide == LEAST);
    let (long, _) = menu(&["One", "Two", "A word that is a good deal longer"]);
    assert!(long.card()[2] > wide + 60.0 && long.card()[2] < 360.0 - 2.0 * BESIDE);
    // the first row under a finger: ten from the card's three sides, and round its own corner the card is nowhere thinner than that
    m.touch(TOUCH_DOWN, 100.0, m.middle(0).1);
    m.light = None;
    let c = drawn(&m, &f);
    let row = ((left + ROUND) * 2.0, (top + ROUND) * 2.0);
    let at = |x: f32, y: f32| c.get(x as i32, y as i32);
    assert!(at(row.0 + 40.0, row.1 + 1.0) == TONES.row && at(row.0 + 40.0, row.1 - 2.0) == TONES.card && at(row.0 + 1.0, row.1 + 48.0) == TONES.row && at(row.0 - 2.0, row.1 + 48.0) == TONES.card);
    for turn in 1..9 {
        let (sin, cos) = (turn as f32 / 18.0 * std::f32::consts::PI).sin_cos();
        // (from their common centre outwards: where the row ends, and where the card does)
        let centre = (row.0 + ROW, row.1 + ROW);
        let ends = |tone: u32| (0..200).map(|r| r as f32 / 2.0).filter(|r| at(centre.0 - r * cos, centre.1 - r * sin) == tone).last().unwrap();
        let (inner, outer) = (ends(TONES.row), ends(TONES.card));
        assert!((outer - inner - 2.0 * ROUND).abs() < 5.0, "at {turn}: {inner} and {outer}");
    }
}

/// A finger on its key lights that and makes it larger, and as it lifts the menu opens. One that stays opens it after a moment, and need not lift; one that leaves the key before that meant something else.
#[test]
fn a_tap_opens_it_and_so_does_a_finger_that_stays() {
    let (mut m, f) = menu(&["One", "Two", "Three"]);
    goes(&mut m, 4);
    assert!(m.lit() > 0.9 && m.far() == 0.0);
    goes(&mut m, 4);
    let key = room(&drawn(&m, &f)).unwrap();
    assert!(key.width() > 72 && key.width() == key.height(), "it grows under the finger: {key:?}");
    let mut held = m;
    goes(&mut held, 4);
    assert!(held.far() > 0.0, "it has stayed for 0.18 s");
    let (mut m, _) = menu(&["One", "Two", "Three"]);
    goes(&mut m, 3);
    assert!(m.touch(TOUCH_UP, ON_KEY.0, ON_KEY.1) == Did::Nothing && !m.goes());
    goes(&mut m, 3);
    assert!(m.far() > 0.1);
    let (mut m, _) = menu(&["One", "Two", "Three"]);
    goes(&mut m, 3);
    assert!(m.touch(TOUCH_MOVE, 180.0, 740.0) == Did::Left && m.goes());
    goes(&mut m, 30);
    assert!(m.gone() && m.far() == 0.0);
}

/// Straight on from the key into the menu, and over its rows: one mark goes along, a little behind, and never stands on two. Let go on a row that is chosen, and the menu goes with the next picture.
#[test]
fn one_mark_goes_along_with_the_finger() {
    let (mut m, f) = menu(&["One", "Two", "Three"]);
    goes(&mut m, 13);
    // (it has only begun, and has the touch)
    let rows: Vec<(f32, f32)> = (0..3).map(|n| m.middle(n)).collect();
    m.touch(TOUCH_MOVE, ON_KEY.0, 737.0);
    m.touch(TOUCH_MOVE, rows[2].0, rows[2].1);
    assert_eq!((m.at(), m.mark()), (Some(2), (1.0, m.tops[2])), "it is there at once where the finger is");
    goes(&mut m, 60);
    for n in [1, 0, 1, 2] {
        let from = m.mark().1;
        m.touch(TOUCH_MOVE, rows[n].0, rows[n].1);
        let way: Vec<f32> = (0..12).map(|_| { goes(&mut m, 1); (m.mark().1 - from) / (m.tops[n] - from) }).collect();
        assert!(way[0] < 0.5 && way[3] > 0.8 && way.iter().all(|k| *k < 1.01) && way[11] == 1.0, "{way:?}");
    }
    m.light = None;
    let c = drawn(&m, &f);
    let lit: Vec<bool> = rows.iter().map(|r| c.get((r.0 * 2.0 + 20.0) as i32, (r.1 * 2.0) as i32) == TONES.row).collect();
    assert_eq!(lit, [false, false, true]);
    assert_eq!(m.touch(TOUCH_UP, rows[2].0, rows[2].1), Did::Chose(2));
    assert!(m.goes() && !m.has(TOUCH_DOWN, rows[0].0, rows[0].1), "and no other touch is its own");
    goes(&mut m, 1);
    assert!(m.far() < 1.0);
    goes(&mut m, 90);
    assert!(m.gone() && room(&drawn(&m, &f)).is_none());
}

/// Beyond the menu the mark goes out and the card clings to the finger; let go there nothing is chosen, and it stays open. A tap beside it closes it, as that finger lifts, wherever that is by then.
#[test]
fn let_go_outside_it_stays_open() {
    let (mut m, _) = menu(&["One", "Two", "Three"]);
    open(&mut m);
    let (x, y) = m.middle(0);
    m.touch(TOUCH_DOWN, x, y);
    m.touch(TOUCH_MOVE, x, 300.0);
    goes(&mut m, 40);
    let up = m.pour().body().at[1];
    assert!(m.at().is_none() && m.mark().0 < 0.02 && up < m.card()[1] - 10.0, "{up}");
    assert_eq!(m.touch(TOUCH_UP, x, 300.0), Did::Nothing);
    goes(&mut m, 100);
    assert!(!m.goes() && !m.moving() && m.pour().body().at == m.card());
    assert_eq!((m.touch(TOUCH_DOWN, 180.0, 200.0), m.touch(TOUCH_MOVE, x, y), m.at(), m.touch(TOUCH_UP, x, y)), (Did::Nothing, Did::Nothing, None, Did::Left));
    assert!(m.goes());
    // (between two groups there is nobody, and it stays)
    let (mut m, _) = menu(&["One", "Two", "Three"]);
    open(&mut m);
    let gap = m.card()[1] + 111.0;
    assert_eq!((m.touch(TOUCH_DOWN, x, gap), m.touch(TOUCH_UP, x, gap), m.goes()), (Did::Nothing, Did::Nothing, false));
}

/// It takes a touch in any picture: a tap beside it as it only comes sends it back, and one on its key as it goes brings it again.
#[test]
fn it_turns_round_in_any_picture() {
    let (mut m, _) = menu(&["One", "Two", "Three"]);
    m.touch(TOUCH_UP, ON_KEY.0, ON_KEY.1);
    goes(&mut m, 5);
    assert_eq!((m.touch(TOUCH_DOWN, 180.0, 200.0), m.touch(TOUCH_UP, 180.0, 200.0)), (Did::Nothing, Did::Left));
    goes(&mut m, 8);
    let far = m.far();
    assert!(m.goes() && (0.1..0.9).contains(&far) && m.has(TOUCH_DOWN, ON_KEY.0, ON_KEY.1));
    m.touch(TOUCH_DOWN, ON_KEY.0, ON_KEY.1);
    goes(&mut m, 2);
    assert_eq!(m.touch(TOUCH_UP, ON_KEY.0, ON_KEY.1), Did::Nothing);
    goes(&mut m, 60);
    assert!(m.far() == 1.0 && !m.goes());
}
