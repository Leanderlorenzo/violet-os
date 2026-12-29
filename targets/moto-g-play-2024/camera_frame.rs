//! What the Camera backend works out without touching the hardware: how a raw
//! frame lies in memory, the preview made from it, exposure, focus, and which
//! buffer the next frame goes to. camera.rs does what these decide; the host test
//! (test_camera.rs) checks them.

/// A MIPI RAW10 frame as TFE0 writes it: four pixels' high bytes, then one byte
/// of their low bits; each line begins at a multiple of 16 bytes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Raw {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}
impl Raw {
    pub const fn new(width: usize, height: usize) -> Raw {
        Raw { width, height, stride: (width * 10 / 8 + 15) & !15 }
    }
    pub const fn bytes(&self) -> usize {
        self.stride * self.height
    }
}

// ---------- the preview ----------

/// One preview line from one raw line. The preview has half the raw frame's
/// width and height and the same colour order: each 4 x 4 block of raw pixels
/// becomes one 2 x 2 colour cell. A cell's two values here are the means of the
/// block's two samples of each colour in this line.
///
/// # Safety
/// `src` has `width * 10 / 8` bytes and `dst` has `width / 2`; width is a multiple of 8.
pub unsafe fn bin_line(src: *const u8, dst: *mut u8, width: usize) {
    let mut group = 0;
    #[cfg(target_arch = "aarch64")]
    {
        use core::arch::aarch64::*;
        // 32 bytes hold six groups of five (and two spare); 16 are stored, 12 of them meant.
        const NONE: u8 = 0xff;
        static FIRST: [u8; 16] = [0, 1, 5, 6, 10, 11, 15, 16, 20, 21, 25, 26, NONE, NONE, NONE, NONE];
        static SECOND: [u8; 16] = [2, 3, 7, 8, 12, 13, 17, 18, 22, 23, 27, 28, NONE, NONE, NONE, NONE];
        let (first, second) = (vld1q_u8(FIRST.as_ptr()), vld1q_u8(SECOND.as_ptr()));
        while (group + 7) * 4 <= width {
            let from = vld1q_u8_x2(src.add(group * 5));
            let mean = vrhaddq_u8(vqtbl2q_u8(from, first), vqtbl2q_u8(from, second));
            vst1q_u8(dst.add(group * 2), mean);
            group += 6;
        }
        // The last store reached four bytes past its own: they are written below, or are the next line's.
    }
    while group * 4 < width {
        let p = src.add(group * 5);
        for i in 0..2 {
            *dst.add(group * 2 + i) = ((*p.add(i) as u16 + *p.add(i + 2) as u16 + 1) >> 1) as u8;
        }
        group += 1;
    }
}

// ---------- exposure ----------

/// What of the picture exposure and focus go by: its middle, or a place somebody touched,
/// in 1024ths of the frame's width and height.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    x: u16,
    y: u16,
    touched: bool,
}
impl Place {
    pub const MIDDLE: Place = Place { x: 512, y: 512, touched: false };
    pub fn touched(x: u32, y: u32) -> Place {
        Place { x: x.min(1023) as u16, y: y.min(1023) as u16, touched: true }
    }
    pub fn is_touched(&self) -> bool {
        self.touched
    }
    /// The part of `n` within `half` 1024ths of the place, all of it inside: from and to.
    fn span(at: u16, half: usize, n: usize) -> (usize, usize) {
        let at = (at as usize).clamp(half, 1024 - half);
        ((at - half) * n / 1024, (at + half) * n / 1024)
    }
}

