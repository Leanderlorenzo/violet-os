//! The live picture: a preview frame drawn upright with the colours a photograph
//! of it would have, quickly enough for every frame.
//!
//! A 2 x 2 colour cell of the preview is one point, and there are about as many as the
//! viewfinder has pixels. The sensor lies on its side, so a line of cells is a column of the
//! picture: a line is turned into colours where it lies, one after another as they stand in memory, stretched to the
//! picture's height, mixed with the line beside it where the column falls between two, and sixteen
//! such columns are written at once, a cache line of each row of the picture.
use super::color::{self, Look, Tuning, White, COLUMNS, ROWS, TONES};
use super::raw::Raw;
use super::stretch::{mixed, steps, Places, Reach};
use super::{Shot, Turn};

/// Lines of cells that share their shading gains.
const BAND: usize = 8;
/// Frames between two looks at the colour of the light.
const EVERY: u32 = 6;
/// Cells worked out at once, and columns written at once.
const LANE: usize = 16;
const WRITES: usize = 16;

#[derive(Default)]
pub struct Finder {
    pub(super) white: Option<White>,
    pub(super) frames: u32,
    drawn: Option<Setting>,
    /// For every band the gains of red, green and blue along it, x 256, onto 0..=4095.
    gains: Vec<u16>,
    matrix: [i16; 9],
    tone: Tone,
    /// Two lines as colours and stretched, and which lines they are; the columns not written yet.
    lines: [(usize, Vec<u32>); 2],
    colours: Vec<u32>,
    block: Vec<u32>,
}
/// What the tables were made for.
#[derive(Clone, Copy, PartialEq)]
struct Setting {
    white: White,
    lux: i32,
    sensor: u32,
    size: (usize, usize),
}

/// The part of the frame that fills w x h upright, `zoom` times nearer: along the frame's lines, and across them; and whether
/// the picture's rows run along the frame's lines (it stands) or its columns do (it lies on its side).
fn reach(raw: &Raw, turn: Turn, mirrored: bool, zoom: f32, w: usize, h: usize) -> (Reach, Reach, bool) {
    let lies = turn & 1 == 1;
    let (across, down) = if lies { (raw.height, raw.width) } else { (raw.width, raw.height) };
    let scale = (w as f32 / across as f32).max(h as f32 / down as f32) * zoom.max(1.0);
    let (cu, cv) = (w as f32 / (across as f32 * scale), h as f32 / (down as f32 * scale));
    let (u, v) = ((0.5 - cu / 2.0, 0.5 + cu / 2.0), (0.5 - cv / 2.0, 0.5 + cv / 2.0));
    let back = |r: Reach| (1.0 - r.0, 1.0 - r.1);
    let u = if mirrored { back(u) } else { u };
    match turn & 3 {
        0 => (u, v, lies),
        1 => (v, back(u), lies),
        2 => (back(u), back(v), lies),
        _ => (back(v), u, lies),
    }
}
impl Finder {
    /// The colour of the light as last found.
    pub fn white(&self) -> Option<White> {
        self.white
    }
    /// Draw a RAW8 frame `w` by `h` into `px` (rows of `w`), filling it and cutting what is
    /// over; the front camera as a mirror shows it; `shot.zoom` times nearer.
    pub fn draw(&mut self, raw: &Raw, shot: &Shot, turn: Turn, px: &mut [u32], w: usize, h: usize) {
        let tuning = color::tuning(shot.sensor);
        let lux = color::lux_index(shot.exposure_us, shot.gain);
        if self.white.is_none() || self.frames % EVERY == 0 {
            let seen = color::estimate(&color::tiles(raw, tuning), tuning, lux);
            self.white = Some(self.white.map_or(seen, |w| w.towards(&seen, 0.25)));
        }
        self.frames = self.frames.wrapping_add(1);
        self.dress(raw, tuning, lux, shot.sensor);
        self.paint(raw, reach(raw, turn, shot.front, shot.zoom, w, h), px, w, h);
    }

