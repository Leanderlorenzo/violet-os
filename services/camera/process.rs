//! Camera service: the image sensors. Only the Open Runtime uses it, through
//! one page the supervisor shares between them (0x09320000 here, 0x09120000
//! there), and a 4 MiB frame window (0x0b000000 in both; read-only there).
//!
//! The Open Runtime writes `W_WANT` while an app in front has
//! /dev/violet/camera open. Camera then starts the sensor and keeps three
//! frame slots in the window filled in turn. After a frame completes it
//! publishes that slot's offset, then counts it in `W_FRAMES`. A reader that
//! sees `W_FRAMES` advance by at most one while it copies has a whole frame:
//! the slot it copies is not written again for two more frames.
//!
//! A board may also hold one frame of the sensor's full size, a still
//! (`W_STILL`): the Open Runtime numbers a request, Camera answers it with the
//! frame's place and size, and leaves that memory alone until `W_STILL_DONE`
//! names it.
//!
//! Frames are raw Bayer, as the sensor delivers them. Each board's backend
//! (targets/*/camera.rs) supplies the same functions; this file keeps the
//! state, the shared page, auto-exposure and the developer requests.
use crate::{camera_backend as board, protocol::*};

pub mod shared {
    pub const PAGE: *mut u32 = 0x0932_0000 as *mut u32;
    pub const MAGIC: u32 = 0x314d_4143; // "CAM1"
    /// Written by the Open Runtime: 1 while an app wants frames.
    pub const W_WANT: usize = 0;
    /// Written by the Open Runtime: 0 = rear camera, 1 = front selfie camera.
    pub const W_FACING: usize = 1;
    /// Written by the Open Runtime: the number of the still it wants (0: none
    /// yet), and of the last one it is done with.
    pub const W_STILL: usize = 2;
    pub const W_STILL_DONE: usize = 3;
    /// Written by the Open Runtime: the number of the place somebody touched in the
    /// picture (0: none), where it is (x and y << 16, 0..=1023 across and down the frame
    /// as the sensor lies), and how much lighter it is wanted, in eighths of a stop (i32).
    /// A board that sets exposure and focus itself looks there (camera.rs `look`).
    pub const W_POINT: usize = 4;
    pub const W_POINT_AT: usize = 5;
    pub const W_LIGHTER: usize = 6;
    /// Written by Camera.
    pub const W_MAGIC: usize = 8;
    pub const W_STATE: usize = 9;
    pub const W_FRAMES: usize = 10;
    pub const W_OFFSET: usize = 11;
    pub const W_WIDTH: usize = 12;
    pub const W_HEIGHT: usize = 13;
    pub const W_STRIDE: usize = 14;
    pub const W_FORMAT: usize = 15;
    pub const W_ERROR: usize = 16;
    pub const W_SENSOR: usize = 17;
    pub const W_LEVEL: usize = 18;
    // Words 20-37 are the board backend's.
    /// The preview's shutter in microseconds and its gain x 256, where the board knows them.
    pub const W_EXPOSURE: usize = 38;
    pub const W_GAIN: usize = 39;
    /// The answer to still `W_STILL_SEQ`, written last: its error (0: it is there),
    /// offset from the window, width, height, stride, format, sensor, shutter,
    /// gain x 256 and lens position.
    pub const W_STILL_SEQ: usize = 40;
    pub const W_STILL_ANSWER: usize = 41;
    pub const STILL_WORDS: usize = 10;
    /// What became of the place touched: its number << 2, and 0 looking, 1 sharp and light as
    /// wanted, 2 given up, for the picture is another one now (the middle counts again).
    pub const W_POINT_STATE: usize = 52;
    /// The host tests' page.
    #[cfg(test)]
    pub static HOST: [core::sync::atomic::AtomicU32; 64] = [const { core::sync::atomic::AtomicU32::new(0) }; 64];
    fn page() -> *mut u32 {
        #[cfg(test)]
        return HOST.as_ptr() as *mut u32;
        #[cfg(not(test))]
        PAGE
    }
    pub fn get(i: usize) -> u32 {
        unsafe { page().add(i).read_volatile() }
    }
    pub fn set(i: usize, v: u32) {
        unsafe { page().add(i).write_volatile(v) }
    }
}
pub const STATE_OFF: u32 = 0;
pub const STATE_STARTING: u32 = 1;
pub const STATE_STREAMING: u32 = 2;
pub const STATE_FAILED: u32 = 3;
/// `W_FORMAT`: the low byte is the packing, the next the Bayer order of the
/// top-left 2 x 2 pixels.
pub const FORMAT_RAW8: u32 = 1; // one byte per pixel
pub const FORMAT_RAW10: u32 = 2; // MIPI RAW10: four pixels' high bytes, then their low bits
pub const BAYER_RGGB: u32 = 0 << 8;
pub const BAYER_GRBG: u32 = 1 << 8;
pub const BAYER_GBRG: u32 = 2 << 8;
pub const BAYER_BGGR: u32 = 3 << 8;

