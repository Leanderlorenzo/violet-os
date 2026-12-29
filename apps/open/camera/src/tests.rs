//! The Camera run by hand: a finger, sixty pictures a second, and what is on the glass. `SHEETS=DIR` writes what a movement looks like.
use super::*;
use crate::place::{self as at, FOOT, HIGH, TOP};
use crate::view::{Key, Page};
use std::sync::mpsc::Receiver;
use violet::{Canvas, H, W};

/// A drawn scene in the live picture's size: a low sun over hills, water, somebody's lamp. `warm` tells two cameras apart.
pub fn scene(warm: bool, w: usize, h: usize) -> Vec<u32> {
    let mut px = vec![0xff00_0000u32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let hill = |base: f32, high: f32, k: f32, p: f32| base - high * ((u * k + p).sin() * 0.5 + (u * k * 2.3 + p * 1.7).sin() * 0.25);
            let sun = ((u - 0.68).hypot((v - 0.30) * 1.33) / 0.075).min(9.0);
            let sky = [150.0 + 90.0 * v, 170.0 + 40.0 * v, 205.0 - 40.0 * v];
            let mut c = [0, 1, 2].map(|i| sky[i] + [90.0, 60.0, 10.0][i] / (1.0 + sun * sun * 0.6));
            if sun < 1.0 {
                c = [255.0, 246.0, 226.0];
            }
            for (base, high, k, p, tone) in [(0.46, 0.05, 5.0, 0.4, [112.0, 128.0, 150.0]), (0.53, 0.07, 3.6, 2.0, [70.0, 92.0, 104.0]), (0.62, 0.05, 6.4, 4.1, [38.0, 58.0, 60.0])] {
                if v > hill(base, high, k, p) {
                    c = tone;
                }
            }
            if v > 0.66 {
                let wave = ((v * 260.0).sin() * 6.0 + (u * 40.0 + v * 90.0).sin() * 5.0) * (v - 0.6);
                let glint = 90.0 * (-((u - 0.68) / (0.03 + 0.25 * (v - 0.66))).powi(2)).exp();
                c = [84.0 + wave * 4.0 + glint, 108.0 + wave * 4.0 + glint * 0.8, 128.0 + wave * 4.0 + glint * 0.5];
            }
            // Somebody stands there, with a lamp.
            let (bx, by) = ((u - 0.30) / 0.062, (v - 0.77) / 0.115);
            if bx * bx + by * by < 1.0 || ((u - 0.30) / 0.03).powi(2) + ((v - 0.625) / 0.027).powi(2) < 1.0 {
                c = [26.0, 28.0, 32.0];
            }
            if !warm {
                c = [c[2] * 0.86, c[1] * 0.92, c[0] * 1.02];
            }
            let v = c.map(|v| v.clamp(0.0, 255.0) as u32);
            px[y * w + x] = 0xff00_0000 | v[0] << 16 | v[1] << 8 | v[2];
        }
    }
    px
}

