//! Violet of glass, clear and with the page out of focus behind it (glaze.rs), as the phone puts it together: the page is seen through it by what the runtime itself does with a frame (whole.rs, runtime/open/pane.rs).
use super::*;
use crate::lit::of;

const LOOKS: [&str; 2] = ["glass", "mist"];

/// The runtime's answer to `top ground X Y R` (runtime/open/topedge.rs `top_grounds`).
pub(super) fn behind(p: &mut Phone, dt: f32) {
    let ((x, y), page) = (p.e.thumb.ring_at(), &p.whole.as_ref().unwrap().page);
    let light = std::array::from_fn(|i| {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        [10.5f32, 14.0, 17.5].iter().map(|r| {
            let (x, y) = (((x + r * c) * SCALE) as usize, (((y + r * s) * SCALE) as usize).min(1599));
            let c = page[y * 720 + x];
            ((c >> 16 & 255) * 3 + (c >> 8 & 255) * 6 + (c & 255)) as f32 / 30.0
        }).sum()
    });
    p.e.thumb.behind(light, dt);
}
pub(super) fn begins(name: &str, night: bool, page: &[Color]) -> Phone {
    let mut p = Phone::new();
    p.e.at_thumb = true;
    p.e.thumb.lights(of(name), page_of(night));
    p.news("front /apps/home");
    p.news("foot 1");
    p.on_glass(page);
    behind(&mut p, 0.1);
    p.run(3.0);
    p
}
/// Home, so far drawn up: the page draws all of itself.
fn scrolls(p: &mut Phone, long: &[Color], by: usize) {
    p.whole.as_mut().unwrap().drew(Rect::new(0, 0, 720, 1600), |px| px.copy_from_slice(&long[by * 720..(by + 1600) * 720]));
}
/// A page on which one sees from where a pixel comes: its red says how far from the left it is, its green and blue how far down.
fn places(rows: usize) -> Vec<Color> {
    (0..rows * 720).map(|i| { let (x, y) = (i % 720, i / 720); 0xFF00_0000 | ((x * 2 % 256) as u32) << 16 | ((y % 256) as u32) << 8 | (x / 128 * 32 + y / 256 % 8) as u32 }).collect()
}
fn page_of_grey(v: u32, rows: usize) -> Vec<Color> {
    vec![0xFF00_0000 | v * 0x1_0101; rows * 720]
}

