//! Known scenes taken backwards through the sensor (its colours, its shading,
//! its mosaic, its noise), developed, and read by another JPEG decoder.
use super::color::{shade, TONES};
use super::raw::{RAW10, RAW8};
use super::*;

const REAR: u32 = 0x38ee;

/// Deterministic noise: a unit normal from twelve uniforms.
struct Dice(u32);
impl Dice {
    fn normal(&mut self) -> f32 {
        let mut sum = -6.0;
        for _ in 0..12 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            sum += (self.0 >> 8) as f32 / (1 << 24) as f32;
        }
        sum
    }
}
fn invert(m: &[f32; 9]) -> [f32; 9] {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
    let det = m[0] * c(4, 5, 7, 8) - m[1] * c(3, 5, 6, 8) + m[2] * c(3, 4, 6, 7);
    [c(4, 5, 7, 8), -c(1, 2, 7, 8), c(1, 2, 4, 5), -c(3, 5, 6, 8), c(0, 2, 6, 8), -c(0, 2, 3, 5), c(3, 4, 6, 7), -c(0, 1, 6, 7), c(0, 1, 3, 4)]
        .map(|v| v / det)
}
struct Scene<'a> {
    width: usize,
    height: usize,
    order: u32,
    white: White,
    shot: Shot,
    /// Linear sRGB at a pixel.
    light: &'a dyn Fn(usize, usize) -> [f32; 3],
    noise: f32,
}
impl Scene<'_> {
    /// The frame the rear sensor would give, RAW10.
    fn expose(&self) -> Vec<u8> {
        let tuning = tuning(self.shot.sensor);
        let look = look(tuning, &self.white, lux_index(self.shot.exposure_us, self.shot.gain));
        let back = invert(&look.matrix);
        let stride = self.width * 10 / 8;
        let mut data = vec![0u8; stride * self.height];
        let (ry, rx) = ((self.order >> 1) as usize, (self.order & 1) as usize);
        let mut dice = Dice(7);
        let gain = self.shot.gain as f32 / 256.0;
        for y in 0..self.height {
            for x in 0..self.width {
                let c = (self.light)(x, y);
                let kind = match (y & 1 == ry, x & 1 == rx) {
                    (true, true) => 0,
                    (true, false) => 1,
                    (false, true) => 2,
                    (false, false) => 3,
                };
                let i = [0, 1, 1, 2][kind];
                let v = back[i * 3] * c[0] + back[i * 3 + 1] * c[1] + back[i * 3 + 2] * c[2];
                let at = (x as f32 / (self.width - 1) as f32, y as f32 / (self.height - 1) as f32);
                let v = v / look.gains[i] / shade(&look.mesh[kind], at.0, at.1);
                let sigma = ((tuning.shot.0 + tuning.shot.1 * gain) * v.max(0.0) + 1.0e-7 * gain * gain).sqrt();
                let v = v + dice.normal() * sigma * self.noise;
                let raw = (v * 959.0 + 64.0).round().clamp(0.0, 1023.0) as u32;
                data[y * stride + x / 4 * 5 + x % 4] = (raw >> 2) as u8;
                data[y * stride + x / 4 * 5 + 4] |= ((raw & 3) << (2 * (x % 4))) as u8;
            }
        }
        data
    }
    fn raw<'a>(&self, data: &'a [u8]) -> Raw<'a> {
        Raw::new(self.width as u32, self.height as u32, self.width as u32 * 10 / 8, RAW10 | self.order << 8, data).unwrap()
    }
}
fn plain(light: &dyn Fn(usize, usize) -> [f32; 3]) -> Scene<'_> {
    Scene {
        width: 512,
        height: 384,
        order: 2,
        white: White::day(tuning(REAR)),
        shot: Shot { sensor: REAR, exposure_us: 10_000, gain: 256, front: false, zoom: 1.0 },
        light,
        noise: 0.0,
    }
}
fn decode(jpeg: &[u8]) -> (usize, usize, Vec<[u8; 3]>) {
    let mut d = jpeg_decoder::Decoder::new(jpeg);
    let px = d.decode().expect("a JPEG another decoder reads");
    let info = d.info().unwrap();
    (info.width as usize, info.height as usize, px.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect())
}
fn develop(s: &Scene) -> (usize, usize, Vec<[u8; 3]>) {
    let data = s.expose();
    decode(&take_in(&s.raw(&data), &s.shot, s.white, 0, "", 2).jpeg)
}
/// What the tone curve makes of a linear value under the scene's look.
fn toned(s: &Scene, v: f32) -> f32 {
    let look = look(tuning(REAR), &s.white, lux_index(s.shot.exposure_us, s.shot.gain));
    look.tone[(v * TONES as f32) as usize]
}
fn mean(px: &[[u8; 3]], width: usize, x: usize, y: usize, size: usize) -> [f32; 3] {
    let mut sum = [0f32; 3];
    for j in y..y + size {
        for i in x..x + size {
            (0..3).for_each(|c| sum[c] += px[j * width + i][c] as f32);
        }
    }
    sum.map(|v| v / (size * size) as f32)
}

