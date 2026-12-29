//! A picture drawn at any size and place, softly between its pixels: line by line, each stretched along
//! and mixed with the next. The viewfinder (finder.rs) is drawn so out of the camera's lines, and a picture that
//! moves over the glass (`Lay`) out of its own.
/// Along one side of a picture: where in its source, 0..1, its first and its last pixel's outer edge lie.
pub(super) type Reach = (f32, f32);
/// For each of `n` pixels along `r`: the cell before its middle, and how far it is towards the next, of 256.
pub(super) fn steps(r: Reach, n: usize, cells: usize) -> impl Iterator<Item = (usize, u32)> {
    let (from, step) = (r.0 * cells as f32, (r.1 - r.0) * cells as f32 / n as f32);
    (0..n).map(move |i| {
        let at = (from + (i as f32 + 0.5) * step - 0.5).clamp(0.0, (cells - 1) as f32 - 0.004);
        (at as usize, ((at - at.floor()) * 256.0) as u32)
    })
}
/// `a` and so much of `b`, of 256.
#[inline(always)]
fn between(a: u32, b: u32, f: u32) -> u32 {
    let (ga, gb) = (a >> 8 & 0xff, b >> 8 & 0xff);
    let rb = ((a & 0xff00ff) * (256 - f) + (b & 0xff00ff) * f) >> 8 & 0xff00ff;
    0xff00_0000 | rb | (ga * (256 - f) + gb * f) & 0xff00
}

/// Where a stretched line's pixels lie: the cell each begins in, and what is taken of that and of the next (of 128, four bytes each).
#[derive(Default)]
pub(super) struct Places {
    cells: Vec<u32>,
    much: Vec<u64>,
    /// The first and the last of the cells, whichever way they go.
    pub(super) ends: (usize, usize),
}
impl Places {
    pub(super) fn of(steps: impl Iterator<Item = (usize, u32)>) -> Places {
        let (cells, much) = steps.map(|(c, f)| (c as u32, (128 - (f / 2) as u64) * 0x0101_0101 | (f / 2) as u64 * 0x0101_0101_0000_0000)).unzip();
        let cells: Vec<u32> = cells;
        let ends = (cells.iter().min().map_or(0, |&c| c as usize), cells.iter().max().map_or(0, |&c| c as usize));
        Places { cells, much, ends }
    }
    /// The line `from`, which is one longer than its cells, stretched.
    pub(super) fn stretch(&self, from: &[u32], out: &mut [u32]) {
        let n = out.len().min(self.cells.len()).min(self.much.len());
        assert!(self.ends.1 + 1 < from.len());
        let (cells, much, out) = (&self.cells[..n], &self.much[..n], &mut out[..n]);
        #[cfg(target_arch = "aarch64")]
        {
            use std::arch::aarch64::*;
            // Safety: a cell and its next lie in `from` (just looked at), and `out` is written by whole pieces of two.
            unsafe {
                let one = |c: u32, m: &u64| vmull_u8(vld1_u8(from.as_ptr().add(c as usize).cast()), vld1_u8((m as *const u64).cast()));
                for ((o, c), m) in out.chunks_exact_mut(2).zip(cells.chunks_exact(2)).zip(much.chunks_exact(2)) {
                    let (a, b) = (vreinterpretq_u64_u16(one(c[0], &m[0])), vreinterpretq_u64_u16(one(c[1], &m[1])));
                    let sum = vaddq_u16(vreinterpretq_u16_u64(vzip1q_u64(a, b)), vreinterpretq_u16_u64(vzip2q_u64(a, b)));
                    vst1_u8(o.as_mut_ptr().cast(), vrshrn_n_u16::<7>(sum));
                }
            }
        }
        let done = if cfg!(target_arch = "aarch64") { n / 2 * 2 } else { 0 };
        for i in done..n {
            let c = cells[i] as usize;
            out[i] = between(from[c], from[c + 1], (much[i] >> 32 & 0xff) as u32 * 2);
        }
    }
}
/// Two lines mixed: `a`, and so much of `b`, of 256.
pub(super) fn mixed(a: &[u32], b: &[u32], f: u32, out: &mut [u32]) {
    let n = out.len().min(a.len()).min(b.len());
    let (a, b, out) = (&a[..n], &b[..n], &mut out[..n]);
    if f < 4 {
        return out.copy_from_slice(a);
    }
    #[cfg(target_arch = "aarch64")]
    let done = {
        use std::arch::aarch64::*;
        let (pa, pb) = (vdupq(128 - f / 2), vdupq(f / 2));
        #[inline(always)]
        fn vdupq(v: u32) -> uint8x16_t {
            // Safety: every processor of this architecture has it.
            unsafe { vdupq_n_u8(v as u8) }
        }
        // Safety: whole pieces of four within the slices.
        unsafe {
            for i in (0..n / 4).map(|i| i * 4) {
                let (va, vb) = (vld1q_u8(a.as_ptr().add(i).cast()), vld1q_u8(b.as_ptr().add(i).cast()));
                let low = vmlal_u8(vmull_u8(vget_low_u8(va), vget_low_u8(pa)), vget_low_u8(vb), vget_low_u8(pb));
                let high = vmlal_high_u8(vmull_high_u8(va, pa), vb, pb);
                vst1q_u8(out.as_mut_ptr().add(i).cast(), vrshrn_high_n_u16::<7>(vrshrn_n_u16::<7>(low), high));
            }
        }
        n / 4 * 4
    };
    #[cfg(not(target_arch = "aarch64"))]
    let done = 0;
    for i in done..n {
        out[i] = between(a[i], b[i], f);
    }
}