/// The glass is where the black is that it turns into: worked out in one place for the light on it (`Figure::inside`), in one for the page behind it (pane.rs) and in one for the black (`liquid`), and they are one line.
#[test]
fn the_glass_has_the_outline_of_the_black_it_turns_into() {
    let _look = worn();
    for name in LOOKS {
        let mut p = begins(name, false, &page_of_grey(0xF0, 1600));
        p.event(TOUCH_DOWN, 180.0, 762.0, 0);
        let mut seen = 0;
        for _ in 0..40 {
            let Some(figure) = p.e.thumb.figure() else { break };
            let (black, words) = (p.e.thumb.liquid(), figure.words());
            let pane = crate::pane::Pane::read(|k| words[k]).unwrap();
            let [l, t, r, b] = pane.bounds();
            for (x, y) in (t..b).step_by(5).flat_map(|y| (l..r).step_by(7).map(move |x| (x, y))) {
                let (px, py) = ((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE);
                let (a, b) = (figure.inside(px - 180.0, py), -black.at(px, py));
                assert!((a - b).abs() < 0.06 || a.min(b) > 3.0, "{name}: {a} and {b} in at {px}, {py}");
            }
            // (and there is nothing of it beside what the system is told)
            let all = crate::Rect::new(0, 1080, 720, 1600);
            let own = (all.y0..all.y1).flat_map(|y| (0..720).map(move |x| (x, y))).filter(|(x, y)| p.out[(y * 720 + x) as usize] != 0);
            assert!(own.into_iter().all(|(x, y)| (l as i32..r as i32).contains(&x) && (t as i32..b as i32).contains(&y)), "{name}");
            seen += 1;
            p.frame();
        }
        assert!((5..14).contains(&seen), "{name}: it is black after {seen} pictures");
    }
}

/// One sees the page through it: as it is in its middle, and at its side what lies further in. It goes with the page to the pixel as that is drawn up, and with every part of itself that the page draws: at any time what is on the glass is what it would be if all of it were put together anew.
#[test]
fn the_page_is_seen_through_it_and_goes_with_a_finger() {
    let _look = worn();
    let long = places(4000);
    for name in LOOKS {
        for night in [false, true] {
            let mut p = begins(name, night, &long[..1600 * 720]);
            let whole = |p: &mut Phone, what: &str| { let left = p.whole.as_mut().unwrap().left_over(); assert!(left.is_empty(), "{name}, {night}, {what}: {} rows are another picture, from {:?}", left.len(), left.first()) };
            whole(&mut p, "at rest");
            if name == "glass" {
                // (between her ring and its side, and right at that)
                let at = |p: &Phone, x: usize, y: usize| { let c = p.whole.as_ref().unwrap().screen[y * 720 + x]; [c >> 16 & 255, c >> 8 & 255].map(|v| v as f32) };
                let (milk, y) = (if night { 0.055 } else { 0.10 }, 1550);
                let page = |v: f32| v + (255.0 - v) * milk;
                let mid = at(&p, 360, y);
                assert!((mid[0] - page((720 % 256) as f32)).abs() < 9.0 && (mid[1] - page((y % 256) as f32)).abs() < 9.0, "in its middle the page is as it is: {mid:?}");
                let figure = p.e.thumb.figure().unwrap();
                let side = (1..60).find(|x| figure.inside(-(*x as f32) / SCALE, y as f32 / SCALE) < 1.6).unwrap();
                let from = at(&p, 360 - side, y)[0] / (1.0 - 0.07) - ((360 - side) * 2 % 256) as f32;
                assert!((8.0..60.0).contains(&from.rem_euclid(256.0)), "at its side one looks further in: {from}");
            }
            // ---- drawn up, now fast, now slowly, while her ring goes round
            let mut by = 0;
            for n in 0..40 {
                by += [3, 41, 17, 0, 88][n % 5];
                scrolls(&mut p, &long, by);
                if n % 3 == 0 { p.frame() }
                if n % 4 == 0 { whole(&mut p, "drawn up") }
            }
            // ---- the page draws a part of itself, under it, beside it, and elsewhere
            for (n, r) in [Rect::new(24, 1456, 356, 1600), Rect::new(300, 1500, 340, 1520), Rect::new(364, 1420, 696, 1590), Rect::new(0, 200, 720, 300)].into_iter().enumerate() {
                p.whole.as_mut().unwrap().drew(r, |px| (r.y0..r.y1).for_each(|y| px[(y * 720 + r.x0) as usize..(y * 720 + r.x1) as usize].fill(0xFF20_6040 + 40 * n as u32)));
                whole(&mut p, "a part of the page");
                p.frame();
                whole(&mut p, "and her ring over that");
            }
            // ---- touched, open, and back again, and the page goes on under it
            p.event(TOUCH_DOWN, 180.0, 762.0, 0);
            for n in 0..90 {
                if n == 4 { p.lift(180.0, 762.0) }
                if n == 45 { p.event(TOUCH_DOWN, 180.0, 300.0, 0) }
                if n == 48 { p.lift(180.0, 300.0) }
                p.frame();
                if n % 7 == 0 { by += 9; scrolls(&mut p, &long, by) }
                if n % 5 == 0 || n < 12 { whole(&mut p, "on its way") }
            }
            p.run(1.0);
            whole(&mut p, "back again");
            assert!(p.e.resting() && !p.e.busy());
        }
    }
}

/// At rest it asks for no picture more than her ring does anywhere, and each of them is as small. What it takes is counted in pixels: so many are looked up in the page with every picture of that, and no more than that, whatever is on it.
#[test]
fn it_is_little_work_at_rest_and_as_the_page_goes_under_it() {
    let _look = worn();
    for name in LOOKS {
        let mut p = begins(name, false, &page_of_grey(0xF0, 1600));
        let figure = p.e.thumb.figure().unwrap();
        let words = figure.words();
        let pane = crate::pane::Pane::read(|k| words[k]).unwrap();
        let area = |[l, t, r, b]: [u32; 4]| (r - l) * (b - t);
        let glass = (1080..1600).flat_map(|y| (0..720).map(move |x| (x, y))).filter(|(x, y)| figure.inside((*x as f32 + 0.5) / SCALE - 180.0, (*y as f32 + 0.5) / SCALE) > -0.25).count();
        println!("{name}: {glass} pixels of glass, {} of the page kept for it", area(pane.looks()));
        assert!(glass < 14_000 && area(pane.looks()) < if name == "mist" { 60_000 } else { 44_000 });
        let mut pictures = 0;
        for _ in 0..120 {
            p.t += 1.0 / 60.0;
            p.e.step(p.t, 1.0 / 60.0);
            let beaten = p.t - p.beat >= 0.031;
            if beaten { p.beat = p.t }
            if let Some((r, place)) = p.p.frame(&mut p.e, &p.f, p.t, beaten) {
                p.p.paint(&p.e, &mut p.out, r);
                pictures += 1;
                assert!(r.width() * r.height() <= 21_000 && place[17..] == words, "{r:?}");
            }
        }
        assert!(pictures <= 62 && p.e.resting(), "{pictures}");
    }
}

/// Her dust is seen on whatever lies behind the glass: on white, on black, on what is between them, and where the page is dark on the one side and light on the other. And as it opens she is white, for it is black then.
#[test]
fn her_dust_stands_out_from_what_is_behind_her() {
    let _look = worn();
    let half: Vec<Color> = (0..1600 * 720).map(|i| if i / 720 < 1548 { 0xFF18_2030 } else { 0xFFFF_FFFF }).collect();
    let greys = [0x00, 0x2D, 0x60, 0x90, 0xC0, 0xF0, 0xFF].map(|v| page_of_grey(v, 1600));
    for name in LOOKS {
        for night in [false, true] {
            for (n, page) in greys.iter().chain([&half]).enumerate() {
                let mut p = begins(name, night, page);
                behind(&mut p, 1.0);
                p.run(0.3);
                let grains = |p: &Phone, from: f32, to: f32| {
                    let ((x, y), s) = (p.e.thumb.ring_at(), &p.whole.as_ref().unwrap().screen);
                    let v: Vec<u32> = (0..60 * 60).filter_map(|i| {
                        let (dx, dy) = ((i % 60) as f32 / 2.0 - 15.0, (i / 60) as f32 / 2.0 - 15.0);
                        ((from..to).contains(&dy) && (9.0..15.0).contains(&dx.hypot(dy))).then(|| s[((y + dy) * SCALE) as usize * 720 + ((x + dx) * SCALE) as usize] >> 8 & 255)
                    }).collect();
                    let mut sorted = v.clone();
                    sorted.sort_unstable();
                    let ground = sorted[v.len() / 2];
                    v.iter().filter(|v| v.abs_diff(ground) > 48).count()
                };
                for (from, to) in [(-15.0, -4.0), (4.0, 15.0)] {
                    let n_ = grains(&p, from, to);
                    assert!(n_ > 14, "{name}, {night}, page {n}, {from}: only {n_} of her grains are seen");
                }
                // (open she is white on black)
                p.event(TOUCH_DOWN, 180.0, 762.0, 0);
                p.run(0.7);
                assert!(p.e.thumb.on() && grains(&p, -15.0, 15.0) > 30);
            }
        }
    }
}

/// In an application nothing of her stands at the foot; whoever has "At your thumb" gets her out of it with the side key. She comes up black, whatever she is of on Home, since she comes to be open: the same for each of them, in no picture grey; and goes back the same way. `GLASS_APP=DIR`: DIR/app-NAME.gray, 40 pictures of the lowest 260 points as
/// she comes and 40 as she goes.
#[test]
fn with_the_side_key_she_comes_out_of_the_foot_as_what_she_is() {
    let _look = worn();
    let page: Vec<Color> = (0..1600 * 720).map(|i| if i / 720 / 44 % 2 == 0 && (60..560).contains(&(i % 720)) { 0xFFC8_C8C8 } else { 0xFFFF_FFFF }).collect();
    let mut open: Option<Vec<Color>> = None;
    for name in ["drop", "glass", "mist"] {
        let mut p = Phone::new();
        p.e.at_thumb = true;
        p.e.thumb.lights(of(name), page_of(false));
        p.news("front /apps/notes");
        p.on_glass(&page);
        behind(&mut p, 0.1);
        p.run(1.0);
        assert!(!p.e.thumb.is(), "{name}: nothing of her is there in an application");
        let mut film = Vec::new();
        let mut goes = |p: &mut Phone, what: &str| {
            let mut most = 0.0f32;
            let mut was = p.whole.as_ref().unwrap().screen[1080 * 720..].to_vec();
            for n in 0..40 {
                if n % 2 == 0 { behind(p, 1.0 / 30.0) }
                p.frame();
                let left = p.whole.as_mut().unwrap().left_over();
                assert!(left.is_empty(), "{name}, {what}, picture {n}: {left:?}");
                let is = p.whole.as_ref().unwrap().screen[1080 * 720..].to_vec();
                most = most.max(is.iter().zip(&was).map(|(a, b)| (a & 255).abs_diff(b & 255) as f32).sum::<f32>() / 255.0);
                film.extend(is.iter().map(|c| *c as u8));
                was = is;
            }
            most
        };
        p.news("thumb");
        let comes = goes(&mut p, "coming");
        p.run(1.0);
        assert!(p.e.thumb.on());
        let is = p.out.clone();
        let one = open.get_or_insert_with(|| is.clone());
        assert!(*one == is, "{name}: open she is the same as every other");
        p.tap(180.0, 300.0);
        let went = goes(&mut p, "going");
        p.run(1.0);
        assert!(!p.e.thumb.is() && p.whole.as_ref().unwrap().screen[1080 * 720..] == page[1080 * 720..], "{name}: and nothing of her is left");
        println!("{name}: {comes:.0} of the pixels are another in one picture as she comes, at the most, {went:.0} as she goes");
        if let Ok(dir) = std::env::var("GLASS_APP") { std::fs::write(format!("{dir}/app-{name}.gray"), film).unwrap() }
    }
}

/// What each part of it takes here (ms), for whoever wants to know: the page behind it looked up and laid (that is what a picture of Home costs more, also as it is drawn up), and what is worked out anew only while it moves itself.
#[test]
fn how_long_it_takes() {
    let _look = worn();
    let long = places(4000);
    for name in LOOKS {
        let mut p = begins(name, false, &long[..1600 * 720]);
        let least = |n: usize, f: &mut dyn FnMut()| (0..n).map(|_| { let b = std::time::Instant::now(); f(); b.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min);
        let (figure, her) = (p.e.thumb.figure().unwrap(), p.e.thumb.ring_at());
        let words = figure.words();
        let pane = crate::pane::Pane::read(|k| words[k]).unwrap();
        let mut screen = long[..1600 * 720].to_vec();
        let mut page = crate::pane::Page::default();
        let r = pane.with([0, 0, 720, 1600]);
        page.lay(&pane, &mut screen, r);
        let goes = least(40, &mut || page.lay(&pane, &mut screen, r));
        let shapes = least(12, &mut || crate::pane::Page::default().lay(&pane, &mut screen, r));
        let kind = crate::glaze::kind(crate::lit::of(name).unwrap().is).unwrap();
        let mut glaze = crate::glaze::Glaze::default();
        let light = least(12, &mut || { glaze = crate::glaze::Glaze::default(); glaze.stands(figure, her, false, kind) });
        assert!((9_000..14_000).contains(&glaze.dots()));
        let within = p.p.thumb.take().unwrap();
        let (x, y) = ((her.0 * SCALE) as i32, (her.1 * SCALE) as i32);
        let beat = least(40, &mut || p.e.thumb.lay(&within, &mut p.out, Rect::new(x - 72, y - 72, x + 72, (y + 72).min(1600))));
        let all = least(20, &mut || p.e.thumb.lay(&within, &mut p.out, Rect::new(0, 1400, 720, 1600)));
        println!("{name}: the page through it {goes:.3} ms, with its shape worked out {shapes:.3}; its light worked out {light:.3}, laid with her ring {beat:.3}, all of it {all:.3}");
        // (a machine that is busy with other things: ten times what it takes)
        assert!(goes < 3.0, "{goes}");
    }
}

/// From where it is all black on, it is to the bit the drop there always was, and so is what it opens into; and it comes back to what it was. `GLASS_FILM=DIR`, with page-light.ppm and page-dark.ppm in it (720 wide, a Home longer than the glass): DIR/NAME-light.rgb and so on, 300 pictures of the lowest 260 points,
/// 60 a second: it is drawn up and stands, is touched and opens, and closes.
#[test]
fn it_opens_as_the_drop_does() {
    let _look = worn();
    let grey = page_of_grey(0xF0, 1600);
    for name in LOOKS {
        let (mut p, mut drop) = (begins(name, false, &grey), begins("drop", false, &grey));
        let rest = p.whole.as_ref().unwrap().screen.clone();
        for q in [&mut p, &mut drop] {
            q.t = 20.0;
            q.run(0.5);
            q.event(TOUCH_DOWN, 180.0, 762.0, 0);
        }
        let mut black = 0;
        for n in 0..60 {
            p.frame();
            drop.frame();
            if p.e.thumb.figure().is_none() && n > 26 {
                black += 1;
                assert!(p.out == drop.out, "{name}, picture {n}: all black it is the drop");
            }
        }
        assert!(black > 25);
        p.lift(180.0, 762.0);
        p.tap(180.0, 300.0);
        p.run(2.0);
        // (but for her ring, and her light, which goes round: neither is anywhere else)
        let (back, x) = (&p.whole.as_ref().unwrap().screen, p.e.thumb.ring_at().0);
        let far = (1080 * 720..1600 * 720).filter(|i| ((i % 720) as f32 / 2.0 - x).abs() > 36.0 && back[*i] != rest[*i]).count();
        assert_eq!(far, 0, "{name}: closed it is what it was");
    }
    let Ok(dir) = std::env::var("GLASS_FILM") else { return };
    for name in LOOKS {
        for night in [false, true] {
            let tone = if night { "dark" } else { "light" };
            let raw = std::fs::read(format!("{dir}/page-{tone}.ppm")).unwrap();
            let long: Vec<Color> = raw[raw.len() - raw.len() / 2160 * 2160..].chunks_exact(3).map(|c| u32::from_be_bytes([255, c[0], c[1], c[2]])).collect();
            let mut p = begins(name, night, &long[120 * 720..1720 * 720]);
            let mut out = Vec::with_capacity(300 * 720 * 520 * 3);
            for n in 0..300usize {
                let k = |a: usize, b: usize| fp::spring::smoothstep(a as f32, b as f32, n as f32);
                scrolls(&mut p, &long, (120.0 + 1080.0 * k(10, 130) - 1080.0 * k(236, 292)) as usize);
                match n {
                    150 => p.event(TOUCH_DOWN, 180.0, 762.0, 0),
                    156 => p.lift(180.0, 762.0),
                    198 => p.event(TOUCH_DOWN, 180.0, 300.0, 0),
                    201 => p.lift(180.0, 300.0),
                    _ => {}
                }
                if n % 2 == 0 { behind(&mut p, 1.0 / 30.0) }
                p.frame();
                if n == 190 {
                    // (all of it open, as white on black: the four alone)
                    std::fs::write(format!("{dir}/open.gray"), p.out[1080 * 720..].iter().map(|c| *c as u8).collect::<Vec<_>>()).unwrap();
                }
                out.extend(p.whole.as_ref().unwrap().screen[1080 * 720..].iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]));
            }
            std::fs::write(format!("{dir}/{name}-{tone}.rgb"), out).unwrap();
        }
    }
}
