//! A raw frame to a picture, in strips: shading and white balance, dead pixels
//! and noise, demosaicing, colour, tone, colour noise, sharpness, JPEG. Each
//! strip is worked out from the raw lines around it alone, so strips run on
//! as many threads as the phone gives and join without a seam.
use super::color::{Look, Tuning, COLUMNS, ROWS, TONES};
use super::jpeg;
use super::raw::Raw;
use super::Thumb;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Lines of a strip, and the lines around it that its filters reach into.
const STRIP: usize = 128;
const AROUND: usize = 16;
/// Columns repeated at either side.
const SIDE: usize = 8;

/// How much a picture is smoothed and sharpened, from the sensor's gain.
#[derive(Clone, Copy)]
struct Care {
    /// Variance of a raw value v is `shot * v + read`.
    shot: f32,
    read: f32,
    /// How far neighbours are let in, in standard deviations squared, and how much.
    reach: f32,
    smooth: f32,
    /// How far a lone pixel may stand out of its neighbours, of their level.
    speck: f32,
    /// Colour differences closer than this (of 255) are taken for noise.
    colour: f32,
    sharpen: f32,
    core: f32,
}
impl Care {
    fn new(tuning: &Tuning, gain: f32) -> Care {
        let dark = (gain.log2() / 6.0).clamp(0.0, 1.0); // 0 at gain 1, 1 at 64
        Care {
            shot: tuning.shot.0 + tuning.shot.1 * gain,
            read: 4.0e-7 + 1.0e-7 * gain * gain,
            reach: 6.0 + 6.0 * dark,
            smooth: 0.45 + 0.5 * dark,
            speck: 0.15 * (1.0 - dark),
            colour: 5.0 + 22.0 * dark,
            sharpen: 1.0 - 0.65 * dark,
            core: 0.8 + 5.0 * dark,
        }
    }
}

/// The scratch of one thread: planes of `wide` (the picture and its sides) by a strip's lines.
struct Work {
    wide: usize,
    mosaic: Vec<f32>,
    gain: Vec<f32>,
    clean: Vec<f32>,
    green: Vec<f32>,
    /// Red or blue less green, where red or blue stands.
    diff: Vec<f32>,
    calm: Vec<f32>,
    luma: Vec<f32>,
    blur: Vec<f32>,
    cb: Vec<f32>,
    cr: Vec<f32>,
    half: Vec<f32>,
    spare: [Vec<f32>; 2],
}
impl Work {
    fn new(width: usize) -> Work {
        let wide = width + 2 * SIDE;
        let lines = STRIP + 2 * AROUND;
        let plane = || vec![0f32; wide * lines];
        let small = || vec![0f32; width / 2 * (lines / 2)];
        Work {
            wide,
            mosaic: plane(),
            gain: plane(),
            clean: plane(),
            green: plane(),
            diff: plane(),
            calm: plane(),
            luma: vec![0f32; width * lines],
            blur: vec![0f32; width * lines],
            cb: small(),
            cr: small(),
            half: small(),
            spare: [small(), small()],
        }
    }
}

/// Reflect a line number into 0..n without changing what colour it is.
fn reflect(y: isize, n: usize) -> usize {
    let last = n as isize - 1;
    (if y < 0 { -y } else if y > last { 2 * last - y } else { y }) as usize
}
/// Fill the columns either side the same way.
fn sides(line: &mut [f32], width: usize) {
    for i in 1..=SIDE {
        line[SIDE - i] = line[SIDE + i];
        line[SIDE + width - 1 + i] = line[SIDE + width - 1 - i];
    }
}