/// The Camera on a glass of its own, at its own time.
pub struct Glass {
    pub view: View,
    pub cv: Canvas,
    pub asked: Receiver<Wish>,
    pub at: Instant,
    pub us: u64,
    n: u32,
    live: Option<Vec<u32>>,
    /// The camera gives nothing now.
    dark: bool,
    pub shown: Vec<Option<violet::Rect>>,
}
impl Glass {
    pub fn new(names: &[&str]) -> Glass {
        fp::look::wear(fp::look::settings_from(&[("form", "studio"), ("theme", "studio"), ("seam", "4")]));
        let (ask, asked) = channel();
        let mut view = View::new(names.iter().map(|n| n.to_string()).collect(), ask);
        view.today = "2026:12:29".into();
        Glass { view, cv: Canvas::new(W, H), asked, at: Instant::now(), us: 1_000_000, n: 0, live: None, dark: false, shown: vec![] }
    }
    /// The camera sees this, thirty times a second.
    pub fn sees(mut self, px: Vec<u32>) -> Glass {
        self.live = Some(px);
        self.runs(40);
        self
    }
    /// One picture on.
    pub fn goes(&mut self) {
        self.n += 1;
        self.at += Duration::from_nanos(16_666_667);
        self.us += 16_667;
        violet::frame::stands_at(Some(self.at));
        if let Some(px) = self.live.as_ref().filter(|_| self.n % 2 == 0 && !self.dark && self.view.wants_camera()) {
            self.view.live.clone_from(px);
            let front = self.view.front;
            self.view.sees(front);
        }
        // (what the library would read)
        let wishes: Vec<Wish> = self.asked.try_iter().collect();
        for w in wishes {
            match w {
                Wish::Tile(n) => self.view.tile(n.clone(), Some(drawn(&n, 240, 320))),
                Wish::View(n) => self.view.view(n.clone(), Some(drawn(&n, 720, 960)), "2026:12:29 08:12:00".into()),
                Wish::More(n, all) => self.view.more(n.clone(), all, Some(drawn(&n, 1440, 1920))),
            }
        }
        let area = self.view.frame(&mut self.cv, self.at);
        self.shown.push(area);
    }
    pub fn runs(&mut self, n: usize) {
        (0..n).for_each(|_| self.goes());
    }
    pub fn down(&mut self, x: f32, y: f32) {
        self.view.down(x, y, self.us, self.at);
    }
    pub fn moves(&mut self, x: f32, y: f32) {
        self.view.moved(x, y, self.us);
    }
    pub fn up(&mut self) {
        self.view.up(self.us, self.at);
    }
    pub fn tap(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.runs(3);
        self.up();
    }
    /// A finger goes from one place to another in so many pictures, and lifts.
    pub fn swipes(&mut self, from: (f32, f32), to: (f32, f32), n: usize) {
        self.down(from.0, from.1);
        for i in 1..=n {
            let k = i as f32 / n as f32;
            self.goes();
            self.moves(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        }
        self.up();
    }
    /// The frame is taken: as shoot() would tell it.
    pub fn held(&mut self, name: &str) {
        assert!(matches!(self.view.does.pop(), Some(Do::Shoot(_))), "the shutter asked for a picture");
        self.view.held(name.into());
    }
}
impl Drop for Glass {
    fn drop(&mut self) {
        violet::frame::stands_at(None);
    }
}
/// A picture that is told from the others by its light.
pub fn drawn(name: &str, w: usize, h: usize) -> Pixels {
    let n = name.bytes().map(u32::from).sum::<u32>();
    let mut px = scene(n % 2 == 0, w, h);
    let k = 150 + (n * 37 % 100);
    px.iter_mut().for_each(|p| *p = 0xff00_0000 | (*p & 0xff00ff) * k >> 8 & 0xff00ff | (*p & 0xff00) * k >> 8 & 0xff00);
    Pixels { width: w, height: h, px }
}

/// Pictures of a movement beside each other, as SHEETS/NAME.ppm: `size` times smaller.
pub struct Sheet {
    dir: Option<String>,
    name: String,
    across: usize,
    cells: Vec<Vec<u32>>,
}
const SMALL: usize = 2;
impl Sheet {
    pub fn new(name: &str, across: usize) -> Sheet {
        Sheet { dir: std::env::var("SHEETS").ok(), name: name.into(), across, cells: vec![] }
    }
    pub fn add(&mut self, g: &Glass) {
        if self.dir.is_some() {
            let (w, h) = (W / SMALL, H / SMALL);
            let mean = |x: usize, y: usize| {
                let p = |i: usize| g.cv.px[(y * SMALL + i / SMALL) * W + x * SMALL + i % SMALL];
                let c = |s: u32| (0..SMALL * SMALL).map(|i| p(i) >> s & 0xff).sum::<u32>() / (SMALL * SMALL) as u32;
                c(16) << 16 | c(8) << 8 | c(0)
            };
            self.cells.push((0..w * h).map(|i| mean(i % w, i / w)).collect());
        }
    }
    pub fn film(&mut self, g: &mut Glass, n: usize, every: usize) {
        for i in 0..n {
            g.goes();
            if i % every == 0 {
                self.add(g);
            }
        }
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        let Some(dir) = &self.dir else { return };
        let (w, h, gap) = (W / SMALL, H / SMALL, 12);
        let (across, down) = (self.across.min(self.cells.len().max(1)), self.cells.len().div_ceil(self.across));
        let (sw, sh) = (across * (w + gap) + gap, down * (h + gap) + gap);
        let mut out = vec![0x70u8; sw * sh * 3];
        for (i, cell) in self.cells.iter().enumerate() {
            let (cx, cy) = (gap + i % across * (w + gap), gap + i / across * (h + gap));
            for (k, p) in cell.iter().enumerate() {
                let o = ((cy + k / w) * sw + cx + k % w) * 3;
                out[o..o + 3].copy_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
            }
        }
        let mut file = format!("P6 {sw} {sh} 255\n").into_bytes();
        file.extend(out);
        let _ = std::fs::write(format!("{dir}/{}.ppm", self.name), file);
    }
}

fn worn() -> std::sync::MutexGuard<'static, ()> {
    fp::look::hold_worn()
}