    /// The tables for the light there is, if it is another one.
    pub(super) fn dress(&mut self, raw: &Raw, tuning: &Tuning, lux: f32, sensor: u32) {
        let white = self.white.unwrap_or(White::day(tuning));
        let setting = Setting { white, lux: (lux / 8.0) as i32, sensor, size: (raw.width / 2, raw.height / 2) };
        let same = |a: &Setting| {
            let near = |a: f32, b: f32| (a / b - 1.0).abs() < 0.004;
            Setting { white, ..*a } == setting && near(a.white.ratio.0, white.ratio.0) && near(a.white.ratio.1, white.ratio.1)
        };
        if self.drawn.as_ref().is_some_and(same) {
            return;
        }
        let look = color::look(tuning, &white, lux);
        let (across, down) = setting.size;
        self.gains.clear();
        self.gains.resize(down.div_ceil(BAND) * 3 * across, 0);
        let bands = self.gains.chunks_exact_mut(3 * across);
        for (band, gains) in bands.enumerate() {
            let v = ((band * BAND) as f32 + BAND as f32 / 2.0) / down as f32;
            let (red, rest) = gains.split_at_mut(across);
            let (green, blue) = rest.split_at_mut(across);
            // (of green the two samples are added up, so each counts half)
            along(&look, &[(0, look.gains[0])], v, red);
            along(&look, &[(1, look.gains[1] / 4.0), (2, look.gains[1] / 4.0)], v, green);
            along(&look, &[(3, look.gains[2])], v, blue);
        }
        self.matrix = look.matrix.map(|m| (m * 1024.0).round().clamp(-32768.0, 32767.0) as i16);
        self.tone = Tone::of(&look.tone);
        self.drawn = Some(setting);
    }

    fn paint(&mut self, raw: &Raw, (line, across, lies): (Reach, Reach, bool), px: &mut [u32], w: usize, h: usize) {
        let (cells_x, cells_y) = (raw.width / 2, raw.height / 2);
        // The side of the picture that runs along the frame's lines, and the other.
        let (long, short) = if lies { (h, w) } else { (w, h) };
        let at = Places::of(steps(line, long, cells_x));
        let (first, last) = (at.ends.0, at.ends.1 + 2);
        self.colours.resize(cells_x + 1, 0);
        for l in &mut self.lines {
            (l.0, l.1) = (usize::MAX, std::mem::take(&mut l.1));
            l.1.resize(long, 0);
        }
        self.block.resize(WRITES * long, 0);
        for (i, (cell, f)) in steps(across, short, cells_y).enumerate() {
            let next = (cell + 1).min(cells_y - 1);
            // One of the two is still here, whichever way the lines are gone through.
            if self.lines[0].0 == next || self.lines[1].0 == cell {
                self.lines.swap(0, 1);
            }
            for (k, y) in [cell, next].into_iter().enumerate() {
                if self.lines[k].0 == y {
                    continue;
                }
                self.colour(raw, y, first, last.min(cells_x));
                let (y_of, out) = &mut self.lines[k];
                *y_of = y;
                at.stretch(&self.colours[..cells_x + 1], out);
            }
            let (a, b) = (&self.lines[0].1[..long], &self.lines[1].1[..long]);
            let row = if lies { &mut self.block[i % WRITES * long..][..long] } else { &mut px[i * w..][..w] };
            mixed(a, b, f, row);
            if lies && (i % WRITES == WRITES - 1 || i == short - 1) {
                let from = i / WRITES * WRITES;
                turned(&self.block, long, i - from + 1, &mut px[..w * h], w, from);
            }
        }
    }

    /// Line `y` of cells, from `first` to `last`, as colours.
    fn colour(&mut self, raw: &Raw, y: usize, first: usize, last: usize) {
        let (ry, rx) = raw.red();
        let across = raw.width / 2;
        let line = |k: usize| &raw.data[(y * 2 + k) * raw.stride..][..raw.width];
        let (reds, blues) = (line(ry), line(ry ^ 1));
        let gains = &self.gains[y / BAND * 3 * across..][..3 * across];
        let (gr, rest) = gains.split_at(across);
        let (gg, gb) = rest.split_at(across);
        let m = self.matrix;
        let mut from = first / LANE * LANE;
        while from < last {
            let n = LANE.min(across - from);
            let whole = (n == LANE).then(|| {
                let gains = [gr, gg, gb].map(|g| <&[u16; LANE]>::try_from(&g[from..from + LANE]).unwrap());
                let two = |line: &'_ [u8]| -> [u8; 2 * LANE] { line[2 * from..2 * (from + LANE)].try_into().unwrap() };
                (two(reds), two(blues), gains)
            });
            if let Some((p, q, gains)) = whole {
                lane(&p, &q, rx, gains, &m, &self.tone, (&mut self.colours[from..from + LANE]).try_into().unwrap());
            } else {
                let (mut p, mut q, mut gains, mut out) = ([0u8; 2 * LANE], [0u8; 2 * LANE], [[0u16; LANE]; 3], [0u32; LANE]);
                p[..2 * n].copy_from_slice(&reds[2 * from..2 * (from + n)]);
                q[..2 * n].copy_from_slice(&blues[2 * from..2 * (from + n)]);
                for (own, g) in gains.iter_mut().zip([gr, gg, gb]) {
                    own[..n].copy_from_slice(&g[from..from + n]);
                }
                lane(&p, &q, rx, [&gains[0], &gains[1], &gains[2]], &m, &self.tone, &mut out);
                self.colours[from..from + n].copy_from_slice(&out[..n]);
            }
            from += LANE;
        }
        // The last cell has no next: it is its own.
        self.colours[across] = self.colours[across - 1];
    }
}