/// The light in a preview frame: green over a sparse grid, the middle counted three times,
/// or a place that was touched forty times (it is a 25th of the picture: six tenths of all).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Light {
    sum: u32,
    count: u32,
    clipped: u32,
}
impl Light {
    /// Add preview line `y` of `height`; `green` is where green stands in it (0 or 1).
    pub fn line(&mut self, line: &[u8], y: usize, height: usize, green: usize, place: &Place) {
        let (half, much) = if place.touched { (102, 40) } else { (256, 3) };
        let (from_y, to_y) = Place::span(place.y, half, height);
        let (from_x, to_x) = Place::span(place.x, half, line.len());
        let near_y = y > from_y && y < to_y;
        let mut x = 16 + green;
        while x < line.len() - 16 {
            let weight = if near_y && x > from_x && x < to_x { much } else { 1 };
            self.sum += line[x] as u32 * weight;
            self.count += weight;
            self.clipped += if line[x] >= 250 { weight } else { 0 };
            x += 32;
        }
    }
    /// The mean above black, x 16 (black is 64 of 1023: 16 of 255).
    pub fn level(&self) -> u32 {
        (self.sum * 16 / self.count.max(1)).saturating_sub(16 * 16)
    }
    /// Clipped samples per thousand.
    pub fn clipped(&self) -> u32 {
        self.clipped * 1000 / self.count.max(1)
    }
}

/// What a sensor can do. Gains are x 32.
pub struct Limits {
    pub frame_lines: u32,
    pub line_ns: u32,
    /// Lines the sensor needs between the end of the exposure and of the frame.
    pub margin: u32,
    pub gain_max: u32,
}
/// What the sensor is set to: its shutter in lines, its analogue gain x 32, and
/// the frame's length, which grows for a shutter longer than a frame.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Shutter {
    pub lines: u32,
    pub gain: u32,
    pub frame_lines: u32,
}
/// Up to this gain a frame stays at full speed; past it the shutter goes on to
/// two frames' length before the gain goes further.
const QUIET_GAIN: u32 = 8 * 32;

impl Limits {
    /// The strongest exposure.
    pub fn most(&self) -> u32 {
        let lines = 2 * self.frame_lines - self.margin;
        (lines - lines % self.pulse()) * self.gain_max
    }
    /// The lines of 1/120 s.
    fn pulse(&self) -> u32 {
        8_333_333 / self.line_ns
    }
    /// Split an exposure (lines x gain) into a shutter and a gain. Past 1/120 s the
    /// shutter keeps to multiples of it, so lamps on 60 Hz mains leave no bands.
    pub fn split(&self, exposure: u32) -> Shutter {
        let exposure = exposure.clamp(4 * 32, self.most());
        let pulse = self.pulse();
        let one = self.frame_lines - self.margin;
        let mut lines = (exposure / 32).min(one);
        if exposure / one > QUIET_GAIN {
            lines = (exposure / QUIET_GAIN).min(2 * self.frame_lines - self.margin);
        }
        if lines > pulse {
            lines -= lines % pulse;
        }
        let gain = (exposure / lines).clamp(32, self.gain_max);
        Shutter { lines, gain, frame_lines: self.frame_lines.max(lines + self.margin) }
    }
    pub fn micros(&self, lines: u32) -> u32 {
        (lines as u64 * self.line_ns as u64 / 1000) as u32
    }
}

/// Automatic exposure: green's mean at 18% above black, less when much of the
/// picture is clipped.
pub struct Auto {
    pub exposure: u32,
    wait: u32,
}
const TARGET: u32 = 46 * 16; // of 239 x 16
/// Frames from writing the sensor until a frame shows it, and one to be sure.
const LATENCY: u32 = 3;
impl Auto {
    pub const fn new(exposure: u32) -> Auto {
        Auto { exposure, wait: LATENCY }
    }
    /// One frame's light; the exposure to change to, if any.
    /// `lighter`: so many eighths of a stop more than it would be (or less).
    pub fn frame(&mut self, light: &Light, limits: &Limits, lighter: i32) -> Option<Shutter> {
        if self.wait > 0 {
            self.wait -= 1;
            return None;
        }
        let over = light.clipped().saturating_sub(20);
        const EIGHTHS: [u32; 8] = [256, 279, 304, 332, 362, 395, 431, 470];
        let lighter = lighter.clamp(-16, 16);
        // (somebody who asks for more light has seen what clips)
        let target = if lighter > 0 { TARGET } else { TARGET * 100 / (100 + over / 4) };
        let target = (target * EIGHTHS[(lighter & 7) as usize] >> 8 << (lighter + 16 >> 3) >> 2).min(3200);
        let level = light.level().max(8);
        if level * 100 > target * 92 && level * 100 < target * 108 {
            return None;
        }
        // Six tenths of the way, at most four times as much or a quarter.
        let ratio = (target * 256 / level).clamp(64, 1024);
        let step = (256 * 4 + ratio * 6) / 10;
        let next = (self.exposure as u64 * step as u64 / 256).clamp(4 * 32, limits.most() as u64) as u32;
        if next == self.exposure {
            return None;
        }
        self.exposure = next;
        self.wait = LATENCY;
        Some(limits.split(next))
    }
    /// The frame in hand was exposed as last set.
    pub fn settled(&self) -> bool {
        self.wait == 0
    }
}

