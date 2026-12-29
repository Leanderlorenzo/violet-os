use super::*;

/// A page nobody could draw: every pixel is another colour, the same ones each time.
fn noise(w: usize, h: usize) -> Canvas {
    let mut cv = Canvas::new(w, h);
    let mut n = 0x9E37_79B9u32;
    for p in cv.px.iter_mut() {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *p = 0xFF00_0000 | (n >> 8);
    }
    cv
}
fn copy(of: &Canvas) -> Canvas {
    let mut cv = Canvas::new(of.w, of.h);
    cv.px.copy_from_slice(&of.px);
    cv
}

/// How light each row of a page is that has nothing but one tone, with `page` over it: the mean of its pixels, for between two steps some have the one and some the other.
fn rows(page: Page, ground: Color, tone: Color, n: usize) -> Vec<f64> {
    let mut cv = Canvas::new(crate::W, crate::H);
    cv.fill(cv.bounds(), tone);
    page.on(ground).over(&mut cv);
    cv.px.chunks_exact(crate::W).take(n).map(|row| row.iter().map(|p| f64::from(p & 255)).sum::<f64>() / crate::W as f64).collect()
}
/// Everything that passes under it on the phone: a dark tile, what is written on it, a white picture; a light tile, ink, a black picture. The ground of each first.
const PASSES: [(Color, Color); 6] =
    [(0xFF00_0000, 0xFF17_1717), (0xFF00_0000, 0xFFEE_EEEE), (0xFF00_0000, 0xFFFF_FFFF), (0xFFFF_FFFF, 0xFFF0_F0F0), (0xFFFF_FFFF, 0xFF1A_1A1A), (0xFFFF_FFFF, 0xFF00_0000)];

/// One even run, without a beginning or an end one could point at: from row to row it changes in one direction, its slope never jumps, and neither does its bend; and what is laid down is that run to a twentieth of a step, also where a whole
/// tile is only 23 steps lighter than the page. (With the table of version 28 a dark tile went in steps of one, each some rows high: twenty times this. EDGES_SAY=1 prints a dark tile and a white picture row by row.)
#[test]
fn it_is_one_even_run() {
    for (bar, clear) in [(TIME, 54.0), (88.0, 101.0), (134.0, 147.0)] {
        for (ground, tone) in PASSES {
            let n = (clear * SCALE) as usize + 12;
            let light = rows(Page::new().head(bar, 40.0), ground, tone, n);
            let far = (f64::from(tone & 255) - f64::from(ground & 255)).abs();
            let left: Vec<f64> = light.iter().map(|l| (l - f64::from(ground & 255)).abs()).collect();
            let begins = ((clear - LONG) * SCALE) as usize;
            // (what lies near to the ground's tone keeps half of itself: a tile; and so do the first steps of everything else)
            let near = far.min(f64::from(even::SMALL));
            assert!((left[begins] - (far - near) * f64::from(1.0 - THERE) - near * f64::from(KEEPS)).abs() < 0.3 && left[n - 12..].iter().all(|l| *l == far), "bar {bar}, {tone:08x} on {ground:08x}: {} at the glass", left[begins]);
            for (y, l) in left.iter().enumerate() {
                let run = f64::from(course((y as f32 + 0.5 - begins as f32) / (LONG * SCALE)));
                let is = (far - near) * (1.0 - run * f64::from(THERE)) + near * (1.0 - run * f64::from(1.0 - KEEPS));
                assert!((l - is).abs() < 0.05, "bar {bar}, {tone:08x} on {ground:08x}, row {y}: {l} for {is}");
            }
            let slope: Vec<f64> = left.windows(2).map(|w| w[1] - w[0]).collect();
            let bends = slope.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
            assert!(slope.iter().all(|s| (-0.06..far * 0.0185 + 0.06).contains(s)) && bends < 0.1 + far * 0.0007, "bar {bar}, {tone:08x} on {ground:08x}: {bends} {slope:?}");
            if bar == TIME && std::env::var_os("EDGES_SAY").is_some() && [0xFF17_1717, 0xFFFF_FFFF].contains(&tone) {
                println!("{tone:08x} on {ground:08x}: the largest bend from row to row {bends:.3}");
                (0..n - 1).step_by(6).for_each(|y| println!("  row {y:3}: {:7.2}, {:+.2}", left[y], slope[y]));
            }
        }
    }
    // (the run itself: neither end has a slope or a bend, and it is never bent more than so much)
    let at = |k: usize| f64::from(course(k as f32 / 64.0));
    let bend: Vec<f64> = (1..64).map(|k| (at(k + 1) - 2.0 * at(k) + at(k - 1)) * 64.0 * 64.0).collect();
    assert!(at(0) == 1.0 && at(64) == 0.0 && bend.iter().all(|b| b.abs() < 8.5) && bend[0].abs() < 0.5 && bend[62].abs() < 2.0 && bend.windows(2).all(|b| (b[1] - b[0]).abs() < 1.8), "{bend:?}");
}