#[test]
fn a_grey_wall_is_even_from_corner_to_corner_and_across_strips() {
    let grey = |_: usize, _: usize| [0.18f32; 3];
    let s = plain(&grey);
    let (w, h, px) = develop(&s);
    assert_eq!((w, h), (512, 384));
    let want = toned(&s, 0.18);
    for (i, p) in px.iter().enumerate() {
        for c in p {
            assert!((*c as f32 - want).abs() <= 5.0, "({}, {}) is {p:?}, not {want}", i % w, i / w);
        }
    }
}

#[test]
fn known_colours_come_out_as_they_went_in() {
    // Linear sRGB of a test chart's patches: skin, sky, foliage, orange, red, green, blue, yellow, greys.
    let patches: [[f32; 3]; 12] = [
        [0.54, 0.30, 0.22], [0.12, 0.20, 0.34], [0.10, 0.15, 0.05], [0.68, 0.21, 0.03], [0.43, 0.04, 0.05], [0.06, 0.30, 0.07],
        [0.03, 0.05, 0.31], [0.80, 0.57, 0.02], [0.75, 0.75, 0.75], [0.36, 0.36, 0.36], [0.09, 0.09, 0.09], [0.19, 0.19, 0.19],
    ];
    let chart = |x: usize, y: usize| {
        // Patches on a grey card, as they are on a chart.
        let (i, j) = (x / 128, y / 128);
        if x % 128 < 24 || y % 128 < 24 { [0.19; 3] } else { patches[j * 4 + i] }
    };
    let s = plain(&chart);
    let (w, _, px) = develop(&s);
    for (k, patch) in patches.iter().enumerate() {
        let got = mean(&px, w, k % 4 * 128 + 50, k / 4 * 128 + 50, 48);
        for c in 0..3 {
            let want = toned(&s, patch[c]);
            assert!((got[c] - want).abs() < 9.0, "patch {k}: {got:?}, colour {c} should be {want}");
        }
    }
}

#[test]
fn every_bayer_order_and_number_of_threads_gives_the_same_picture() {
    let scene = |x: usize, y: usize| {
        let v = 0.2 + 0.15 * ((x as f32 / 9.0).sin() * (y as f32 / 13.0).cos());
        [v, v * 0.8, v * 0.6]
    };
    let mut pictures = vec![];
    for order in 0..4 {
        let mut s = plain(&scene);
        s.order = order;
        pictures.push(develop(&s).2);
    }
    for other in &pictures[1..] {
        let off: f32 = pictures[0].iter().zip(other).map(|(a, b)| (a[1] as f32 - b[1] as f32).abs()).sum::<f32>() / other.len() as f32;
        assert!(off < 1.0, "greens differ by {off} on average");
    }
    let s = plain(&scene);
    let data = s.expose();
    let one = take(&s.raw(&data), &s.shot, 0, "", 1);
    for threads in [2, 5, 64] {
        let many = take(&s.raw(&data), &s.shot, 0, "", threads);
        assert!(many.jpeg == one.jpeg && many.thumb == one.thumb, "{threads} threads");
    }
}