// ---------- focus ----------

/// How sharp a raw frame is in its middle, or where it was touched: the differences between
/// neighbouring greens above the sensor's noise, over a third (a fifth) of every sixteenth line.
///
/// # Safety
/// `src` holds a frame of `raw`. `green` is where green stands in its first line.
pub unsafe fn sharpness(src: *const u8, raw: &Raw, green: usize, noise: i32, place: &Place) -> u32 {
    let half = if place.touched { 102 } else { 171 };
    // (one group more is read than is counted)
    let (first, last) = Place::span(place.x, half, raw.width / 4);
    let last = last.min(raw.width / 4 - 1);
    let (from, to) = Place::span(place.y, half, raw.height);
    let mut score = 0u32;
    let mut y = from & !1;
    while y < to {
        let row = src.add(y * raw.stride);
        for group in first..last {
            let p = row.add(group * 5 + green);
            let (a, b, c) = (*p as i32, *p.add(2) as i32, *p.add(5) as i32);
            score += ((a - b).abs() - noise).max(0) as u32 + ((b - c).abs() - noise).max(0) as u32;
        }
        y += 16;
    }
    score
}

/// Autofocus by contrast: a sweep of the lens, a finer one around the best, then
/// still until the picture changes. Positions are the lens driver's (GT9764BA, 0..1023).
pub struct Focus {
    state: State,
    /// The sweep in progress: where it began and how many steps it has taken.
    from: u16,
    step: u16,
    wait: u8,
    pub at: u16,
    best: u16,
    best_score: u32,
    drift: u8,
    light: u32,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    /// No lens to move (the front camera, or a driver that did not answer).
    Fixed,
    Coarse,
    Fine,
    Locked,
}
const COARSE_FIRST: u16 = 120;
const COARSE_STEP: u16 = 80;
const COARSE_STEPS: u16 = 9;
const FINE_STEP: u16 = 20;
const FINE_STEPS: u16 = 5;
/// Frames the lens needs after a step.
const LENS: u8 = 2;
impl Focus {
    pub const fn fixed() -> Focus {
        Focus { state: State::Fixed, from: 0, step: 0, wait: 0, at: 0, best: 0, best_score: 0, drift: 0, light: 0 }
    }
    /// Begin a sweep, `wait` frames from now; the lens goes to `at` first.
    pub const fn sweep(wait: u8) -> Focus {
        let from = COARSE_FIRST;
        Focus { state: State::Coarse, from, step: 0, wait, at: from, best: from, best_score: 0, drift: 0, light: 0 }
    }
    /// There is a lens to move.
    pub fn moves(&self) -> bool {
        self.state != State::Fixed
    }
    pub fn settled(&self) -> bool {
        matches!(self.state, State::Fixed) || matches!(self.state, State::Locked) && self.wait == 0
    }
    /// One frame's sharpness and brightness; where the lens goes next, if it moves.
    pub fn frame(&mut self, score: u32, light: u32) -> Option<u16> {
        if self.state == State::Fixed {
            return None;
        }
        // Per brightness, so an exposure step does not look like sharpness.
        let score = ((score as u64) << 8).checked_div(light.max(16) as u64).unwrap_or(0).min(u32::MAX as u64) as u32;
        let before = core::mem::replace(&mut self.light, light);
        if self.wait > 0 {
            self.wait -= 1;
            return None;
        }
        if self.state == State::Locked {
            let changed = (score as u64) * 10 < self.best_score as u64 * 7 || before.abs_diff(light) > 28 * 16;
            self.drift = if changed { self.drift + 1 } else { 0 };
            if self.drift < 15 {
                return None;
            }
            *self = Focus { light, ..Focus::sweep(LENS) };
            return Some(self.at);
        }
        if score > self.best_score {
            (self.best_score, self.best) = (score, self.at);
        }
        self.step += 1;
        self.wait = LENS;
        let coarse = self.state == State::Coarse;
        let (step, steps) = if coarse { (COARSE_STEP, COARSE_STEPS) } else { (FINE_STEP, FINE_STEPS) };
        // Past the sharpest place by two steps, and clearly less sharp: the rest need not be looked at.
        let past = self.at >= self.best + 2 * step && score as u64 * 10 < self.best_score as u64 * if coarse { 7 } else { 9 };
        if (self.step == steps || past) && coarse {
            self.from = self.best.saturating_sub(FINE_STEPS / 2 * FINE_STEP).max(80);
            (self.state, self.step, self.best_score) = (State::Fine, 0, 0);
            self.at = self.from;
        } else if self.step == steps || past {
            (self.state, self.drift, self.at) = (State::Locked, 0, self.best);
        } else {
            self.at = self.from + self.step * step;
        }
        Some(self.at)
    }
}