pub const WINDOW: usize = 0x0b00_0000;
pub const WINDOW_BYTES: usize = 0x40_0000;
pub const SLOTS: usize = 3;

/// `W_STILL_ANSWER`'s error: the camera is off, busy, or the board has no stills.
pub const STILL_REFUSED: u32 = 1;
/// A full frame the board holds until `still_release`.
#[derive(Clone, Copy)]
pub struct Still {
    /// From `WINDOW`; the board maps it there for the Open Runtime too.
    pub offset: usize,
    pub format: Format,
    pub exposure_us: u32,
    pub gain: u32,
    pub lens: u32,
}

/// What a started sensor delivers.
#[derive(Clone, Copy)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: u32,
    pub sensor: u32,
}
impl Format {
    pub fn slot_bytes(&self) -> usize {
        ((self.stride * self.height) as usize + 0xfff) & !0xfff
    }
    pub fn slot(&self, i: usize) -> usize {
        i * self.slot_bytes()
    }
}

/// Auto-exposure: aim the frame's mean at a quarter of full scale (a mid grey
/// once the app's gamma brightens it), stepping exposure by about 12% at a time
/// so the picture settles in about a second without hunting.
struct Exposure {
    level: u32,
    every: u32,
}
const LEVEL_MAX: u32 = 255;
const TARGET: u32 = 64;
impl Exposure {
    fn update(&mut self, mean: u32) -> Option<u32> {
        self.every += 1;
        if self.every < 3 {
            return None;
        }
        self.every = 0;
        let next = if mean < TARGET * 7 / 8 {
            (self.level + self.level / 8 + 1).min(LEVEL_MAX)
        } else if mean > TARGET * 9 / 8 {
            self.level.saturating_sub(self.level / 8 + 1)
        } else {
            self.level
        };
        (next != self.level).then(|| {
            self.level = next;
            next
        })
    }
}

/// The mean of the frame's high bytes over a sparse grid.
fn mean(f: &Format, offset: usize) -> u32 {
    let base = (WINDOW + offset) as *const u8;
    let (mut sum, mut n) = (0u32, 0u32);
    let step_x = (f.stride / 37).max(1) as usize;
    let mut y = 0;
    while y < f.height {
        let row = unsafe { base.add((y * f.stride) as usize) };
        let mut x = 0;
        while x < f.stride as usize {
            // In MIPI RAW10 every fifth byte holds low bits; skip it.
            if f.format & 0xff != FORMAT_RAW10 || x % 5 != 4 {
                sum += u32::from(unsafe { row.add(x).read_volatile() });
                n += 1;
            }
            x += step_x;
        }
        y += (f.height / 29).max(1);
    }
    if n == 0 { 0 } else { sum / n }
}