/// The tone curve as two times 64 straight pieces, for the dark end where it is steep (4 of 4096 long) and for all of it (64 long): where each begins, and where it ends.
#[derive(Clone)]
pub(super) struct Tone([[u8; 64]; 4]);
impl Default for Tone {
    fn default() -> Tone {
        Tone([[0; 64]; 4])
    }
}
impl Tone {
    pub(super) fn of(curve: &[f32]) -> Tone {
        let at = |i: usize| curve[i.min(curve.len() - 1)].round() as u8;
        Tone([std::array::from_fn(|i| at(4 * i)), std::array::from_fn(|i| at(4 * i + 4)), std::array::from_fn(|i| at(64 * i)), std::array::from_fn(|i| at(64 * i + 64))])
    }
    #[cfg(any(not(target_arch = "aarch64"), test))]
    fn at(&self, v: u16) -> u32 {
        let (table, i, over) = if v < 256 { (0, v >> 2, (v & 3) << 4) } else { (2, v >> 6, v & 63) };
        let (a, b) = (self.0[table][i as usize & 63] as u16, self.0[table + 1][i as usize & 63] as u16);
        ((a * (64 - over) + b * over + 32) >> 6) as u32
    }
}

/// Sixteen cells: their samples less black (of green the sum of two), times their gains, onto 0..=4095, through the matrix and
/// the tone curve. `p` is red's line of the frame, `q` blue's, and `rx` where red stands in its.
#[cfg(not(target_arch = "aarch64"))]
fn lane(p: &[u8; 2 * LANE], q: &[u8; 2 * LANE], rx: usize, gains: [&[u16; LANE]; 3], m: &[i16; 9], tone: &Tone, out: &mut [u32; LANE]) {
    plainly(p, q, rx, gains, m, tone, out)
}
#[cfg(any(not(target_arch = "aarch64"), test))]
pub(super) fn plainly(p: &[u8; 2 * LANE], q: &[u8; 2 * LANE], rx: usize, gains: [&[u16; LANE]; 3], m: &[i16; 9], tone: &Tone, out: &mut [u32; LANE]) {
    let less = |v: u8| v.saturating_sub(16) as u32;
    let most = TONES as i32 - 1;
    for (i, o) in out.iter_mut().enumerate() {
        let v = [less(p[2 * i + rx]), less(p[2 * i + (rx ^ 1)]) + less(q[2 * i + rx]), less(q[2 * i + (rx ^ 1)])];
        let c: [i32; 3] = std::array::from_fn(|k| ((v[k] * gains[k][i] as u32) >> 8).min(most as u32) as i32);
        let t = |k: usize| tone.at(((m[k] as i32 * c[0] + m[k + 1] as i32 * c[1] + m[k + 2] as i32 * c[2] + 512) >> 10).clamp(0, most) as u16);
        *o = 0xff00_0000 | t(0) << 16 | t(3) << 8 | t(6);
    }
}
/// The same, all sixteen at once (the test holds the two against each other).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(super) fn lane(p: &[u8; 2 * LANE], q: &[u8; 2 * LANE], rx: usize, gains: [&[u16; LANE]; 3], m: &[i16; 9], tone: &Tone, out: &mut [u32; LANE]) {
    use std::arch::aarch64::*;
    // Safety: every load and store is of a whole array, or of half of one of twice that size.
    unsafe {
        let (p, q, black) = (vld2q_u8(p.as_ptr()), vld2q_u8(q.as_ptr()), vdupq_n_u8(16));
        let (red, ga, gb, blue) = if rx == 0 { (p.0, p.1, q.0, q.1) } else { (p.1, p.0, q.1, q.0) };
        let less = |v| vqsubq_u8(v, black);
        let most = vdupq_n_u16(TONES as u16 - 1);
        let bright = |v: uint16x8_t, g: *const u16| {
            let g = vld1q_u16(g);
            let (low, high) = (vmull_u16(vget_low_u16(v), vget_low_u16(g)), vmull_high_u16(v, g));
            vreinterpretq_s16_u16(vminq_u16(vqshrn_high_n_u32::<8>(vqshrn_n_u32::<8>(low), high), most))
        };
        let (red, blue, ga, gb) = (less(red), less(blue), less(ga), less(gb));
        let half = |v: [uint16x8_t; 3], from: usize| {
            let c: [int16x8_t; 3] = [bright(v[0], gains[0].as_ptr().add(from)), bright(v[1], gains[1].as_ptr().add(from)), bright(v[2], gains[2].as_ptr().add(from))];
            let row = |k: usize| {
                let mut low = vmull_n_s16(vget_low_s16(c[0]), m[k]);
                low = vmlal_n_s16(low, vget_low_s16(c[1]), m[k + 1]);
                low = vmlal_n_s16(low, vget_low_s16(c[2]), m[k + 2]);
                let mut high = vmull_high_n_s16(c[0], m[k]);
                high = vmlal_high_n_s16(high, c[1], m[k + 1]);
                high = vmlal_high_n_s16(high, c[2], m[k + 2]);
                vminq_u16(vqrshrun_high_n_s32::<10>(vqrshrun_n_s32::<10>(low), high), most)
            };
            [row(0), row(3), row(6)]
        };
        let a = half([vmovl_u8(vget_low_u8(red)), vaddl_u8(vget_low_u8(ga), vget_low_u8(gb)), vmovl_u8(vget_low_u8(blue))], 0);
        let b = half([vmovl_high_u8(red), vaddl_high_u8(ga, gb), vmovl_high_u8(blue)], LANE / 2);
        let table = |k: usize| vld1q_u8_x4(tone.0[k].as_ptr());
        let (dark, dark_to, all, all_to) = (table(0), table(1), table(2), table(3));
        let toned = |a: uint16x8_t, b: uint16x8_t| {
            // Which piece it is in, how far along (of 64), and which of the two tables that is in.
            let coarse = vshrn_high_n_u16::<6>(vshrn_n_u16::<6>(a), b);
            let low = vuzp1q_u8(vreinterpretq_u8_u16(a), vreinterpretq_u8_u16(b));
            let is_dark = vcltq_u8(coarse, vdupq_n_u8(4));
            let i = vbslq_u8(is_dark, vshrq_n_u8::<2>(low), coarse);
            let over = vbslq_u8(is_dark, vandq_u8(vshlq_n_u8::<4>(low), vdupq_n_u8(48)), vandq_u8(low, vdupq_n_u8(63)));
            let from = vbslq_u8(is_dark, vqtbl4q_u8(dark, i), vqtbl4q_u8(all, i));
            let to = vbslq_u8(is_dark, vqtbl4q_u8(dark_to, i), vqtbl4q_u8(all_to, i));
            let rest = vsubq_u8(vdupq_n_u8(64), over);
            let low = vmlal_u8(vmull_u8(vget_low_u8(from), vget_low_u8(rest)), vget_low_u8(to), vget_low_u8(over));
            let high = vmlal_high_u8(vmull_high_u8(from, rest), to, over);
            vrshrn_high_n_u16::<6>(vrshrn_n_u16::<6>(low), high)
        };
        let colour = uint8x16x4_t(toned(a[2], b[2]), toned(a[1], b[1]), toned(a[0], b[0]), vdupq_n_u8(255));
        vst4q_u8(out.as_mut_ptr().cast(), colour);
    }
}