#[test]
fn an_edge_stays_sharp_and_grows_no_colours() {
    // A slanted edge, dark to light over a pixel and a half, as a sharp lens draws it.
    let edge = |x: usize, y: usize| [0.05 + 0.55 * ((x as f32 - 200.0 - y as f32 * 0.2) / 1.5 + 0.5).clamp(0.0, 1.0); 3];
    let s = plain(&edge);
    let (w, _, px) = develop(&s);
    let (dark, light) = (toned(&s, 0.05), toned(&s, 0.6));
    let mut colour = 0f32;
    for y in 60..320 {
        let at = 200 + y / 5;
        let line = &px[y * w..][..w];
        // From a tenth of the step to nine tenths within three pixels.
        let first = (at - 12..at + 12).find(|&x| line[x][1] as f32 > dark + 0.1 * (light - dark)).unwrap();
        let last = (first..at + 12).find(|&x| line[x][1] as f32 > dark + 0.9 * (light - dark)).unwrap();
        assert!(last - first <= 3, "line {y}: {} pixels wide", last - first);
        for p in &line[at - 8..at + 8] {
            let (most, least) = (p.iter().max().unwrap(), p.iter().min().unwrap());
            colour = colour.max((most - least) as f32);
        }
    }
    assert!(colour < 24.0, "the edge is coloured by up to {colour}");
}

#[test]
fn noise_and_dead_pixels_are_taken_off_a_dark_picture() {
    let grey = |_: usize, _: usize| [0.12f32; 3];
    let mut s = plain(&grey);
    s.shot = Shot { exposure_us: 33_000, gain: 16 * 256, ..s.shot };
    s.noise = 1.0;
    let mut data = s.expose();
    // Hot and dead pixels.
    for k in 0..60usize {
        let (x, y) = (40 + k * 7, 30 + k * 5);
        data[y * 640 + x / 4 * 5 + x % 4] = if k % 2 == 0 { 255 } else { 0 };
    }
    let (w, h, px) = decode(&take(&s.raw(&data), &s.shot, 0, "", 2).jpeg);
    let want = toned(&s, 0.12);
    let (mut spread, mut colour, mut worst, mut n) = (0f32, 0f32, 0f32, 0f32);
    for y in 16..h - 16 {
        for x in 100..w - 100 {
            let p = px[y * w + x];
            let d = p[1] as f32 - want;
            spread += d * d;
            colour += (p[0] as f32 - p[2] as f32).powi(2);
            worst = worst.max(d.abs());
            n += 1.0;
        }
    }
    let (spread, colour) = ((spread / n).sqrt(), (colour / n).sqrt());
    assert!(spread < 9.0, "brightness varies by {spread}");
    assert!(colour < 6.0, "colour varies by {colour}");
    assert!(worst < 60.0, "a pixel is {worst} off");
}

#[test]
fn white_is_found_under_every_light_and_not_in_a_lawn() {
    let t = tuning(REAR);
    for (i, kelvin, lux) in [(1usize, 6500.0f32, 200.0f32), (2, 5000.0, 330.0), (7, 2850.0, 380.0), (5, 0.0, 350.0)] {
        let g = t.grey[i];
        // A room: greys of many depths, some wood, some red.
        let tiles: Vec<[f32; 3]> = (0..1728)
            .map(|k| {
                let v = 0.05 + 0.4 * (k % 17) as f32 / 17.0;
                match k % 6 {
                    0 => [g.0 * v * 1.6, v, g.1 * v * 0.5],
                    1 => [g.0 * v * 2.2, v * 0.6, g.1 * v * 0.5],
                    _ => [g.0 * v, v, g.1 * v],
                }
                .map(|v| v.min(0.9))
            })
            .collect();
        let w = estimate(&tiles, t, lux);
        assert!((w.ratio.0 / g.0 - 1.0).abs() < 0.12 && (w.ratio.1 / g.1 - 1.0).abs() < 0.12, "light {i}: {w:?}, not {g:?}");
        if kelvin > 0.0 {
            assert!((w.kelvin / kelvin - 1.0).abs() < 0.2, "light {i}: {w:?}");
        }
    }
    // Mostly grass at noon, a little path: the light is still daylight.
    let day = t.grey[1];
    let lawn: Vec<[f32; 3]> = (0..1728)
        .map(|k| {
            let v = 0.1 + 0.2 * (k % 7) as f32 / 7.0;
            if k % 10 == 0 { [day.0 * v, v, day.1 * v] } else { [day.0 * v * 0.75, v, day.1 * v * 0.35] }
        })
        .collect();
    let w = estimate(&lawn, t, 200.0);
    assert!((w.ratio.0 / day.0 - 1.0).abs() < 0.15 && (w.ratio.1 / day.1 - 1.0).abs() < 0.15, "{w:?}, not {day:?}");
}

#[test]
fn what_clips_in_the_sensor_is_white() {
    let sun = |x: usize, _: usize| if x < 256 { [0.2f32; 3] } else { [4.0; 3] };
    let (w, _, px) = develop(&plain(&sun));
    for p in &px[100 * w + 300..][..150] {
        assert!(p.iter().all(|&c| c >= 250), "{p:?}");
    }
}