pub struct Camera {
    state: u32,
    format: Option<Format>,
    next: usize,
    frames: u32,
    exposure: Exposure,
    /// Streaming because of a developer request rather than an app.
    bench: bool,
    /// The last still asked for, and whether it is still to come or in use.
    still: u32,
    still_comes: bool,
    still_held: bool,
}
impl Camera {
    fn publish(&self) {
        shared::set(shared::W_STATE, self.state);
        shared::set(shared::W_LEVEL, self.exposure.level);
        board::note_state(self.state, self.frames);
    }
    fn start(&mut self) {
        if self.format.is_some() {
            return;
        }
        self.state = STATE_STARTING;
        self.publish();
        match board::start(self.exposure.level) {
            Ok(f) => {
                shared::set(shared::W_WIDTH, f.width);
                shared::set(shared::W_HEIGHT, f.height);
                shared::set(shared::W_STRIDE, f.stride);
                shared::set(shared::W_FORMAT, f.format);
                shared::set(shared::W_SENSOR, f.sensor);
                shared::set(shared::W_ERROR, 0);
                self.format = Some(f);
                self.state = STATE_STREAMING;
                self.next = 0;
                board::arm(self.next * f.slot_bytes());
            }
            Err(e) => {
                shared::set(shared::W_ERROR, e);
                self.state = STATE_FAILED;
                board::stop();
            }
        }
        self.publish();
    }
    fn stop(&mut self) {
        if self.format.take().is_some() {
            board::stop();
        }
        if self.still_comes {
            self.answer(None);
            board::still_release();
        }
        self.bench = false;
        self.state = STATE_OFF;
        self.publish();
    }
    /// A slot finished: publish it, then aim the hardware at the next one.
    fn poll(&mut self) {
        let Some(f) = self.format else { return };
        if !board::frame_done() {
            return;
        }
        let done = self.next * f.slot_bytes();
        self.next = (self.next + 1) % SLOTS;
        board::arm(self.next * f.slot_bytes());
        // Readers map the window cacheable: drop stale lines of this slot.
        board::invalidate(done, (f.stride * f.height) as usize);
        shared::set(shared::W_OFFSET, done as u32);
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        self.frames = self.frames.wrapping_add(1);
        shared::set(shared::W_FRAMES, self.frames);
        if !board::OWN_EXPOSURE {
            if let Some(level) = self.exposure.update(mean(&f, done)) {
                board::set_exposure(level);
            }
        }
        board::preview(&f, done);
    }
    fn answer(&mut self, still: Option<Still>) {
        let words = match still {
            Some(s) => {
                let f = s.format;
                [0, s.offset as u32, f.width, f.height, f.stride, f.format, f.sensor, s.exposure_us, s.gain, s.lens]
            }
            None => [STILL_REFUSED, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        for (i, w) in words.into_iter().enumerate() {
            shared::set(shared::W_STILL_ANSWER + i, w);
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        shared::set(shared::W_STILL_SEQ, self.still);
        (self.still_comes, self.still_held) = (false, still.is_some());
    }
    /// The Open Runtime's stills: free the last one, begin the next, hand over a whole one.
    fn stills(&mut self) {
        let asked = shared::get(shared::W_STILL);
        let done = asked != self.still || shared::get(shared::W_STILL_DONE) == self.still;
        if (self.still_held || self.still_comes) && done {
            (self.still_comes, self.still_held) = (false, false);
            board::still_release();
        }
        if asked != self.still {
            self.still = asked;
            self.still_comes = asked != 0 && self.format.is_some() && board::still_request();
            if asked != 0 && !self.still_comes {
                self.answer(None);
            }
        }
        if self.still_comes {
            if let Some(still) = board::still_take() {
                self.answer(Some(still));
            }
        }
    }
    fn developer(&mut self, request: u32) {
        match request >> 24 {
            0x01 => {
                self.bench = true;
                self.start();
            }
            0x02 => self.stop(),
            0x03 => {
                self.exposure.level = request & 0xff;
                board::set_exposure(self.exposure.level);
            }
            _ => board::developer(request),
        }
    }
}

impl Camera {
    pub const fn new() -> Camera {
        Camera {
            state: STATE_OFF,
            format: None,
            next: 0,
            frames: 0,
            exposure: Exposure { level: 96, every: 0 },
            bench: false,
            still: 0,
            still_comes: false,
            still_held: false,
        }
    }
    /// One pass: requests, the sensor on or off or changed, a frame, a still.
    /// `facing` is the sensor that was last started.
    pub fn pass(&mut self, facing: &mut u32) {
        if let Some(request) = board::request() {
            self.developer(request);
        }
        let want = shared::get(shared::W_WANT) != 0;
        let want_facing = shared::get(shared::W_FACING);
        if want && self.state != STATE_OFF && want_facing != *facing {
            self.stop();
            *facing = want_facing;
        }
        if want && self.state == STATE_OFF {
            *facing = want_facing;
            self.start();
        } else if !want && !self.bench && self.state != STATE_OFF {
            self.stop();
        }
        self.poll();
        self.stills();
        self.publish();
    }
}

pub fn run() -> ! {
    board::init();
    shared::set(shared::W_FRAMES, 0);
    shared::set(shared::W_STATE, STATE_OFF);
    let mut camera = Camera::new();
    // A still asked of a Camera that ended is not this one's.
    camera.still = shared::get(shared::W_STILL);
    shared::set(shared::W_MAGIC, shared::MAGIC);
    let mut facing = shared::get(shared::W_FACING);
    camera.publish();
    loop {
        camera.pass(&mut facing);
        // Polling is cheap while streaming (one register read); idle, look rarely.
        unsafe { delay_ms(if camera.format.is_some() { 1 } else { 20 }) };
    }
}
