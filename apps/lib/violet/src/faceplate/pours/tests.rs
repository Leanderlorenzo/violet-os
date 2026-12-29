use super::*;
use crate::faceplate::look;

mod law;

const GREY: Color = 0xFFE3_E3E3;
const PAGE: Color = 0xFFD0_D0D0;
const INK: Color = 0xFF0F_0F0F;
fn key() -> Shape {
    Shape::round([305.0, 747.0, 34.0, 34.0], GREY)
}
/// A menu over it, a wide low card, and a tall one at the other side.
fn cards() -> [Shape; 3] {
    [[124.0, 505.0, 226.0, 232.0], [10.0, 600.0, 340.0, 120.0], [120.0, 200.0, 180.0, 460.0]].map(|at| Shape { at, corner: 34.0, tone: GREY })
}
/// What is written: a dark bar at each end and one in the middle, so that one can say where it is and how large.
fn bars(p: &Pour) -> impl Fn(&mut Canvas, i32, i32) + '_ {
    let [l, t, w, h] = p.card.at.map(|v| (v * SCALE) as i32);
    move |cv, dx, dy| {
        for (x, y, bw, bh) in [(40, 40, 40, 12), (w - 80, h - 52, 40, 12), (w / 2 - 30, h / 2 - 6, 60, 12)] {
            cv.fill(Rect::new(l + x + dx, t + y + dy, l + x + bw + dx, t + y + bh + dy), INK);
        }
    }
}
fn picture(p: &Pour) -> Canvas {
    let mut cv = Canvas::new(crate::W, crate::H);
    cv.fill(cv.bounds(), PAGE);
    p.draw(&mut cv, [0, 0], 1, bars(p));
    cv
}
fn goes(p: &mut Pour, n: usize) {
    (0..n).for_each(|_| { p.step(1.0 / 60.0); });
}

/// Half of it is there after five pictures and all of it after twelve; it passes that by three in a hundred, once, and nothing comes after that. It goes back slower, and what is written on it is gone long before. In the end there is the one
/// or the other: the card alone, or the key as it was.
#[test]
fn it_comes_and_goes_in_its_time() {
    let _look = look::hold_worn();
    let mut p = Pour::new(key(), cards()[0]);
    assert!(p.gone() && !p.moving());
    p.opens();
    let (mut way, mut seen) = (Vec::new(), Vec::new());
    while p.moving() { goes(&mut p, 1); way.push(p.way.value); seen.push(p.clear().0); assert!(way.len() < 60); }
    let first = |v: &[f32], much: f32| v.iter().position(|k| *k >= much).unwrap() + 1;
    let most = way.iter().cloned().fold(0.0, f32::max);
    assert!((4..=6).contains(&first(&way, 0.5)) && (11..=13).contains(&first(&way, 0.995)) && (7..=9).contains(&first(&seen, 0.75)), "{way:?} {seen:?}");
    assert!((1.02..1.035).contains(&most), "{most}");
    let top = way.iter().position(|k| *k == most).unwrap();
    assert!(way[..=top].windows(2).all(|w| w[1] > w[0]) && way[top..].iter().all(|k| *k > 0.997), "no second swing");
    assert!(p.stands() && p.body() == Shape { tone: GREY, ..cards()[0] } && p.clear() == (1.0, 0.0), "{:?}", p.body());
    p.closes();
    let (mut way, mut seen) = (Vec::new(), Vec::new());
    while p.moving() { goes(&mut p, 1); way.push(p.way.value); seen.push(p.clear().0); assert!(way.len() < 75); }
    let small = way.iter().position(|k| *k <= 0.05).unwrap() + 1;
    let empty = seen.iter().position(|k| *k <= 0.08).unwrap() + 1;
    assert!((15..=18).contains(&small) && (5..=8).contains(&empty) && way.iter().all(|k| *k > -0.02), "{small} {empty}");
    assert!(p.gone() && p.key_size() == 1.0 && p.key_now().at == key().at);
}

/// Turned round anywhere and as often as one likes: from each picture to the next every side goes on about as far as it went before, for what moves keeps its speed.
#[test]
fn it_can_be_turned_round_in_any_picture() {
    let _look = look::hold_worn();
    for card in cards() {
        for at in 1..26 {
            let mut p = Pour::new(key(), card);
            p.opens();
            let mut sides = Vec::new();
            for n in 0..110 {
                if n == at || n == at + 7 { p.closes() } else if n == at + 4 { p.opens() }
                goes(&mut p, 1);
                let (b, k) = (p.body(), p.key_now().at);
                sides.push([b.at[0], b.at[1], b.at[0] + b.at[2], b.at[1] + b.at[3], b.corner, k[0], k[1], k[2]]);
            }
            for w in sides.windows(3) {
                for k in 0..8 {
                    let turn = (w[2][k] - 2.0 * w[1][k] + w[0][k]).abs();
                    assert!(turn < 0.075 * card.at[2].max(card.at[3]) + 5.0, "{card:?} turned at {at}: side {k} {} {} {}", w[0][k], w[1][k], w[2][k]);
                }
            }
            assert!(p.gone(), "{at}");
        }
    }
}