/// The time and the signs stand from 17 to 28 on a page that only has them: whatever scrolls there, their one ink reads on it, on a light page and on a dark one, and where most of a figure is as well as print does.
#[test]
fn the_time_reads_on_whatever_passes_under_it() {
    let light = |v: f64| {
        let v = v / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    for (ground, tone) in [(0xFFFF_FFFFu32, 0xFF00_0000u32), (0xFF00_0000, 0xFFFF_FFFF)] {
        let behind = rows(Page::new().head(TIME, 40.0), ground, tone, 60);
        // (the ink is black on a light page and white on a dark one)
        let reads = |y: f32| {
            let (a, b) = (light(behind[(y * SCALE) as usize]) + 0.05, light(f64::from(!ground & 255)) + 0.05);
            a.max(b) / a.min(b)
        };
        assert!(reads(17.0) > 13.0 && reads(22.0) > 9.0 && reads(27.5) > 5.0, "on {ground:08x}: {} {} {}", reads(17.0), reads(22.0), reads(27.5));
    }
}

/// What scrolls is never all gone under the head's edge, light or dark, at any step of a scroll and under every kind of it, and from the glass on there is more of it in every row. ("Too harsh and brutal", of one that hid everything down
/// to a line.)
#[test]
fn it_is_no_wall() {
    for (ground, ink) in [(0xFFFF_FFFFu32, 0xFF00_0000u32), (0xFF00_0000, 0xFFFF_FFFF), (0xFFF4_F4F6, 0xFF10_1010)] {
        for bar in [TIME, 52.0, 88.0] {
            let mut first: Option<Vec<Color>> = None;
            for off in 0..160 {
                let mut cv = Canvas::new(64, 400);
                cv.fill(cv.bounds(), ground);
                let white = cv.px[0];
                // (what begins the page stands 8 under its bar, and is all of one colour from there on)
                let top = ((bar + 8.0) * SCALE) as i32 - off * 2;
                cv.fill(Rect::new(0, top, 64, 400), ink);
                Page::new().head(bar, off as f32).on(white).over(&mut cv);
                if top <= 0 {
                    // (it goes nowhere now, so it is the same picture each time)
                    assert_eq!(first.get_or_insert_with(|| cv.px.to_vec()), &cv.px.to_vec(), "bar {bar}, {off} scrolled");
                    let rows: Vec<f32> = cv.px.chunks_exact(64).take(300).map(|r| r.iter().map(|p| (p & 255) as f32).sum::<f32>() / 64.0).collect();
                    let left = |y: usize| (rows[y] - (white & 255) as f32).abs() / ((white & 255) as f32 - (ink & 255) as f32).abs();
                    assert!((0.05..0.2).contains(&left(0)) && (0..299).all(|y| left(y) <= left(y + 1) + 0.003) && left(299) == 1.0, "bar {bar}: {}", left(0));
                }
            }
            assert!(first.is_some());
        }
    }
}

/// At the foot it is the same, seen from below, and all of the page is gone in it 30 under the upper edge of what stands there: beside a key there is only the ground, no grey cloud. A page that lies still at its top has neither.
#[test]
fn the_foot_is_the_head_seen_from_below() {
    let mut cv = Canvas::new(crate::W, crate::H);
    cv.fill(cv.bounds(), 0xFF00_0000);
    head(&mut cv, 88.0, 0.0);
    foot(&mut cv, 732.0, 0.0);
    assert!(cv.px.iter().all(|p| *p == 0xFF00_0000));
    head(&mut cv, 88.0, 40.0);
    foot(&mut cv, 732.0, 400.0);
    let row = |y: f32| (cv.px[(y * SCALE) as usize * crate::W + 300] & 255) as i32;
    // (its last row is as far from where it begins as that row of the head is)
    for d in 1..=53 {
        let (a, b) = (row(101.0 - d as f32), row(732.0 - BEFORE + d as f32 - 0.5));
        let under = (255.0 - 32.0) * THERE + 32.0 * (1.0 - KEEPS);
        assert!((a as f32 / under - b as f32 / 255.0).abs() <= 0.012, "{d} points in: {a} at the head, {b} at the foot");
    }
    assert!(row(101.0) == 0 && row(707.5) == 0 && row(400.0) == 0);
    assert!((24..=44).contains(&row(720.0)) && (762..800).all(|y| row(y as f32) == 255), "an eighth paler 12 before a bar: {}", row(720.0));
}

/// Under something that hides nothing it is all gone where that ends, and over it nothing is touched.
#[test]
fn in_the_middle_of_a_page_it_ends_by_itself() {
    let mut cv = Canvas::new(crate::W, crate::H);
    cv.fill(cv.bounds(), 0xFFFF_FFFF);
    let page = Page::new().head_ends(384.0, 30.0).on(0xFF00_0000);
    page.over(&mut cv);
    let row = |y: usize| (cv.px[y * crate::W + 300] & 255) as i32;
    assert!((0..768).all(|y| row(y) == 255) && (848..1600).all(|y| row(y) == 255), "only the {ENDS} points before it are another");
    assert!(row(768) <= 4 && row(847) >= 254 && (60..140).contains(&row(808)), "{} {} {}", row(768), row(847), row(808));
    assert!((768..847).all(|y| (-1..=8).contains(&(row(y + 1) - row(y)))), "{:?}", (768..847).map(|y| row(y + 1) - row(y)).max());
    // (and a part of it is the whole there)
    let sharp = noise(crate::W, crate::H);
    let mut whole = copy(&sharp);
    page.over(&mut whole);
    let part = Rect::new(80, 800, 333, 812);
    let mut cv = Canvas::new(crate::W, crate::H);
    cv.set_clip(part);
    let soft = page.under(&mut cv);
    let clip = cv.clip();
    cv.copy_rows(&sharp, clip.y0, clip.y1);
    soft.lay(&mut cv);
    assert!((part.y0..part.y1).all(|y| (part.x0..part.x1).all(|x| cv.get(x, y) == whole.get(x, y))));
}

/// The ground of a page is exactly the same in it, whatever it is.
#[test]
fn a_ground_stays_what_it_is() {
    for ground in [0xFFFF_FFFFu32, 0xFF00_0000, 0xFFF4_F4F6, 0xFF12_3457] {
        let mut cv = Canvas::new(crate::W, crate::H);
        cv.fill(cv.bounds(), ground);
        let ground = cv.px[0];
        Page::new().head(88.0, 40.0).foot(732.0, 400.0).on(ground).over(&mut cv);
        assert_eq!(cv.px.iter().find(|p| **p != ground), None);
    }
}

/// A tile that goes under the time is there up to the glass, with half of what makes it another tone than the page, and what is written on it is nearly gone: where a figure of the time ends more of the tile is left than of a letter,
/// light and dark.
#[test]
fn what_is_written_goes_before_the_tile_does() {
    for (ground, tile, ink) in [(0xFF00_0000u32, 0xFF17_1717u32, 0xFFEE_EEEEu32), (0xFFFF_FFFF, 0xFFF0_F0F0, 0xFF1A_1A1A)] {
        let of = |tone: Color| rows(Page::new().head(TIME, 40.0), ground, tone, 112);
        let (tiles, words) = (of(tile), of(ink));
        let far = |a: u32, b: u32| (f64::from(a & 255) - f64::from(b & 255)).abs();
        let left = |y: f32| [(tiles[(y * SCALE) as usize] - f64::from(ground & 255)).abs() / far(tile, ground), (words[(y * SCALE) as usize] - tiles[(y * SCALE) as usize]).abs() / far(ink, tile)];
        let [glass, foot] = [left(0.0), left(28.0)];
        assert!((glass[0] - 0.5).abs() < 0.02 && glass[1] < 0.1 && foot[0] > 0.65 && foot[1] < 0.45, "on {ground:08x}: {glass:?} {foot:?}");
    }
}

/// What is laid with eight pixels at a time and what is laid with one are the same, wherever a row begins; a share of nothing changes nothing, all of it is the ground, and more of it is never further from it.
#[test]
fn a_row_is_the_same_wherever_it_begins() {
    let sharp = noise(200, 64);
    for ground in [0xFF00_0000u32, 0xFFFF_FFFF, 0xFFF4_F4F6, 0xFF12_3457] {
        let mut was: Option<Vec<u32>> = None;
        for w in [0, 1, 77, 9000, 16384, 25000, 32767, even::ALL] {
            let whole: Vec<u32> = (0..64).flat_map(|y| { let mut row = sharp.px[y * 200..][..200].to_vec(); even::lay(&mut row, ground, w, (0, y)); row }).collect();
            for (x, n) in [(1, 199), (7, 9), (8, 40), (13, 3), (31, 64), (199, 1)] {
                for y in 0..64 {
                    let mut row = sharp.px[y * 200 + x..][..n].to_vec();
                    even::lay(&mut row, ground, w, (x, y));
                    assert_eq!(row[..], whole[y * 200 + x..][..n], "{w} of it from {x} on, row {y}");
                    // (and where a tile goes less far)
                    let (mut part, mut all) = (sharp.px[y * 200 + x..][..n].to_vec(), sharp.px[y * 200..][..200].to_vec());
                    even::lay_soft(&mut part, ground, w, w / 2, (x, y));
                    even::lay_soft(&mut all, ground, w, w / 2, (0, y));
                    assert_eq!(part[..], all[x..][..n], "{w} and half of it from {x} on, row {y}");
                }
            }
            let away = |p: u32, of: u32| [0, 8, 16].map(|s| (p >> s & 255).abs_diff(of >> s & 255));
            match w {
                0 => assert!(whole == sharp.px[..]),
                even::ALL => assert!(whole.iter().all(|p| *p == ground)),
                _ => assert!(whole.iter().zip(was.as_ref().unwrap()).all(|(p, was)| away(*p, ground).iter().zip(away(*was, ground)).all(|(a, b)| *a <= b))),
            }
            was = Some(whole);
        }
    }
}

/// Any part of a page drawn alone is what it is on the page drawn whole, and nothing round it is touched.
#[test]
fn a_part_drawn_alone_is_the_whole_page_there() {
    for (w, h) in [(720, 1600), (360, 460), (101, 330)] {
        let sharp = noise(w, h);
        let draw = |cv: &mut Canvas| {
            let clip = cv.clip();
            cv.copy_rows(&sharp, clip.y0, clip.y1);
        };
        let high = h as f32 / 2.0;
        for (off, left) in [(40.0, 400.0), (5.0, 9.0)] {
            let page = Page::new().head((high / 8.0).min(60.0), off).foot(high - (high / 8.0).min(50.0), left);
            let mut whole = Canvas::new(w, h);
            let soft = page.under(&mut whole);
            draw(&mut whole);
            soft.lay(&mut whole);
            let (w, h) = (w as i32, h as i32);
            for part in [Rect::new(0, 0, w, 77), Rect::new(0, 77, w, h), Rect::new(13, 9, 14, 10), Rect::new(33, 60, 90, 171), Rect::new(w - 41, h - 90, w, h), Rect::new(3, 150, w - 2, h - 100), Rect::new(0, h - 1, 5, h)] {
                let mut cv = Canvas::new(w as usize, h as usize);
                cv.fill(cv.bounds(), 0xFF12_AB34);
                cv.set_clip(part);
                let soft = page.under(&mut cv);
                draw(&mut cv);
                soft.lay(&mut cv);
                assert_eq!(cv.clip(), part);
                for y in 0..h {
                    for x in 0..w {
                        let want = if part.contains(x, y) { whole.get(x, y) } else { 0xFF12_AB34 };
                        assert_eq!(cv.get(x, y), want, "{w}x{h}, {off} scrolled, part {part:?}, at {x}, {y}");
                    }
                }
            }
        }
    }
}

/// "This should be a universal thing, so I don't have to do that individually for every single app": an application of the system that has something to scroll has the
/// edges (its own, or those of a store's page), or it is named here with the reason.
#[test]
fn every_application_that_scrolls_has_them() {
    // (an application that scrolls and has none, and why)
    const NOT: [(&str, &str); 1] = [("ladybird", "its page begins under its own bar, which has a ground: nothing of it passes behind the time")];
    let open = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../open");
    let Ok(all) = std::fs::read_dir(&open) else { return };
    fn sources(dir: &std::path::Path, to: &mut String) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(&p, to);
            } else if p.extension().is_some_and(|x| x == "rs") {
                to.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
            }
        }
    }
    let mut without = Vec::new();
    for app in all.flatten() {
        let (name, mut text) = (app.file_name().to_string_lossy().into_owned(), String::new());
        sources(&app.path().join("src"), &mut text);
        let scrolls = text.contains("scroll::Scroller") || text.contains("Scroller::new");
        if scrolls && !["edges::", ".edges(", "shop::page", "page::Pen"].iter().any(|w| text.contains(w)) && !NOT.iter().any(|(n, _)| *n == name) {
            without.push(name);
        }
    }
    assert!(without.is_empty(), "these scroll and have no soft edges (faceplate/edges.rs says how): {without:?}");
}

/// `CLOCK=1 cargo test --release -p violet how_long_the_edges_take -- --ignored --nocapture`. A phone takes 10 to 15 times as long.
#[test]
#[ignore = "a measurement, not a check"]
fn how_long_the_edges_take() {
    let mut cv = noise(crate::W, crate::H);
    for (name, page) in [("time", Page::new().head(TIME, 40.0)), ("head", Page::new().head(88.0, 40.0)), ("foot", Page::new().foot(732.0, 400.0)), ("both", Page::new().head(88.0, 40.0).foot(732.0, 400.0))] {
        // (the least of many: other things run on a Mac as well)
        let least = (0..400).map(|_| {
            let t = std::time::Instant::now();
            page.over(&mut cv);
            t.elapsed()
        }).min().unwrap();
        println!("{name}: {:.3} ms", least.as_secs_f64() * 1000.0);
    }
}