#[test]
fn a_photo_says_how_it_was_taken() {
    let grey = |_: usize, _: usize| [0.18f32; 3];
    let s = plain(&grey);
    let data = s.expose();
    let photo = take(&s.raw(&data), &s.shot, 1, "2026:12:24 21:39:00", 2);
    // Read back by hand: APP1 comes first.
    assert_eq!(photo.jpeg[..4], [0xff, 0xd8, 0xff, 0xe1]);
    let size = u16::from_be_bytes([photo.jpeg[4], photo.jpeg[5]]) as usize;
    let tiff = &photo.jpeg[12..4 + size];
    assert_eq!(&photo.jpeg[6..12], b"Exif\0\0");
    let u16_at = |at: usize| u16::from_le_bytes([tiff[at], tiff[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(tiff[at..at + 4].try_into().unwrap());
    let directory = |at: usize| -> (std::collections::BTreeMap<u16, (u16, u32, usize)>, usize) {
        let n = u16_at(at) as usize;
        let entries: Vec<_> = (0..n).map(|i| at + 2 + i * 12).map(|e| (u16_at(e), (u16_at(e + 2), u32_at(e + 4), e + 8))).collect();
        assert!(entries.windows(2).all(|w| w[0].0 < w[1].0), "tags in order");
        (entries.into_iter().collect(), u32_at(at + 2 + n * 12) as usize)
    };
    let (main, next) = directory(u32_at(4) as usize);
    assert_eq!(u16_at(main[&0x0112].2), 6, "turned a quarter to the right");
    let text = |e: (u16, u32, usize)| std::str::from_utf8(&tiff[u32_at(e.2) as usize..][..e.1 as usize - 1]).unwrap().to_string();
    assert_eq!((text(main[&0x0110]), text(main[&0x0132])), ("moto g play - 2024".into(), "2026:12:24 21:39:00".into()));
    let (shot, _) = directory(u32_at(main[&0x8769].2) as usize);
    let ratio = |e: (u16, u32, usize)| (u32_at(u32_at(e.2) as usize), u32_at(u32_at(e.2) as usize + 4));
    assert_eq!((ratio(shot[&0x829a]), ratio(shot[&0x829d]), u16_at(shot[&0x8827].2)), ((10_000, 1_000_000), (180, 100), 100));
    assert_eq!((u32_at(shot[&0xa002].2), u32_at(shot[&0xa003].2)), (512, 384));
    // The thumbnail is a JPEG of its own.
    let (thumb, _) = directory(next);
    let (at, len) = (u32_at(thumb[&0x0201].2) as usize, u32_at(thumb[&0x0202].2) as usize);
    let (w, h, _) = decode(&tiff[at..at + len]);
    assert_eq!((w, h), (256, 192));
    assert_eq!((photo.thumb.width, photo.thumb.height), (512, 384), "what a page shows: no smaller than the glass where the frame is not");
}

#[test]
fn the_coder_keeps_a_picture_whatever_its_size() {
    for (w, h) in [(16usize, 16usize), (64, 48), (70, 50), (333, 131)] {
        let y: Vec<f32> = (0..w * h).map(|i| 128.0 + 80.0 * ((i % w) as f32 / 11.0).sin() * ((i / w) as f32 / 7.0).cos()).collect();
        let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
        let cb: Vec<f32> = (0..hw * hh).map(|i| 100.0 + 50.0 * (i % hw) as f32 / hw as f32).collect();
        let cr: Vec<f32> = (0..hw * hh).map(|i| 150.0 - 40.0 * (i / hw) as f32 / hh as f32).collect();
        let t = jpeg::Tables::new(95);
        let s = jpeg::strip(&t, &jpeg::Strip { width: w, height: h, y: &y, cb: &cb, cr: &cr }, 0, h);
        let (dw, dh, px) = decode(&jpeg::wrap(&t, w, h, &[], &[s]));
        assert_eq!((dw, dh), (w, h));
        let mut error = 0f32;
        for (i, p) in px.iter().enumerate() {
            let l = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            error += (l - y[i]).powi(2);
        }
        let error = (error / px.len() as f32).sqrt();
        assert!(error < 2.0, "{w} x {h}: off by {error}");
    }
}

#[test]
fn a_frame_shorter_than_it_says_is_not_read() {
    let data = vec![0u8; 5104 * 3072];
    assert!(Raw::new(4080, 3072, 5104, RAW10, &data).is_some());
    assert!(Raw::new(4080, 3072, 5104, RAW10, &data[1..]).is_none());
    assert!(Raw::new(4080, 3072, 5099, RAW10, &data).is_none());
    assert!(Raw::new(2040, 1536, 2040, RAW8 | 3 << 8, &data).is_some());
    assert!(Raw::new(u32::MAX, u32::MAX, u32::MAX, RAW8, &data).is_none());
    assert!(Raw::new(2040, 1536, 2040, 7, &data).is_none());
    assert!(Raw::new(0, 0, 0, RAW8, &data).is_none());
}

#[test]
fn the_viewfinder_shows_a_scene_upright_in_the_photographs_colours() {
    // Seen upright: green at the top, red at the left below it, grey elsewhere. The sensor lies
    // a quarter to the left of that, so its picture has the top at its left side.
    let upright = |u: f32, v: f32| if v < 0.25 { [0.06, 0.30, 0.07] } else if u < 0.5 { [0.43, 0.04, 0.05] } else { [0.18; 3] };
    let (w, h) = (512usize, 384usize);
    let scene = |x: usize, y: usize| upright(1.0 - y as f32 / h as f32, x as f32 / w as f32);
    let s = Scene { width: w, height: h, ..plain(&scene) };
    // The preview: the high eight bits.
    let ten = s.expose();
    let eight: Vec<u8> = ten.chunks_exact(5).flat_map(|p| p[..4].to_vec()).collect();
    let raw = Raw::new(w as u32, h as u32, w as u32, RAW8 | s.order << 8, &eight).unwrap();
    let mut finder = Finder::default();
    let (fw, fh) = (150usize, 200usize);
    let mut px = vec![0u32; fw * fh];
    // Its idea of the light has settled.
    for _ in 0..80 {
        finder.draw(&raw, &s.shot, 1, &mut px, fw, fh);
    }
    let photo = decode(&take_in(&s.raw(&ten), &s.shot, finder.white().unwrap(), 1, "", 2).jpeg).2;
    for (u, v) in [(0.5f32, 0.1f32), (0.2, 0.6), (0.8, 0.6), (0.9, 0.95)] {
        let p = px[(v * fh as f32) as usize * fw + (u * fw as f32) as usize];
        let at = ((v * w as f32) as usize, ((1.0 - u) * h as f32) as usize);
        let q = photo[at.1 * w + at.0];
        for c in 0..3 {
            let (a, b) = ((p >> (16 - 8 * c) & 0xff) as i32, q[c] as i32);
            // (Eight bits of a dark, strong colour are coarse once the matrix has multiplied them.)
            assert!((a - b).abs() <= 22, "at {u}, {v}: the viewfinder has {p:06x}, the photograph {q:?}");
        }
    }
    // The front camera is a mirror: left and right change places.
    let mut mirror = vec![0u32; fw * fh];
    Finder::default().draw(&raw, &Shot { front: true, ..s.shot }, 1, &mut mirror, fw, fh);
    let red = |p: u32| (p >> 16 & 0xff) as i32 - (p >> 8 & 0xff) as i32 > 60;
    assert!(red(px[120 * fw + 30]) && !red(px[120 * fw + 120]));
    assert!(!red(mirror[120 * fw + 30]) && red(mirror[120 * fw + 120]));
}

#[test]
fn nearer_the_viewfinder_and_the_picture_show_the_same_middle() {
    // Rings about the middle, a colour in each quarter: nearer, the same place of the scene is twice as far from the middle.
    let (w, h) = (1024usize, 768usize);
    let scene = |x: usize, y: usize| {
        let (dx, dy) = (x as f32 / w as f32 - 0.5, y as f32 / h as f32 - 0.5);
        let v = 0.12 + 0.3 * ((dx.hypot(dy) * 14.0).sin() * 0.5 + 0.5);
        [v, v * if dx > 0.0 { 1.0 } else { 0.7 }, v * if dy > 0.0 { 1.0 } else { 0.6 }]
    };
    let s = Scene { width: w, height: h, ..plain(&scene) };
    let ten = s.expose();
    let raw = s.raw(&ten);
    assert_eq!(raw.part(1.0).data.len(), raw.data.len());
    let near = Shot { zoom: 2.0, ..s.shot };
    let (pw, ph, px) = decode(&take_in(&raw, &near, s.white, 0, "", 2).jpeg);
    assert_eq!((pw, ph), (512, 384));
    let (_, _, all) = decode(&take_in(&raw, &s.shot, s.white, 0, "", 2).jpeg);
    for (x, y) in [(60, 50), (256, 192), (400, 90), (470, 330)] {
        let (a, b) = (mean(&px, pw, x, y, 4), mean(&all, w, x + 256, y + 192, 4));
        assert!((0..3).all(|c| (a[c] - b[c]).abs() < 2.5), "{a:?} and {b:?}: a part has the shading of its place");
    }
    // And what says how it was taken: twice as near, and a lens twice as long.
    let jpeg = take_in(&raw, &near, s.white, 1, "", 1).jpeg;
    let tags = |id: u16| jpeg.windows(12).find(|e| e[..2] == id.to_le_bytes() && e[4..8] == [1, 0, 0, 0]).map(|e| u16::from_le_bytes([e[8], e[9]]));
    assert_eq!(tags(0xa405), Some(tuning(REAR).optics.focal_35 * 2));
    let (fw, fh) = (288usize, 384usize);
    let eight: Vec<u8> = (0..w * h).map(|i| ten[i / w * (w * 10 / 8) + i % w / 4 * 5 + i % 4]).collect();
    let small = Raw::new(w as u32, h as u32, w as u32, RAW8 | s.order << 8, &eight).unwrap();
    let mut seen = vec![0u32; fw * fh];
    let mut finder = Finder::default();
    finder.white = Some(s.white);
    finder.frames = 1;
    finder.draw(&small, &near, 1, &mut seen, fw, fh);
    for (u, v) in [(0.2f32, 0.3f32), (0.5, 0.5), (0.7, 0.8)] {
        let p = seen[(v * fh as f32) as usize * fw + (u * fw as f32) as usize];
        let q = mean(&px, pw, (v * pw as f32) as usize - 1, ((1.0 - u) * ph as f32) as usize - 1, 3);
        for c in 0..3 {
            assert!(((p >> (16 - 8 * c) & 0xff) as f32 - q[c]).abs() < 14.0, "at {u} {v}: {p:06x} and {q:?}");
        }
    }
}

#[test]
fn sixteen_at_once_are_what_one_at_a_time_would_be() {
    let mut dice = 9u32;
    let mut any = |n: u32| {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 8) % n
    };
    let curve: Vec<f32> = (0..=TONES).map(|i| 255.0 * (i as f32 / TONES as f32).powf(1.0 / 2.2)).collect();
    let tone = super::finder::Tone::of(&curve);
    for round in 0..2000 {
        // (at either end of what a gain and a matrix may be, too)
        let (p, q): ([u8; 32], [u8; 32]) = (std::array::from_fn(|_| any(256) as u8), std::array::from_fn(|_| any(256) as u8));
        let most = if round % 3 == 0 { 65_536 } else { 9_000 };
        let gains: [[u16; 16]; 3] = std::array::from_fn(|_| std::array::from_fn(|_| any(most) as u16));
        let m: [i16; 9] = std::array::from_fn(|_| any(5000) as i16 - 2000);
        let (mut a, mut b) = ([0u32; 16], [0u32; 16]);
        super::finder::lane(&p, &q, round & 1, [&gains[0], &gains[1], &gains[2]], &m, &tone, &mut a);
        super::finder::plainly(&p, &q, round & 1, [&gains[0], &gains[1], &gains[2]], &m, &tone, &mut b);
        assert_eq!(a, b, "round {round}");
    }
}

/// How long a picture of the viewfinder takes here (`--ignored --nocapture`): 720 by 960 of a frame of the Moto G Play's, near and as it is.
#[test]
#[ignore]
fn viewfinder_time() {
    let data: Vec<u8> = (0..2040 * 1536).map(|i| (20 + i * 7 % 180) as u8).collect();
    let raw = Raw::new(2040, 1536, 2040, RAW8 | 2 << 8, &data).unwrap();
    let mut px = vec![0u32; 720 * 960];
    for zoom in [1.0, 2.0, 4.0] {
        let shot = Shot { sensor: REAR, exposure_us: 16_000, gain: 512, front: false, zoom };
        let mut f = Finder::default();
        f.draw(&raw, &shot, 1, &mut px, 720, 960);
        let (mut paint, t) = (0.0, std::time::Instant::now());
        for _ in 0..60 {
            f.frames = 1;
            let t = std::time::Instant::now();
            f.draw(&raw, &shot, 1, &mut px, 720, 960);
            paint += t.elapsed().as_secs_f64() * 1000.0 / 60.0;
        }
        let _ = t;
        let t = std::time::Instant::now();
        let seen = color::estimate(&color::tiles(&raw, tuning(REAR)), tuning(REAR), 300.0);
        let white = t.elapsed();
        f.white = Some(White { ratio: (seen.ratio.0 * 1.2, seen.ratio.1), ..seen });
        let t = std::time::Instant::now();
        f.dress(&raw, tuning(REAR), 300.0, REAR);
        println!("{zoom}: {paint:.2} ms a picture, the light {white:?}, tables {:?}", t.elapsed());
    }
}

#[test]
fn a_picture_is_laid_anywhere_softly_and_small_ones_are_its_means() {
    let (w, h) = (64usize, 48usize);
    let px: Vec<u32> = (0..w * h).map(|i| 0xff00_0000 | ((i % w) * 4) as u32 * 0x01_0101).collect();
    let mut lay = Lay::default();
    // As it is: to the bit.
    let mut rows = 0;
    lay.lay(&px, (w, h), [0.0, 0.0, 64.0, 48.0], [0, 10, 64, 48], 0..1000, |y, row| {
        rows += 1;
        assert_eq!(row, &px[(y - 10) as usize * w..][..w]);
    });
    assert_eq!(rows, 48);
    // Twice as large, and only the rows that are asked for: a ramp stays a ramp.
    lay.lay(&px, (w, h), [16.0, 12.0, 32.0, 24.0], [-20, -20, 64, 48], 0..10, |y, row| {
        assert!((0..10).contains(&y));
        assert!(row.windows(2).all(|p| (p[1] & 0xff).wrapping_sub(p[0] & 0xff) <= 3), "{row:x?}");
        assert!((row[0] & 0xff).abs_diff(16 * 4) <= 2 && (row[63] & 0xff).abs_diff(47 * 4) <= 4, "{:x} {:x}", row[0], row[63]);
    });
    let (half, size) = stretch::halved(&px, (w, h));
    assert_eq!((size, half[5] & 0xff), ((32, 24), 42));
    // Out of focus: as light as before, and no step left.
    let mut soft: Vec<u32> = (0..w * h).map(|i| if i % w < 32 { 0xff00_0000 } else { 0xffff_ffff }).collect();
    stretch::blurred(&mut soft, (w, h), 5);
    let line: Vec<u32> = soft[10 * w..11 * w].iter().map(|p| p & 0xff).collect();
    assert!(line.windows(2).all(|p| p[1] >= p[0] && p[1] - p[0] <= 26), "{line:?}");
    assert!((line.iter().sum::<u32>() / 64).abs_diff(127) <= 2 && line[0] == 0 && line[63] == 255);
}

#[test]
fn every_picture_has_one_for_the_page_and_the_quick_one_is_no_mirror() {
    let scene = |x: usize, _: usize| [if x < 700 { 0.5 } else { 0.05 }, 0.2, 0.2];
    let s = Scene { width: 1536, height: 1152, ..plain(&scene) };
    let ten = s.expose();
    let p = take_in(&s.raw(&ten), &s.shot, s.white, 1, "2026:12:29 08:00:00", 1);
    let (w, h, view) = decode(&p.view);
    assert_eq!((w, h), (768, 576));
    assert!(view[100 * w + 40][0] > view[100 * w + 700][0] + 60);
    // The viewfinder's own: red at the left of a mirror is red at the right of the picture.
    let (fw, fh) = (720usize, 960usize);
    let px: Vec<u32> = (0..fw * fh).map(|i| if i % fw < 200 { 0xffd0_2020 } else { 0xff20_2020 }).collect();
    for front in [false, true] {
        let jpeg = quick(&px, fw, &Shot { front, ..s.shot }, 0, "2026:12:29 08:00:00");
        let (w, h, seen) = decode(&jpeg);
        assert_eq!((w, h), (fw, fh));
        let red = |x: usize| seen[500 * w + x][0] > 150;
        assert_eq!((red(50), red(670)), (!front, front));
        assert!(jpeg.windows(6).any(|b| b == b"Exif\0\0"));
    }
}