/// Develop `raw` and code it: the strips, top first, and a small picture (`shrinks`). `exposure_gain` is the sensor's analogue gain.
pub fn develop(raw: &Raw, tuning: &Tuning, look: &Look, gain: f32, tables: &jpeg::Tables, threads: usize) -> (Vec<Vec<u8>>, Thumb) {
    let care = Care::new(tuning, gain.max(1.0));
    let strips = raw.height.div_ceil(STRIP);
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<Vec<u8>>>> = Mutex::new((0..strips).map(|_| None).collect());
    let n = shrinks(raw.width);
    let small = Mutex::new(Thumb { width: raw.width / n, height: raw.height / n, pixels: vec![0; raw.width / n * (raw.height / n)] });
    let run = || {
        let mut work = Work::new(raw.width);
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= strips {
                return;
            }
            let (top, lines) = (i * STRIP, STRIP.min(raw.height - i * STRIP));
            work.strip(raw, look, &care, top, lines);
            let from = AROUND * raw.width;
            let from_half = AROUND / 2 * (raw.width / 2);
            let s = jpeg::Strip {
                width: raw.width,
                height: lines,
                y: &work.luma[from..][..lines * raw.width],
                cb: &work.cb[from_half..][..lines / 2 * (raw.width / 2)],
                cr: &work.cr[from_half..][..lines / 2 * (raw.width / 2)],
            };
            let coded = jpeg::strip(tables, &s, top, raw.height);
            thumb(&s, top, &mut small.lock().unwrap());
            done.lock().unwrap()[i] = Some(coded);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads.clamp(1, strips) {
            // A phone short of threads develops with the ones it has.
            let _ = std::thread::Builder::new().stack_size(256 << 10).spawn_scoped(scope, run);
        }
        run();
    });
    let coded = done.into_inner().unwrap().into_iter().map(|s| s.unwrap_or_default()).collect();
    (coded, small.into_inner().unwrap())
}

/// How much smaller than a picture `width` wide the one is that a page of the phone shows (the glass is 720 wide, the picture lies on its side).
fn shrinks(width: usize) -> usize {
    if width >= 2880 { 4 } else if width >= 1440 { 2 } else { 1 }
}
/// The strip's share of the small picture: the mean of each `n` x `n` pixels.
fn thumb(s: &jpeg::Strip, top: usize, out: &mut Thumb) {
    let n = shrinks(s.width);
    let half = n.div_ceil(2);
    let (area, area_half) = (1.0 / (n * n) as f32, 1.0 / (half * half) as f32);
    for y in 0..s.height / n {
        if top / n + y >= out.height {
            return;
        }
        for x in 0..out.width {
            let (mut l, mut cb, mut cr) = (0f32, 0f32, 0f32);
            for i in 0..n {
                l += s.y[(y * n + i) * s.width + x * n..][..n].iter().sum::<f32>();
            }
            for i in 0..half {
                let at = (y * n / 2 + i) * (s.width / 2) + x * n / 2;
                cb += s.cb[at..][..half].iter().sum::<f32>();
                cr += s.cr[at..][..half].iter().sum::<f32>();
            }
            let (l, cb, cr) = (l * area, cb * area_half - 128.0, cr * area_half - 128.0);
            let v = |v: f32| v.round().clamp(0.0, 255.0) as u32;
            let (r, g, b) = (v(l + 1.402 * cr), v(l - 0.344_136 * cb - 0.714_136 * cr), v(l + 1.772 * cb));
            out.pixels[(top / n + y) * out.width + x] = 0xff00_0000 | r << 16 | g << 8 | b;
        }
    }
}

impl Work {
    fn strip(&mut self, raw: &Raw, look: &Look, care: &Care, top: usize, lines: usize) {
        let rows = lines + 2 * AROUND;
        self.load(raw, look, top, rows);
        self.denoise(raw, care, rows);
        self.greens(raw, rows);
        self.settle(raw, rows);
        self.colours(raw, look, rows);
        self.chroma(raw.width, care, rows);
        self.sharpen(raw.width, care, rows);
    }

    /// The raw lines, each value times what its colour and place need. Line 0 is `AROUND` above the strip.
    fn load(&mut self, raw: &Raw, look: &Look, top: usize, rows: usize) {
        let (ry, rx) = raw.red();
        let (width, wide) = (raw.width, self.wide);
        let mut line = vec![0f32; width];
        for r in 0..rows {
            let y = reflect((top + r) as isize - AROUND as isize, raw.height);
            raw.line(y, &mut line);
            let red_row = y & 1 == ry;
            // What stands in the even and the odd columns: a shading mesh and a white balance.
            let kind = |x: usize| match (red_row, x & 1 == rx) {
                (true, true) => (0, look.gains[0]),
                (true, false) => (1, look.gains[1]),
                (false, true) => (2, look.gains[1]),
                (false, false) => (3, look.gains[2]),
            };
            let gain = &mut self.gain[r * wide..][..wide];
            for x in 0..2 {
                let (mesh, white) = kind(x);
                let v = (raw.lies.y + y) as f32 / (raw.lies.height - 1) as f32;
                across(&look.mesh[mesh], v, white, x, width, (raw.lies.x, raw.lies.width), &mut gain[SIDE..]);
            }
            sides(gain, width);
            let out = &mut self.mosaic[r * wide..][..wide];
            for ((o, v), g) in out[SIDE..].iter_mut().zip(&line).zip(&gain[SIDE..]) {
                *o = v * g;
            }
            sides(out, width);
        }
    }