/// Draws pictures, and keeps the two lines it works on.
#[derive(Default)]
pub struct Lay {
    lines: [(usize, Vec<u32>); 2],
    row: Vec<u32>,
}
impl Lay {
    /// The part `part` (left, top, width, height, in its own pixels) of a picture `size` wide and high, drawn onto `to` (left, top,
    /// width, height of the glass, whole pixels): `put` gets each row that lies between `rows`, its number first. Smaller than
    /// half its size it would shimmer: take a smaller one of the same picture then (`halved`).
    pub fn lay(&mut self, px: &[u32], size: (usize, usize), part: [f32; 4], to: [i32; 4], rows: std::ops::Range<i32>, mut put: impl FnMut(i32, &[u32])) {
        let (w, h) = size;
        let [x, y, wide, high] = part;
        let [_, top, across, down] = to;
        if across <= 0 || down <= 0 || w < 2 || h < 2 || px.len() < w * h {
            return;
        }
        let n = across as usize;
        let at = Places::of(steps((x / w as f32, (x + wide) / w as f32), n, w));
        for l in &mut self.lines {
            l.0 = usize::MAX;
            l.1.resize(n, 0);
        }
        self.row.resize(n, 0);
        let all = steps((y / h as f32, (y + high) / h as f32), down as usize, h);
        for (i, (line, f)) in all.enumerate() {
            let on = top + i as i32;
            if on < rows.start {
                continue;
            }
            if on >= rows.end {
                return;
            }
            let next = (line + 1).min(h - 1);
            if self.lines[0].0 == next || self.lines[1].0 == line {
                self.lines.swap(0, 1);
            }
            for (k, y) in [line, next].into_iter().enumerate() {
                if self.lines[k].0 != y {
                    self.lines[k].0 = y;
                    at.stretch(&px[y * w..][..w], &mut self.lines[k].1[..n]);
                }
            }
            mixed(&self.lines[0].1[..n], &self.lines[1].1[..n], f, &mut self.row[..n]);
            put(on, &self.row[..n]);
        }
    }
}

/// The picture half as wide and high: each pixel the mean of four.
pub fn halved(px: &[u32], (w, h): (usize, usize)) -> (Vec<u32>, (usize, usize)) {
    let (hw, hh) = (w / 2, h / 2);
    let mut out = vec![0u32; hw * hh];
    for (y, row) in out.chunks_exact_mut(hw.max(1)).enumerate() {
        let (a, b) = (&px[2 * y * w..][..2 * hw], &px[(2 * y + 1) * w..][..2 * hw]);
        for ((o, a), b) in row.iter_mut().zip(a.chunks_exact(2)).zip(b.chunks_exact(2)) {
            let rb = (a[0] & 0xff00ff) + (a[1] & 0xff00ff) + (b[0] & 0xff00ff) + (b[1] & 0xff00ff) + 0x20002;
            let g = (a[0] & 0xff00) + (a[1] & 0xff00) + (b[0] & 0xff00) + (b[1] & 0xff00) + 0x200;
            *o = 0xff00_0000 | rb >> 2 & 0xff00ff | g >> 2 & 0xff00;
        }
    }
    (out, (hw, hh))
}
/// The picture out of focus: every pixel the mean of those within `r` of it, twice (soft as a curve, not as a box).
pub fn blurred(px: &mut [u32], (w, h): (usize, usize), r: usize) {
    // One line, along: a sum that goes with it. `step` from one of its pixels to the next.
    let mut line: Vec<[u32; 3]> = Vec::new();
    let mut soften = |px: &mut [u32], from: usize, step: usize, n: usize| {
        for _ in 0..2 {
            line.clear();
            line.extend((0..n).map(|i| { let p = px[from + i * step]; [p >> 16 & 0xff, p >> 8 & 0xff, p & 0xff] }));
            let at = |i: isize| line[i.clamp(0, n as isize - 1) as usize];
            let mut sum = [0u32; 3];
            for i in -(r as isize)..=r as isize {
                (0..3).for_each(|c| sum[c] += at(i)[c]);
            }
            let much = 2 * r as u32 + 1;
            for i in 0..n {
                px[from + i * step] = 0xff00_0000 | (sum[0] + much / 2) / much << 16 | (sum[1] + much / 2) / much << 8 | (sum[2] + much / 2) / much;
                let (gone, comes) = (at(i as isize - r as isize), at(i as isize + r as isize + 1));
                (0..3).for_each(|c| sum[c] = sum[c] + comes[c] - gone[c]);
            }
        }
    };
    for y in 0..h {
        soften(px, y * w, 1, w);
    }
    for x in 0..w {
        soften(px, x, w, h);
    }
}