/// It is one body: what is written on it begins at its upper left corner and is as large as that is, in every picture of its way.
#[test]
fn what_is_written_goes_with_the_body() {
    let _look = look::hold_worn();
    for card in cards() {
        let mut p = Pour::new(key(), card);
        p.opens();
        // (the middle bar, as far from the corner as it stands in the card)
        let own = [card.at[2] / 2.0, card.at[3] / 2.0];
        for n in 0..34 {
            if n == 26 { p.closes(); }
            goes(&mut p, 1);
            let ((seen, _), body, size) = (p.clear(), p.body(), p.size());
            let want = [body.at[0] + own[0] * size, body.at[1] + own[1] * size];
            if seen < 0.3 || size < 0.4 || want[1] + 8.0 > body.at[1] + body.at[3] { continue; }
            let cv = picture(&p);
            let (mut all, mut x, mut y) = (0.0f64, 0.0f64, 0.0f64);
            let plain = f64::from(GREY & 255);
            for j in ((want[1] - 14.0 * size - 6.0) * SCALE) as i32..((want[1] + 14.0 * size + 6.0) * SCALE) as i32 {
                for i in ((want[0] - 30.0) * SCALE) as i32..((want[0] + 30.0) * SCALE) as i32 {
                    let dark = plain - f64::from(cv.get(i, j) & 255);
                    if dark > 2.0 && body.away((i as f32 + 0.5) / SCALE, (j as f32 + 0.5) / SCALE) < -2.0 { (all, x, y) = (all + dark, x + dark * (f64::from(i) + 0.5), y + dark * (f64::from(j) + 0.5)); }
                }
            }
            let off = [x / all / 2.0 - f64::from(want[0]), y / all / 2.0 - f64::from(want[1])];
            assert!(all > 0.0 && off.iter().all(|v| v.abs() < 1.3), "{card:?} picture {n}: {off:?}");
        }
    }
}

/// No picture between two states that is neither: the last one of its way is the card as it is drawn by itself, and where it was there is nothing once it has gone.
#[test]
fn nothing_of_it_jumps() {
    let _look = look::hold_worn();
    for card in cards() {
        let mut p = Pour::new(key(), card);
        p.opens();
        let mut before = None;
        while p.moving() { before = Some(picture(&p)); goes(&mut p, 1); }
        assert!(p.stands());
        let mut by_itself = Canvas::new(crate::W, crate::H);
        by_itself.fill(by_itself.bounds(), PAGE);
        by_itself.soft_rect(Rect::new((card.at[0] * 2.0) as i32, (card.at[1] * 2.0) as i32, ((card.at[0] + card.at[2]) * 2.0) as i32, ((card.at[1] + card.at[3]) * 2.0) as i32), card.corner * SCALE, GREY);
        bars(&p)(&mut by_itself, 0, 0);
        let rests = picture(&p);
        let far = |a: &Canvas, b: &Canvas| a.px.iter().zip(&b.px).map(|(a, b)| (a & 255).abs_diff(b & 255)).max().unwrap();
        // (its corners are those of every other card but for a breath; and in the picture before it was that card to a part of a pixel)
        assert!(far(&rests, &by_itself) <= 6, "{card:?}: {}", far(&rests, &by_itself));
        let last = far(&before.unwrap(), &rests);
        assert!(last <= 40, "{card:?}: {last} in the last step");
        p.closes();
        goes(&mut p, 90);
        assert!(p.gone() && picture(&p).px.iter().all(|c| *c == PAGE));
    }
}

/// As the card comes there is a key as long as it looks out, and as it goes one drop hangs on the other for a moment: a soft joint, not a neck somebody draws. Never is one of the two larger for lying in the other.
#[test]
fn the_two_are_softly_joined_and_never_blown_up() {
    let _look = look::hold_worn();
    let mut p = Pour::new(key(), cards()[0]);
    let joined = |p: &Pour| { let cv = picture(p); let ([a, b], [c, d]) = (p.key_now().middle(), p.body().middle()); (0..=200).all(|n| { let k = n as f32 / 200.0; cv.get(((a + (c - a) * k) * 2.0) as i32, ((b + (d - b) * k) * 2.0) as i32) != PAGE }) };
    for open in [true, false] {
        if open { p.opens() } else { p.closes() }
        let (mut apart, mut bridged) = (0, 0);
        for n in 0..40 {
            goes(&mut p, 1);
            let (body, k) = (p.body(), p.key_now());
            let away = body.away(k.middle()[0], k.middle()[1]) - k.at[2] / 2.0;
            if away > 0.4 && body.at[2] > 8.0 { apart += 1; bridged += usize::from(joined(&p)); }
            // (what is drawn is the two and what joins them: never farther out than either by more than a joint is soft)
            let cv = picture(&p);
            let r = p.reaches();
            let out = (0..crate::H as i32).step_by(3).flat_map(|y| (0..crate::W as i32).step_by(3).map(move |x| (x, y))).filter(|(x, y)| cv.get(*x, *y) != PAGE).map(|(x, y)| { let (x, y) = (x as f32 / 2.0, y as f32 / 2.0); assert!(x >= r[0] && y >= r[1] && x <= r[2] && y <= r[3], "picture {n}: {x} {y} is not in {r:?}"); body.away(x, y).min(k.away(x, y)) }).fold(f32::MIN, f32::max);
            assert!(out < 5.5, "open {open} picture {n}: {out} beyond both");
        }
        println!("open {open}: {apart} pictures apart, {bridged} of them joined");
    }
}