    /// Dead pixels brought to their neighbours, and noise averaged with neighbours of
    /// the same colour that differ by no more than noise would.
    fn denoise(&mut self, raw: &Raw, care: &Care, rows: usize) {
        let wide = self.wide;
        let (reach, smooth) = (care.reach, care.smooth);
        for r in 0..rows {
            let out = &mut self.clean[r * wide..][..wide];
            if r < 2 || r >= rows - 2 {
                out.copy_from_slice(&self.mosaic[r * wide..][..wide]);
                continue;
            }
            let line = |d: usize| &self.mosaic[(r + d - 2) * wide..][..wide];
            let (up, mid, down) = (line(0), line(2), line(4));
            let gain = &self.gain[r * wide..][..wide];
            let n = wide - 4;
            let (up, mid, down, gain, out) = (&up[..n + 4], &mid[..n + 4], &down[..n + 4], &gain[..n + 4], &mut out[..n + 4]);
            for x in 2..n + 2 {
                let near = [up[x - 2], up[x], up[x + 2], mid[x - 2], mid[x + 2], down[x - 2], down[x], down[x + 2]];
                let (mut least, mut most) = (near[0], near[0]);
                for v in &near[1..] {
                    least = least.min(*v);
                    most = most.max(*v);
                }
                let g = gain[x];
                let level = ((least + most) * 0.5).max(0.0);
                let variance = g * (care.shot * level + g * care.read);
                let slack = 1.5 * variance.sqrt() + care.speck * level;
                let c = mid[x].min(most + slack).max(least - slack);
                let scale = 1.0 / (reach * variance);
                let (mut sum, mut weight) = (0f32, 0f32);
                for v in near {
                    let d = v - c;
                    let w = (1.0 - d * d * scale).max(0.0);
                    sum += w * d;
                    weight += w;
                }
                out[x] = c + smooth * sum / (1.0 + weight);
            }
            sides(out, raw.width);
        }
    }

    /// Green everywhere: along an edge, not across it (after Hamilton and Adams).
    /// Then what red or blue is above it where they stand.
    fn greens(&mut self, raw: &Raw, rows: usize) {
        let (ry, rx) = raw.red();
        let wide = self.wide;
        for r in 0..rows {
            // AROUND is even, so a strip's lines keep the picture's order.
            let red_row = r & 1 == ry;
            // Where this row's red or blue stands (SIDE is even).
            let first = if red_row { rx } else { rx ^ 1 };
            let line = |y: isize| {
                let y = y.clamp(0, rows as isize - 1) as usize;
                &self.clean[y * wide..][..wide]
            };
            let r = r as isize;
            // At the scratch's own edge the colour would be wrong; those lines are never used.
            let (a, b, c, d, e) = (line(r - 2), line(r - 1), line(r), line(r + 1), line(r + 2));
            let green = &mut self.green[r as usize * wide..][..wide];
            let diff = &mut self.diff[r as usize * wide..][..wide];
            green.copy_from_slice(c);
            diff.fill(0.0);
            let mut x = first + 2;
            while x < wide - 2 {
                let (left, right, up, down) = (c[x - 1], c[x + 1], b[x], d[x]);
                let bend_h = 2.0 * c[x] - c[x - 2] - c[x + 2];
                let bend_v = 2.0 * c[x] - a[x] - e[x];
                let steep_h = (left - right).abs() + bend_h.abs();
                let steep_v = (up - down).abs() + bend_v.abs();
                let (h, v) = ((left + right) * 0.5 + bend_h * 0.25, (up + down) * 0.5 + bend_v * 0.25);
                // Each way counts as its steepness is small, squared: a clear edge decides alone.
                let (wh, wv) = (steep_v * steep_v + 1.0e-7, steep_h * steep_h + 1.0e-7);
                let g = (h * wh + v * wv) / (wh + wv);
                // Never outside what stands around it by more than half its range.
                let (least, most) = (left.min(right).min(up).min(down), left.max(right).max(up).max(down));
                let room = (most - least) * 0.5;
                let g = g.max(least - room).min(most + room);
                green[x] = g;
                diff[x] = c[x] - g;
                x += 2;
            }
        }
    }