#[test]
fn sheets() {
    let _worn = worn();
    let names = ["IMG_9.jpg", "IMG_8.jpg", "IMG_7.jpg", "IMG_6.jpg", "IMG_5.jpg", "IMG_4.jpg", "IMG_3.jpg", "IMG_2.jpg"];
    let glass = || Glass::new(&names).sees(scene(true, LIVE.0, LIVE.1));
    {
        // How it stands: alone, with a tray, thirds and a timer, a place touched and made lighter, near.
        let mut s = Sheet::new("rests", 6);
        let mut g = Glass::new(&[]).sees(scene(true, LIVE.0, LIVE.1));
        s.add(&g);
        let mut g = glass();
        s.add(&g);
        g.swipes((180.0, at::GAP_Y), (180.0, at::GAP_Y - 60.0), 8);
        g.runs(40);
        g.tap(230.0, at::GAP_Y);
        g.tap(120.0, at::GAP_Y);
        g.runs(30);
        s.add(&g);
        g.tap(180.0, 300.0);
        g.runs(40);
        s.add(&g);
        g.tap(244.0, 210.0);
        g.runs(10);
        g.view.looks(1);
        g.down(244.0, 240.0);
        for i in 0..12 {
            g.goes();
            g.moves(244.0, 240.0 - 4.0 * i as f32);
        }
        g.runs(10);
        s.add(&g);
        g.up();
        g.tap(180.0, at::NEAR_Y);
        g.runs(40);
        s.add(&g);
    }
    {
        let mut s = Sheet::new("taken", 12);
        let mut g = glass();
        g.down(180.0, at::ROW_Y);
        g.goes();
        s.add(&g);
        g.runs(3);
        g.held("IMG_A.jpg");
        g.up();
        s.film(&mut g, 24, 1);
    }
    {
        let mut s = Sheet::new("opens", 12);
        let mut g = glass();
        g.tap(at::LEFT, at::ROW_Y);
        s.film(&mut g, 24, 2);
        g.tap(180.0, at::ROW_Y);
        s.film(&mut g, 24, 2);
    }
    {
        let mut s = Sheet::new("round", 12);
        let mut g = glass();
        g.tap(at::RIGHT, at::ROW_Y);
        g.dark = true;
        s.film(&mut g, 20, 2);
        (g.dark, g.live) = (false, Some(scene(false, LIVE.0, LIVE.1)));
        s.film(&mut g, 28, 2);
    }
    {
        let mut s = Sheet::new("next", 12);
        let mut g = glass();
        g.tap(at::LEFT, at::ROW_Y);
        g.runs(60);
        g.down(300.0, 300.0);
        for i in 1..=10 {
            g.goes();
            g.moves(300.0 - 18.0 * i as f32, 300.0);
            s.add(&g);
        }
        g.up();
        s.film(&mut g, 14, 1);
    }
    {
        let mut s = Sheet::new("thrown", 12);
        let mut g = glass();
        g.tap(at::LEFT, at::ROW_Y);
        g.runs(60);
        g.tap(at::RIGHT, at::ROW_Y);
        s.film(&mut g, 24, 2);
        g.runs(30);
        g.tap(at::RIGHT, at::ROW_Y);
        s.film(&mut g, 24, 2);
    }
    {
        let mut s = Sheet::new("all", 12);
        let mut g = glass();
        g.tap(at::LEFT, at::ROW_Y);
        g.runs(60);
        g.tap(at::LEFT, at::ROW_Y);
        s.film(&mut g, 24, 2);
        g.runs(20);
        g.tap(180.0, 230.0);
        s.film(&mut g, 24, 2);
    }
    {
        let mut s = Sheet::new("pulled", 12);
        let mut g = glass();
        g.tap(at::LEFT, at::ROW_Y);
        g.runs(60);
        g.down(180.0, 200.0);
        for i in 1..=12 {
            g.goes();
            g.moves(180.0 - 3.0 * i as f32, 200.0 + 14.0 * i as f32);
            if i % 2 == 0 {
                s.add(&g);
            }
        }
        g.up();
        s.film(&mut g, 36, 2);
    }
    {
        let mut s = Sheet::new("tray", 12);
        let mut g = glass();
        g.tap(180.0, at::GAP_Y);
        s.film(&mut g, 24, 1);
        g.tap(120.0, at::GAP_Y);
        g.runs(20);
        g.tap(180.0, 300.0);
        s.film(&mut g, 24, 2);
    }
    {
        let mut s = Sheet::new("counts", 12);
        let mut g = glass();
        g.view.timer = 3;
        g.tap(180.0, at::ROW_Y);
        s.film(&mut g, 24, 2);
        g.runs(120);
        s.film(&mut g, 48, 4);
    }
    let _ = (FOOT, HIGH, TOP, Key::Near, Page::Live);
}