// ---------- buffers ----------

/// The raw buffers: the still's, which the Open Runtime can read, and two that
/// only Camera sees, which preview frames take in turn.
pub const STILL: usize = 0;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Still {
    Free,
    /// Asked for: the next frame that suits goes to the still's buffer.
    Wanted,
    /// TFE0 writes it now, or will with the next frame.
    Coming,
    /// Whole, and the Open Runtime's until it says it is done: TFE0 leaves it alone.
    Held,
}
/// TFE0 takes a frame's address when the frame begins, and keeps the last one if
/// it was given no other. So each frame's buffer is named while the frame before
/// it is being written, and a frame that ended is whole only if another buffer had
/// been named by then.
#[derive(Debug)]
pub struct Ring {
    /// Being written now.
    now: usize,
    /// Named for the frame after it.
    next: Option<usize>,
    pub still: Still,
}
impl Ring {
    pub const fn new() -> Ring {
        Ring { now: 1, next: None, still: Still::Free }
    }
    /// The stream begins (again): the buffer to name before it does.
    pub fn begin(&mut self) -> usize {
        if self.still == Still::Coming {
            self.still = Still::Wanted;
        }
        (self.now, self.next) = (1, None);
        self.now
    }
    /// A frame ended: its buffer, or None if TFE0 is already writing over it.
    pub fn ended(&mut self) -> Option<usize> {
        let done = core::mem::replace(&mut self.now, self.next.take()?);
        if done == STILL {
            self.still = Still::Held;
        }
        Some(done)
    }
    /// The next frame's buffer. `suits`: it may be the still (exposure and focus
    /// have settled). The buffer named is never the one being written, nor a
    /// still the Open Runtime holds.
    pub fn name(&mut self, suits: bool) -> usize {
        let next = if suits && self.still == Still::Wanted {
            self.still = Still::Coming;
            STILL
        } else if self.now == 1 {
            2
        } else {
            1
        };
        self.next = Some(next);
        next
    }
}

/// When the next frame's buffer may be named, in ticks: surely after the running
/// frame began and surely before the next one does. `ended` is when the last end
/// of frame was noticed, `before` when it had not yet come. Blanking and period
/// are given as the shortest and longest they may be while the shutter changes.
pub fn naming(before: u64, ended: u64, blank: (u64, u64), period: u64, guard: u64) -> (u64, u64) {
    (ended + blank.1 + guard, (before + blank.0 + period).saturating_sub(guard))
}