    /// At an edge a red or blue less green may be far off, and would show as a coloured
    /// fringe: take the middle one of it and the four nearest of its kind.
    fn settle(&mut self, raw: &Raw, rows: usize) {
        let (ry, rx) = raw.red();
        let wide = self.wide;
        for r in 0..rows {
            let out = &mut self.calm[r * wide..][..wide];
            let line = |y: usize| &self.diff[y * wide..][..wide];
            if r < 2 || r >= rows - 2 {
                out.copy_from_slice(line(r));
                continue;
            }
            out.fill(0.0);
            let (up, mid, down) = (line(r - 2), line(r), line(r + 2));
            let first = if r & 1 == ry { rx } else { rx ^ 1 };
            let mut x = first + 2;
            while x < wide - 2 {
                let (a, b, c, d, e) = (up[x], mid[x - 2], mid[x], mid[x + 2], down[x]);
                // The middle of five: what is left when the least and the most of each four go.
                let (a, b) = (a.min(b), a.max(b));
                let (d, e) = (d.min(e), d.max(e));
                let (a, d) = (a.max(d), b.min(e));
                let (a, d) = (a.min(d), a.max(d));
                out[x] = c.max(a).min(d);
                x += 2;
            }
        }
    }

    /// Red and blue from the greens, sRGB and the tone curve; brightness, and colour at half size.
    fn colours(&mut self, raw: &Raw, look: &Look, rows: usize) {
        let (ry, rx) = raw.red();
        let (width, wide) = (raw.width, self.wide);
        let m = &look.matrix;
        let tone = &look.tone[..TONES + 1];
        self.cb[..width / 2 * (rows / 2)].fill(0.0);
        self.cr[..width / 2 * (rows / 2)].fill(0.0);
        for r in 1..rows - 1 {
            let red_row = r & 1 == ry;
            let line = |y: usize| &self.calm[y * wide..][..wide];
            let (up, mid, down) = (line(r - 1), line(r), line(r + 1));
            let green = &self.green[r * wide..][..wide];
            let luma = &mut self.luma[r * width..][..width];
            let half = r / 2 * (width / 2);
            let (cb, cr) = (&mut self.cb[half..][..width / 2], &mut self.cr[half..][..width / 2]);
            for x in 0..width {
                let s = x + SIDE;
                // This row's own colour (red in red's rows) and the other's, less green.
                let (own, other) = if (x & 1 == rx) == red_row {
                    (mid[s], (up[s - 1] + up[s + 1] + down[s - 1] + down[s + 1]) * 0.25)
                } else {
                    ((mid[s - 1] + mid[s + 1]) * 0.5, (up[s] + down[s]) * 0.5)
                };
                let (dr, db) = if red_row { (own, other) } else { (other, own) };
                let g = green[s];
                let v = [(g + dr).clamp(0.0, 1.0), g.clamp(0.0, 1.0), (g + db).clamp(0.0, 1.0)];
                let out = |i: usize| {
                    let v = m[i] * v[0] + m[i + 1] * v[1] + m[i + 2] * v[2];
                    tone[(v.clamp(0.0, 1.0) * TONES as f32 + 0.5) as usize]
                };
                let (r, g, b) = (out(0), out(3), out(6));
                let l = 0.299 * r + 0.587 * g + 0.114 * b;
                luma[x] = l;
                cb[x / 2] += (b - l) * (0.564_334 * 0.25);
                cr[x / 2] += (r - l) * (0.713_267 * 0.25);
            }
        }
    }