/// As it goes the key is thrown past its place once, away from the card, and comes home; and it is lit and grows under a finger before anything opens.
#[test]
fn the_key_takes_the_drop_and_answers_a_finger() {
    let _look = look::hold_worn();
    let mut p = Pour::new(key(), cards()[0]);
    p.presses(true);
    goes(&mut p, 4);
    assert!(p.lit() > 0.9 && p.way.value == 0.0 && !p.gone());
    goes(&mut p, 20);
    let grown = p.key_now().at[2];
    assert!((grown - 34.0 - GROWS).abs() < 0.2, "{grown}");
    p.opens();
    p.presses(false);
    goes(&mut p, 50);
    assert!(p.stands());
    p.closes();
    let place = key().middle()[1];
    let far: Vec<f32> = (0..60).map(|_| { goes(&mut p, 1); p.key_now().middle()[1] - place }).collect();
    let most = far.iter().cloned().fold(0.0, f32::max);
    let at = far.iter().position(|v| *v == most).unwrap();
    assert!((5.0..16.0).contains(&most) && far[at..].iter().all(|v| *v > -0.6), "{far:?}");
}

/// A finger that pulls beyond the open card takes it along a little and makes it longer, never larger; let go it comes home and rests.
#[test]
fn it_clings_to_a_finger_beyond_it() {
    let _look = look::hold_worn();
    let mut p = Pour::new(key(), cards()[0]);
    p.opens();
    goes(&mut p, 60);
    let was = p.body();
    p.pulls(Some([0.0, -200.0]));
    goes(&mut p, 30);
    let b = p.body();
    let area = |s: &Shape| s.at[2] * s.at[3];
    assert!((b.middle()[1] - was.middle()[1] + 19.0).abs() < 0.3 && b.at[3] > was.at[3] * 1.03 && b.at[2] < was.at[2] * 0.97 && (area(&b) / area(&was) - 1.0).abs() < 0.002, "{b:?}");
    p.pulls(None);
    let mut past = 0.0f32;
    for _ in 0..100 { goes(&mut p, 1); past = past.max(p.body().middle()[1] - was.middle()[1]); }
    assert!(p.stands() && p.body() == was && (0.5..5.0).contains(&past), "{past}");
}

/// Each keeps its own tone, and where they join the one runs into the other.
#[test]
fn the_key_keeps_its_own_tone() {
    let _look = look::hold_worn();
    let mut p = Pour::new(Shape { tone: 0xFF00_0000, ..key() }, cards()[0]);
    p.opens();
    for n in 0..30 {
        goes(&mut p, 1);
        let (cv, k, b) = (picture(&p), p.key_now(), p.body());
        let [x, y] = k.middle();
        assert!(b.away(x, y) < k.at[2] / 2.0 || cv.get((x * 2.0) as i32, (y * 2.0) as i32) & 255 < 40, "{n}");
        let [x, y] = b.middle();
        assert!(k.away(x, y) < 12.0 || (cv.get((x * 2.0) as i32 + 60, (y * 2.0) as i32 + 30) & 255).abs_diff(b.tone & 255) < 30 || b.at[2] < 80.0, "{n}");
    }
}

/// What the dearest picture of it costs here: `cargo test --release -p violet how_long_a_pour_takes -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn how_long_a_pour_takes() {
    let mut p = Pour::new(key(), cards()[0]);
    p.opens();
    let mut cv = Canvas::new(crate::W, crate::H);
    let mut all = Vec::new();
    while p.moving() {
        p.step(1.0 / 60.0);
        let best = (0..5).map(|_| { let at = std::time::Instant::now(); p.draw(&mut cv, [0, 0], 1, bars(&p)); at.elapsed().as_secs_f64() * 1000.0 }).fold(f64::MAX, f64::min);
        all.push(best);
    }
    let at = std::time::Instant::now();
    p.put(0.9);
    p.draw(&mut cv, [0, 0], 2, bars(&p));
    println!("dearest {:.2} ms, all {:?}; the first with its writing {:.2}", all.iter().cloned().fold(0.0, f64::max), all.iter().map(|m| (m * 100.0).round() / 100.0).collect::<Vec<_>>(), at.elapsed().as_secs_f64() * 1000.0);
}