/// `n` columns, each `long`, written into rows of `w` from column `x` on.
fn turned(block: &[u32], long: usize, n: usize, px: &mut [u32], w: usize, x: usize) {
    if n < WRITES {
        for (y, row) in px.chunks_exact_mut(w).enumerate().take(long) {
            for k in 0..n {
                row[x + k] = block[k * long + y];
            }
        }
        return;
    }
    let columns: [&[u32]; WRITES] = std::array::from_fn(|k| &block[k * long..][..long]);
    for (y, row) in px.chunks_exact_mut(w).enumerate().take(long) {
        let out: &mut [u32; WRITES] = (&mut row[x..x + WRITES]).try_into().unwrap();
        for k in 0..WRITES {
            out[k] = columns[k][y];
        }
    }
}

/// The gains of one line of cells at height `v` (0..=1): the sum of some of the four shading meshes, each so many times.
fn along(look: &Look, parts: &[(usize, f32)], v: f32, out: &mut [u16]) {
    let scale = (TONES - 1) as f32 / 239.0 * 256.0;
    let v = v.clamp(0.0, 1.0) * (ROWS - 1) as f32;
    let j = (v as usize).min(ROWS - 2);
    let t = v - j as f32;
    let mut knots = [0f32; COLUMNS];
    for &(mesh, much) in parts {
        let mesh = &look.mesh[mesh];
        for (i, k) in knots.iter_mut().enumerate() {
            let own = if mesh.is_empty() { 1.0 } else { mesh[j * COLUMNS + i] * (1.0 - t) + mesh[(j + 1) * COLUMNS + i] * t };
            *k += own * much * scale;
        }
    }
    let step = (COLUMNS - 1) as f32 / out.len() as f32;
    for (x, o) in out.iter_mut().enumerate() {
        let at = (x as f32 + 0.5) * step;
        let i = (at as usize).min(COLUMNS - 2);
        *o = (knots[i] + (knots[i + 1] - knots[i]) * (at - i as f32)) as u16;
    }
}