    /// Colour noise is coarse and ugly, and the eye sees little fine colour: average each
    /// colour with those around it that are alike in colour and brightness, near then further.
    fn chroma(&mut self, width: usize, care: &Care, rows: usize) {
        let (w, h) = (width / 2, rows / 2);
        for y in 0..h {
            for x in 0..w {
                let at = y * 2 * width + x * 2;
                self.half[y * w + x] = (self.luma[at] + self.luma[at + 1] + self.luma[at + width] + self.luma[at + width + 1]) * 0.25;
            }
        }
        let alike = 1.0 / (care.colour * care.colour);
        let bright = 1.0 / (4.0 * care.colour * care.colour + 200.0);
        for step in [1usize, 2] {
            for y in 0..h {
                let lines = [y.saturating_sub(step), y, (y + step).min(h - 1)].map(|y| y * w);
                let (out_b, out_r) = self.spare.split_at_mut(1);
                let (out_b, out_r) = (&mut out_b[0][y * w..][..w], &mut out_r[0][y * w..][..w]);
                for x in 0..w {
                    let at = y * w + x;
                    let (cb, cr, l) = (self.cb[at], self.cr[at], self.half[at]);
                    let columns = [x.saturating_sub(step), x, (x + step).min(w - 1)];
                    let (mut sb, mut sr, mut weight) = (0f32, 0f32, 0f32);
                    for line in lines {
                        for column in columns {
                            let at = line + column;
                            let (db, dr, dl) = (self.cb[at] - cb, self.cr[at] - cr, self.half[at] - l);
                            let k = (1.0 - (db * db + dr * dr) * alike).max(0.0) * (1.0 - dl * dl * bright).max(0.0);
                            sb += db * k;
                            sr += dr * k;
                            weight += k;
                        }
                    }
                    out_b[x] = cb + sb / weight;
                    out_r[x] = cr + sr / weight;
                }
            }
            std::mem::swap(&mut self.cb, &mut self.spare[0]);
            std::mem::swap(&mut self.cr, &mut self.spare[1]);
        }
        for v in self.cb[..w * h].iter_mut().chain(self.cr[..w * h].iter_mut()) {
            *v += 128.0;
        }
    }

    /// Bring out fine detail that stands above the noise.
    fn sharpen(&mut self, width: usize, care: &Care, rows: usize) {
        // Across, then down: 1 4 6 4 1.
        for r in 0..rows {
            let line = &self.luma[r * width..][..width];
            let out = &mut self.blur[r * width..][..width];
            for x in 2..width - 2 {
                out[x] = (line[x - 2] + line[x + 2] + 4.0 * (line[x - 1] + line[x + 1]) + 6.0 * line[x]) * (1.0 / 16.0);
            }
            (out[0], out[1], out[width - 2], out[width - 1]) = (line[0], line[1], line[width - 2], line[width - 1]);
        }
        for r in AROUND..rows - AROUND {
            let line = |d: usize| &self.blur[(r + d - 2) * width..][..width];
            let (a, b, c, d, e) = (line(0), line(1), line(2), line(3), line(4));
            let luma = &mut self.luma[r * width..][..width];
            for x in 0..width {
                let soft = (a[x] + e[x] + 4.0 * (b[x] + d[x]) + 6.0 * c[x]) * (1.0 / 16.0);
                let fine = luma[x] - soft;
                let above = (fine.abs() - care.core).max(0.0).min(20.0);
                luma[x] = (luma[x] + care.sharpen * above.copysign(fine)).clamp(0.0, 255.0);
            }
        }
    }
}

/// One line's gains for the columns `first`, `first + 2`, ...: a mesh at height `v` (0..=1), times `white`. The line begins at
/// column `left` of a frame `whole` wide.
fn across(mesh: &[f32], v: f32, white: f32, first: usize, width: usize, (left, whole): (usize, usize), out: &mut [f32]) {
    if mesh.is_empty() {
        out[..width].iter_mut().skip(first).step_by(2).for_each(|g| *g = white);
        return;
    }
    let v = v * (ROWS - 1) as f32;
    let j = (v as usize).min(ROWS - 2);
    let t = v - j as f32;
    let knots: [f32; COLUMNS] = std::array::from_fn(|i| (mesh[j * COLUMNS + i] * (1.0 - t) + mesh[(j + 1) * COLUMNS + i] * t) * white);
    let scale = (COLUMNS - 1) as f32 / (whole - 1) as f32;
    let mut x = first;
    while x < width {
        let at = (left + x) as f32 * scale;
        let i = (at as usize).min(COLUMNS - 2);
        out[x] = knots[i] + (knots[i + 1] - knots[i]) * (at - i as f32);
        x += 2;
    }
}
