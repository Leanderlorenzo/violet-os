//! The Moto G Play 2024's cameras (Qualcomm Khaje, SM6225): the rear Samsung S5KJNS
//! and the front OmniVision OV08F10, each in its largest stock mode.
//!
//!   S5KJNS (CCI0 master 0, address 0x56, ID 0x38ee): 4080 x 3072 RAW10, 30 fps, four lanes
//!     -> CSIPHY0 (0x05c52000, v1.2.1 D-PHY)
//!   OV08F10 (CCI0 master 1, address 0x10, ID 0x0846): 3264 x 2448 RAW10, 30 fps, two lanes
//!     -> CSIPHY2 (0x05c56000)
//!   -> TFE_CSID0 (0x05c6e000, RDI0, DT 0x2b, VC 0)
//!   -> TFE0 bus client 7 (0x05c70300, IOVA 0x20000000 through the SMMU, stream 0x400)
//!   -> three raw buffers (physical 0xb0000000, 16 MiB each)
//!   -> a preview of half the width and height, RAW8, in services/camera's window.
//!
//! The sensor always streams whole frames. A still is the next one that suits,
//! written to a buffer of its own, which the Open Runtime reads in place.
//! camera_frame.rs decides (exposure, focus, buffers); camera_port.rs reaches the
//! hardware; the tables are extract_camera.py's.
#[cfg(not(test))]
#[path = "camera_port.rs"]
mod port;
#[cfg(test)]
use crate::phone as port;
#[path = "camera_frame.rs"]
mod frame;
#[path = "ov08f_tables.rs"]
mod front_tables;
#[path = "s5kjns_tables.rs"]
mod rear_tables;

use crate::process::{shared, Format, Still, BAYER_BGGR, BAYER_GBRG, FORMAT_RAW10, FORMAT_RAW8};
use frame::{Auto, Focus, Light, Limits, Place, Raw, Ring, Shutter};
use port::{rd, ticks, wr};

// Virtual addresses mapped by fogona_supervisor.h into CAMERA.
const GPIO_VDIG: usize = 0x0900_0000; // GPIO 65 (0x00541000)
const GPIO_RESET: usize = 0x0900_1000; // GPIO 18 (0x00d12000)
const GPIO_MCLK: usize = 0x0900_2000; // GPIO 20 (0x00d14000)
const GPIO_SDA: usize = 0x0900_3000; // GPIO 22 (0x00d16000)
const GPIO_SCL: usize = 0x0900_4000; // GPIO 23 (0x00d17000)
const GPIO_VIO: usize = 0x0900_5000; // GPIO 25 (0x00d19000)
const GPIO_VANA: usize = 0x0900_6000; // GPIO 36 (0x00d24000)
const GPIO_VAF: usize = 0x0900_e000; // GPIO 26 (0x00d1a000, camera_ldo_50m_afvdd)

const GCC_GPLL9: usize = 0x0900_7000; // 0x01409000
const GCC_MCLK0: usize = 0x0900_8000; // 0x01451000 (RCG 0x00, CBCR 0x18)
const GCC_TFE0: usize = 0x0900_9000; // 0x01452000 (TFE0 RCG 0x04/CBCR 0x1c, CPHY RCG 0x64/CBCR 0x7c, CPHY0 0x88, CSID0 RCG 0x94/CBCR 0xac)
const GCC_CCI0: usize = 0x0900_a000; // 0x01456000 (RCG 0x00, CBCR 0x18)
const GCC_TOP: usize = 0x0900_b000; // 0x01458000 (GDSC 0x04, AHB RCG 0x10/CBCR 0x28, AXI RCG 0x2c/CBCR 0x44)
const GCC_PHYTIMER: usize = 0x0900_c000; // 0x01459000 (CSI0PHYTIMER RCG 0x00, CBCR 0x18)
const GCC_MM_AHB: usize = 0x0900_d000; // 0x01417000 (GCC_CAMERA_AHB_CLK at +0x08)

const CCI0: usize = 0x0901_0000; // 0x05c1b000
const CSIPHY0: usize = 0x0901_2000; // 0x05c52000 (2 pages)
const TFE0: usize = 0x0901_4000; // 0x05c6e000 (5 pages: CSID0 +0x0000, TFE0 +0x1000, WM7 RDI0 +0x2300)
const PPI0: usize = 0x0901_9000; // 0x05cb3000 (CSID PPI0 bridge; PPI2 is +0x400)
const PPI2: usize = 0x0901_9400; // 0x05cb3400 (CSID PPI2 bridge for front CSIPHY2)
const GPIO_VANA1: usize = 0x0901_b000; // GPIO 68 (0x00544000: camera_ldo_8m_avdd)
const GPIO_RESET1: usize = 0x0901_c000; // GPIO 19 (0x00d13000: CAM_RESET1)
const GPIO_MCLK1: usize = 0x0901_d000; // GPIO 21 (0x00d15000: CAMIF_MCLK1)
const GPIO_SDA1: usize = 0x0901_e000; // GPIO 29 (0x00d1d000: CCI_I2C_DATA1)
const GPIO_SCL1: usize = 0x0901_f000; // GPIO 30 (0x00d1e000: CCI_I2C_CLK1)
const CSIPHY2: usize = 0x0902_0000; // 0x05c56000 (2 pages, front 2-lane D-PHY)

const REAR_ADDRESS: u32 = 0x56; // 7-bit
const REAR_ID: u32 = 0x38ee;
const FRONT_ADDRESS: u32 = 0x10;
const FRONT_ID: u32 = 0x0846;

/// One of the two sensors: its frame, its colours and what its exposure may be.
struct Sensor {
    front: bool,
    id: u32,
    raw: Raw,
    bayer: u32,
    /// Where green stands in an even line.
    green: usize,
    limits: Limits,
}
static REAR: Sensor = Sensor {
    front: false,
    id: REAR_ID,
    raw: Raw::new(rear_tables::WIDTH, rear_tables::HEIGHT),
    bayer: BAYER_GBRG,
    green: 0,
    // Stock's own library allows 64x in this mode (16x in the binned ones).
    limits: Limits {
        frame_lines: rear_tables::FRAME_LINES,
        line_ns: line_ns(rear_tables::FRAME_LINES, rear_tables::FPS_100),
        margin: 24,
        gain_max: 64 * 32,
    },
};
static FRONT: Sensor = Sensor {
    front: true,
    id: FRONT_ID,
    raw: Raw::new(front_tables::WIDTH, front_tables::HEIGHT),
    bayer: BAYER_BGGR,
    green: 1,
    limits: Limits {
        frame_lines: front_tables::FRAME_LINES,
        line_ns: line_ns(front_tables::FRAME_LINES, front_tables::FPS_100),
        margin: 21,
        gain_max: 0xf8 * 2, // 15.5x
    },
};
const fn line_ns(frame_lines: u32, fps_100: u32) -> u32 {
    (100_000_000_000u64 / (frame_lines as u64 * fps_100 as u64)) as u32
}
const _: () = assert!(REAR.raw.bytes() <= port::RAW_STEP && FRONT.raw.bytes() <= port::RAW_STEP);

/// Frames a still waits for exposure and focus before it is taken as it is.
const PATIENCE: u32 = 60;
const TICKS_MS: u64 = 19_200;

struct Camera {
    /// The sensor that is powered, if one is, and whether TFE0 was set up for it: its
    /// registers must not be touched before its clocks run.
    on: Option<&'static Sensor>,
    writer: bool,
    /// Where in the window the next preview goes.
    preview: usize,
    ring: Ring,
    auto: Auto,
    shutter: Shutter,
    /// The shutter before, until a frame surely shows the new one.
    old_shutter: Shutter,
    focus: Focus,
    /// Where exposure and focus look, and the number of the touch that said so (services/camera W_POINT).
    place: Place,
    point: u32,
    /// Frames the still has waited.
    waited: u32,
    /// The still was handed over (`still_take`), and nobody waits for it any more.
    told: bool,
    dropped: bool,
    /// When the last poll was, and the last end of frame.
    polled: u64,
    ended: u64,
    /// From when until when the next buffer may be named.
    naming: Option<(u64, u64)>,
    /// The raw buffers hold no line of the processor's any more.
    clean: bool,
    lost: u32,
    seen: u32,
}
impl Camera {
    const fn new() -> Camera {
        let dark = Shutter { lines: 0, gain: 0, frame_lines: 0 };
        Camera {
            on: None,
            writer: false,
            preview: 0,
            ring: Ring::new(),
            auto: Auto::new(0),
            shutter: dark,
            old_shutter: dark,
            focus: Focus::fixed(),
            place: Place::MIDDLE,
            point: 0,
            waited: 0,
            told: false,
            dropped: false,
            polled: 0,
            ended: 0,
            naming: None,
            clean: false,
            lost: 0,
            seen: 0,
        }
    }
}
static mut CAMERA: Camera = Camera::new();
/// Camera has one thread.
fn camera() -> &'static mut Camera {
    unsafe { &mut *core::ptr::addr_of_mut!(CAMERA) }
}

/// The next test's phone.
#[cfg(test)]
pub fn reset() {
    *camera() = Camera::new();
}

/// This backend's words of the shared page, for the log (runtime/open/device.rs `camera`):
/// the CSID's receiver status, packets received, the address TFE0 wrote last, focus and exposure.
const W_RECEIVER: usize = 20;
const W_PACKETS: usize = 21;
const W_WRITTEN: usize = 22;
const W_AUX: usize = 23;
/// Every CSID RDI0 status bit seen since the stream began, and frames lost.
const W_SEEN: usize = 36;
const W_LOST: usize = 37;

#[inline]
fn rmw(addr: usize, mask: u32, val: u32) {
    wr(addr, (rd(addr) & !mask) | (val & mask));
}
fn delay_us(us: u32) {
    // 19.2 MHz counter -> ~20 ticks/us
    let wait = (us as u64).saturating_mul(20);
    let start = ticks();
    while ticks().wrapping_sub(start) < wait {}
}
fn delay_ms(ms: u32) {
    delay_us(ms.saturating_mul(1000));
}
fn poll(addr: usize, mask: u32, want: u32, timeout_us: u32) -> bool {
    let wait = (timeout_us as u64).saturating_mul(20);
    let start = ticks();
    loop {
        if rd(addr) & mask == want {
            return true;
        }
        if ticks().wrapping_sub(start) >= wait {
            return false;
        }
    }
}

// ---------- TLMM helpers ----------
fn gpio_set(base: usize, high: bool) {
    rmw(base + 4, 1 << 1, if high { 1 << 1 } else { 0 });
}
fn gpio_dir_out(base: usize, high: bool) {
    gpio_set(base, high);
    rmw(base, 1 << 9, 1 << 9);
}
fn gpio_dir_in(base: usize) {
    rmw(base, 1 << 9, 0);
}
fn pin_state(base: usize, v: u32) {
    rmw(base, 0xf << 2, v);
    rmw(base, 0x3 | (0x7 << 6), v);
}

// ---------- GCC / GPLL9 / GDSC ----------
fn gdsc_on() -> bool {
    rmw(GCC_TOP + 0x04, 1, 0);
    delay_us(1);
    poll(GCC_TOP + 0x04, 1 << 31, 1 << 31, 5000)
}
fn gdsc_off() {
    rmw(GCC_TOP + 0x04, 1, 1);
    delay_us(10);
    let _ = poll(GCC_TOP + 0x04, 1 << 31, 0, 5000);
}
fn branch(cbcr: usize, on: bool) -> bool {
    rmw(cbcr, 1, if on { 1 } else { 0 });
    poll(cbcr, 1 << 31, if on { 0 } else { 1 << 31 }, 2000)
}
fn rcg_configure(cmd: usize, cfg: u32, mnd: Option<(u32, u32, u32)>) -> bool {
    if let Some((m, n, d)) = mnd {
        rmw(cmd + 0x08, 0xff, m);
        rmw(cmd + 0x0c, 0xff, n);
        rmw(cmd + 0x10, 0xff, d);
    }
    rmw(cmd + 0x04, 0x10_371f, cfg);
    rmw(cmd, 1, 1);
    poll(cmd, 1, 0, 2000)
}
fn zonda_enable() -> bool {
    // Configure GPLL9 if not already locked.
    if rd(GCC_GPLL9) & (1 << 31) == 0 {
        wr(GCC_GPLL9 + 0x04, 0x4b);
        wr(GCC_GPLL9 + 0x10, 0x0820_0800);
        wr(GCC_GPLL9 + 0x14, 0x0502_2011);
        wr(GCC_GPLL9 + 0x18, 0x0800_0000);
        wr(GCC_GPLL9 + 0x0c, 0x301);
        rmw(GCC_GPLL9, 1 << 1, 0);
        rmw(GCC_GPLL9, 1 << 0, 0);
        wr(GCC_GPLL9 + 0x28, 0);
        rmw(GCC_GPLL9, 1 << 2, 1 << 2);
        rmw(GCC_GPLL9, 1 << 1, 1 << 1);
        delay_us(1);
        rmw(GCC_GPLL9, 1 << 2, 1 << 2);
        wr(GCC_GPLL9 + 0x28, 1);
        let cfa = rd(GCC_GPLL9 + 0x1c) & (1 << 16) != 0;
        let lock_bit = if cfa { 1 << 29 } else { 1 << 31 };
        if !poll(GCC_GPLL9, lock_bit, lock_bit, 2000) {
            return false;
        }
        rmw(GCC_GPLL9 + 0x0c, 0xf, 0xf);
        rmw(GCC_GPLL9, 1, 1);
    }
    true
}

// ---------- CCI0: master 0 (rear sensor and lens), master 1 (front sensor), each through its queue 1 ----------
const CCI_RESET_CMD: usize = 0x004;
const CCI_QUEUE_START: usize = 0x008;
const CCI_HALT_REQ: usize = 0x034;
const CCI_IRQ_GLOBAL_CLEAR: usize = 0xc00;
const CCI_IRQ_MASK_0: usize = 0xc04;
const CCI_IRQ_CLEAR_0: usize = 0xc08;
const CCI_IRQ_STATUS_0: usize = 0xc0c;
const CCI_IRQ_MASK_1: usize = 0xc10;
const CCI_IRQ_CLEAR_1: usize = 0xc14;
const CCI_IRQ_STATUS_1: usize = 0xc18;
const CCI_RST_DONE: u32 = 0x0100_0000;

struct Master {
    /// Its timing registers, its read FIFO's data (level at +4, threshold at +8) and its queue 1.
    timing: usize,
    read: usize,
    queue: usize,
    start: u32,
    halt: u32,
    halted: u32,
    read_done: u32,
    report: u32,
    error: u32,
}
const EXEC: usize = 0x0;
const CURRENT: usize = 0x4;
const LOAD: usize = 0x10;
static M0: Master = Master {
    timing: 0x100, read: 0x118, queue: 0x400, start: 0x2, halt: 1, halted: 1 << 25,
    read_done: 1, report: 1 << 8, error: 0x1800_0ee6,
};
static M1: Master = Master {
    timing: 0x200, read: 0x218, queue: 0x600, start: 0x8, halt: 2, halted: 1 << 26,
    read_done: 1 << 12, report: 1 << 20, error: 0x60ee_6000,
};
/// Clocks for 1 MHz (the rear sensor's tables) and 400 kHz (the lens driver, the front sensor).
static FAST_PLUS: [u32; 5] = [0x0010_0016, 0x0011_0012, 0x0010_000f, 0x18, 0x33];
static FAST: [u32; 5] = [0x0026_0038, 0x0028_0028, 0x0016_0023, 0x3e, 0x63];

fn cci_ack() {
    let s0 = rd(CCI0 + CCI_IRQ_STATUS_0);
    let s1 = rd(CCI0 + CCI_IRQ_STATUS_1);
    wr(CCI0 + CCI_IRQ_CLEAR_0, s0);
    wr(CCI0 + CCI_IRQ_CLEAR_1, s1);
    wr(CCI0 + CCI_IRQ_GLOBAL_CLEAR, 1);
}
fn cci_init() -> bool {
    let ver = rd(CCI0);
    wr(CCI0 + CCI_RESET_CMD, 0x0f73_f3f7);
    wr(CCI0 + CCI_RESET_CMD, 1);
    if !poll(CCI0 + CCI_IRQ_STATUS_0, CCI_RST_DONE, CCI_RST_DONE, 500_000) {
        return false;
    }
    cci_ack();
    wr(CCI0 + CCI_IRQ_MASK_0, 0x7fff_7ff7);
    wr(CCI0 + CCI_IRQ_CLEAR_0, 0x7fff_7ff7);
    wr(CCI0 + CCI_IRQ_MASK_1, 0x0011_0000);
    wr(CCI0 + CCI_IRQ_CLEAR_1, 0x0011_0000);
    wr(CCI0 + CCI_IRQ_GLOBAL_CLEAR, 1);
    if ver != 0x1002_0009 {
        wr(CCI0 + M0.read + 8, 0x30);
        wr(CCI0 + M1.read + 8, 0x30);
    }
    true
}
impl Master {
    fn speed(&self, clocks: &[u32; 5]) {
        for (i, &v) in clocks.iter().enumerate() {
            wr(CCI0 + self.timing + 4 * i, v);
        }
    }
    fn recover(&self) {
        cci_ack();
        wr(CCI0 + CCI_HALT_REQ, self.halt);
        let _ = poll(CCI0 + CCI_IRQ_STATUS_0, self.halted, self.halted, 100_000);
        cci_ack();
        wr(CCI0 + CCI_RESET_CMD, 0x3f1);
        if poll(CCI0 + CCI_IRQ_STATUS_0, CCI_RST_DONE, CCI_RST_DONE, 200_000) {
            cci_ack();
        }
    }
    /// Run a queue: the device's address, the lock, `body`, the unlock and `tail`; until `done`.
    fn run(&self, address: u32, body: &[u32], tail: &[u32], done: u32, timeout_us: u32) -> bool {
        let queue = CCI0 + self.queue;
        if rd(queue + CURRENT) != 0 {
            self.recover();
        }
        for part in [&[0x1 | address << 4 | 3 << 16, 0x6], body, &[0x7], tail] {
            for &word in part {
                wr(queue + LOAD, word);
            }
        }
        wr(queue + EXEC, rd(queue + CURRENT));
        wr(CCI0 + CCI_QUEUE_START, self.start);
        let (start, wait) = (ticks(), timeout_us as u64 * 20);
        loop {
            let status = rd(CCI0 + CCI_IRQ_STATUS_0);
            if status & self.error == 0 && status & done != 0 {
                return true;
            }
            if status & self.error != 0 || ticks().wrapping_sub(start) >= wait {
                self.recover();
                return false;
            }
        }
    }
    /// Write up to four bytes, the register's address first.
    fn write(&self, address: u32, bytes: &[u8]) -> bool {
        let mut words = [0x9 | (bytes.len() as u32) << 4, 0];
        for (i, &b) in bytes.iter().enumerate() {
            words[(i + 1) / 4] |= (b as u32) << (8 * ((i + 1) % 4));
        }
        // Then a report, which raises the interrupt.
        let ok = self.run(address, &words[..1 + bytes.len() / 4], &[0x8 | 1 << 8], self.report, 100_000);
        if ok {
            cci_ack();
        }
        ok
    }
    /// Read `count` (1 or 2) bytes from a register, whose address is `register`.
    fn read(&self, address: u32, register: &[u8], count: u32) -> Option<u32> {
        let mut word = 0xb | (register.len() as u32) << 4;
        for (i, &b) in register.iter().enumerate() {
            word |= (b as u32) << (8 * (i + 1));
        }
        if !self.run(address, &[word, 0xa | count << 4], &[], self.read_done, 200_000) {
            return None;
        }
        if rd(CCI0 + self.read + 4) == 0 {
            self.recover();
            return None;
        }
        let d = rd(CCI0 + self.read);
        cci_ack();
        Some(if count == 1 { d >> 8 & 0xff } else { (d >> 8 & 0xff) << 8 | d >> 16 & 0xff })
    }
}

fn rear_write(register: u16, value: u16) -> bool {
    let (r, v) = (register.to_be_bytes(), value.to_be_bytes());
    M0.write(REAR_ADDRESS, &[r[0], r[1], v[0], v[1]])
}
fn rear_write8(register: u16, value: u8) -> bool {
    let r = register.to_be_bytes();
    M0.write(REAR_ADDRESS, &[r[0], r[1], value])
}
fn rear_table(table: &[[u16; 2]]) -> bool {
    table.iter().all(|&[register, value]| {
        if register == 0xffff {
            delay_us(value as u32);
            return true;
        }
        rear_write(register, value)
    })
}
fn front_write(register: u8, value: u8) -> bool {
    M1.write(FRONT_ADDRESS, &[register, value])
}
fn front_table(table: &[[u8; 2]]) -> bool {
    table.iter().all(|&[register, value]| {
        if register == 0xff {
            delay_ms(value as u32);
            return true;
        }
        front_write(register, value)
    })
}
fn stream(front: bool, on: bool) -> bool {
    if front {
        return front_table(if on { &front_tables::STREAM_ON } else { &front_tables::STREAM_OFF });
    }
    // Stock streamOn and streamOff: the direct page, then the mode register.
    rear_write(0x6028, 0x4000) && (!on || rear_write8(0x0101, 0x03)) && rear_write8(0x0100, on as u8)
}

// ---------- exposure and the lens ----------
fn expose(sensor: &Sensor, s: &Shutter) {
    if !sensor.front {
        // Held as a group, so one frame gets all three.
        let _ = rear_write8(0x0104, 1);
        rear_exposure(s);
        let _ = rear_write8(0x0104, 0);
        return;
    }
    // Stock FillExposureSettings: page 1, the lines added to the frame x 2, gain x 16,
    // the shutter's lines x 2, then the latch.
    let extra = (s.frame_lines - sensor.limits.frame_lines) * 2;
    let lines = s.lines * 2;
    for (register, value) in [
        (0xfd, 0x01),
        (0x05, extra >> 8),
        (0x06, extra),
        (0x24, s.gain / 2),
        (0x02, lines >> 16),
        (0x03, lines >> 8),
        (0x04, lines & 0xfe),
        (0x01, 0x01),
    ] {
        let _ = front_write(register, value as u8);
    }
}
/// Frame length, shutter, gain x 32.
fn rear_exposure(s: &Shutter) {
    let _ = rear_write(0x0340, s.frame_lines as u16);
    let _ = rear_write(0x0202, s.lines as u16);
    let _ = rear_write(0x0204, s.gain as u16);
}

const LENS_ADDRESS: u32 = 0x0c; // GT9764BA (8-bit 0x18)
fn lens(at: u16) -> bool {
    let at = at.min(1023).to_be_bytes();
    M0.write(LENS_ADDRESS, &[0x03, at[0], at[1]])
}
/// Power the lens driver (GPIO 26, AFVDD) and set it up; it answers at 400 kHz.
fn lens_start() -> bool {
    M0.speed(&FAST);
    pin_state(GPIO_VAF, 0x0);
    gpio_dir_out(GPIO_VAF, true);
    delay_ms(12);
    let _ = M0.write(LENS_ADDRESS, &[0x02, 0x01]); // power-down reset
    delay_ms(1);
    let _ = M0.write(LENS_ADDRESS, &[0x02, 0x00]); // active
    delay_ms(1);
    M0.write(LENS_ADDRESS, &[0x02, 0x02]) // ringing control on
        && M0.write(LENS_ADDRESS, &[0x06, 0x62]) // Motorola's SAC mode
        && M0.write(LENS_ADDRESS, &[0x07, 0x01]) // and prescaler
        && lens(Focus::sweep(0).at)
}

// ---------- PM6125 GPIO1: the front sensor's 1.2 V DVDD (camera_ldo_8m_dvdd), through Power ----------
// Power drives the pin (services/power/motor.rs DVDD_PIN): only once the SPMI arbiter's table gives
// PM6125 GPIO1 APID 0x95 alone, set up as Linux does (level low, a digital output, enabled), each
// level read back. (Until 9 December this wrote MODE_CTL 0x90/0x10 and EN_CTL 0x80 on APID 0x94's
// channel, which the table gives PPID 0x062, not GPIO1.) Power's answer is kept on the shared page,
// words DVDD_WORDS.. (the pin's report, motor.rs `Survey::report`) and DVDD_WORDS + 10 (the reply's
// op << 8 | state), for the Open Runtime's log (runtime/open/device.rs `camera`).
const POWER_SLOT: u32 = 6;
pub const DVDD_WORDS: usize = 24;

fn pmic_gpio1_set(high: bool) {
    use crate::protocol::{Message, CAMERA_DVDD, EXECUTE};
    let r = Message::new(EXECUTE, CAMERA_DVDD, u32::from(high)).call(POWER_SLOT);
    let mut report = [0u8; 40];
    report[..32].copy_from_slice(&r.data);
    report[32..].copy_from_slice(&r.tail);
    for (i, w) in report.chunks_exact(4).enumerate() {
        shared::set(DVDD_WORDS + i, u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
    }
    shared::set(DVDD_WORDS + 10, r.op << 8 | (r.value & 0xff));
}

// ---------- power, clocks ----------
/// A clock to set up: a source (its configuration) or, with none, a gate, whose
/// refusal is the error given.
struct Clock(usize, u32, u32);
/// The camera block's clocks after its power, in order. The sensor's own three
/// follow by `phy_clocks`.
static CLOCKS: [Clock; 14] = [
    Clock(GCC_MM_AHB + 0x08, 0, 18),
    Clock(GCC_TOP + 0x28, 0, 3),
    Clock(GCC_TOP + 0x10, 0x10e, 0), // AHB 80 MHz
    Clock(GCC_TOP + 0x2c, 0x203, 0), // AXI 150 MHz (GPLL0_OUT_EVEN/2)
    Clock(GCC_TOP + 0x44, 0, 10),
    Clock(GCC_TOP + 0x54, 0, 11), // NRT AXI
    Clock(GCC_TOP + 0x5c, 0, 12), // RT AXI (TFE0's writes)
    Clock(GCC_CCI0 + 0x18, 0, 4),
    Clock(GCC_CCI0 + 0x00, 0x20f, 0), // CCI0 37.5 MHz
    Clock(GCC_TFE0 + 0x64, 0x103, 0), // CPHY RX 300 MHz (GPLL0_OUT_MAIN/2)
    Clock(GCC_TFE0 + 0x7c, 0, 14),
    Clock(GCC_TFE0 + 0x04, 0x103, 0), // TFE0 300 MHz
    Clock(GCC_TFE0 + 0x1c, 0, 16),
    Clock(GCC_TFE0 + 0x94, 0x103, 0), // TFE0 CSID 300 MHz
];
/// CSI0PHYTIMER or CSI2PHYTIMER (300 MHz from GPLL0_EVEN/1) and CSIPHY0's or CSIPHY2's clock.
fn phy_clocks(front: bool) -> (usize, usize) {
    if front { (GCC_PHYTIMER + 0x38, GCC_TFE0 + 0x90) } else { (GCC_PHYTIMER, GCC_TFE0 + 0x88) }
}
fn clocks_on(front: bool) -> Result<(), u32> {
    let (timer, phy) = phy_clocks(front);
    for Clock(at, config, error) in CLOCKS.iter().chain(&[
        Clock(GCC_TFE0 + 0xac, 0, 17),
        Clock(timer, 0x201, 0),
        Clock(timer + 0x18, 0, 13),
        Clock(phy, 0, 15),
    ]) {
        if *config != 0 {
            let _ = rcg_configure(*at, *config, None);
        } else if !branch(*at, true) {
            return Err(*error);
        }
    }
    Ok(())
}
/// The sensor's clock (24 MHz) at `at` (its source; the gate is 0x18 on).
fn mclk_on(at: usize) -> Result<(), u32> {
    if !gdsc_on() {
        return Err(1);
    }
    if !zonda_enable() {
        return Err(2);
    }
    let _ = rcg_configure(at, 0x2501, Some((0x1, 0xf1, 0xf0)));
    if !branch(at + 0x18, true) {
        return Err(5);
    }
    delay_ms(1);
    Ok(())
}
fn power_on(front: bool) -> Result<(), u32> {
    let supplies: &[usize] = if front { &[GPIO_VIO, GPIO_VANA1] } else { &[GPIO_VIO, GPIO_VANA, GPIO_VDIG] };
    for &base in supplies {
        pin_state(base, 0x0);
        gpio_dir_out(base, false);
    }
    let (mclk, reset) = if front { (GPIO_MCLK1, GPIO_RESET1) } else { (GPIO_MCLK, GPIO_RESET) };
    gpio_dir_in(mclk);
    gpio_dir_out(reset, false);
    pin_state(mclk, 0x4);
    pin_state(reset, 0x0);
    if front {
        pmic_gpio1_set(false);
    }
    delay_ms(1);
    if front {
        mclk_on(GCC_MCLK0 + 0x1c)?;
        gpio_set(GPIO_VANA1, true);
        delay_ms(1);
        pmic_gpio1_set(true);
        delay_ms(1);
        gpio_set(GPIO_VIO, true);
        delay_ms(4);
        gpio_set(reset, true);
        delay_ms(10);
    } else {
        mclk_on(GCC_MCLK0)?;
        gpio_set(GPIO_VIO, true);
        delay_ms(1);
        gpio_set(GPIO_VDIG, true);
        delay_ms(5);
        gpio_set(GPIO_VANA, true);
        delay_ms(4);
        gpio_set(reset, true);
        delay_ms(17);
    }
    Ok(())
}
fn power_off(front: bool) {
    if front {
        gpio_set(GPIO_RESET1, false);
        delay_ms(3);
        gpio_set(GPIO_VIO, false);
        delay_ms(1);
        pmic_gpio1_set(false);
        delay_ms(1);
        gpio_set(GPIO_VANA1, false);
    } else {
        gpio_set(GPIO_RESET, false);
        delay_ms(3);
        gpio_set(GPIO_VAF, false);
        gpio_set(GPIO_VANA, false);
        delay_ms(5);
        gpio_set(GPIO_VDIG, false);
        delay_ms(1);
        gpio_set(GPIO_VIO, false);
    }
    let (timer, phy) = phy_clocks(front);
    for gate in [
        GCC_MCLK0 + if front { 0x34 } else { 0x18 },
        phy,
        timer + 0x18,
        GCC_TFE0 + 0xac,
        GCC_TFE0 + 0x1c,
        GCC_TFE0 + 0x7c,
        GCC_CCI0 + 0x18,
        GCC_TOP + 0x5c,
        GCC_TOP + 0x54,
        GCC_TOP + 0x44,
        GCC_TOP + 0x28,
    ] {
        let _ = branch(gate, false);
    }
    // The block's power goes too, so TFE0, its writer and CSID0 start from reset next time.
    gdsc_off();
    delay_ms(5);
}

// ---------- the receiver ----------
/// qcom,csiphy-v1.2.1 as a D-PHY (cam_csiphy_core.c, cam_csiphy_1_2_1_hwreg.h): the
/// clock lane and two data lanes at CSIPHY2, four at CSIPHY0.
fn csiphy_start(front: bool, settle: u32) {
    let phy = if front { CSIPHY2 } else { CSIPHY0 };
    wr(phy + 0x0800, 0x01);
    delay_us(10);
    wr(phy + 0x0800, 0x00);
    delay_us(10);
    // The lanes and the global start come before each lane's own registers.
    wr(phy + 0x0814, if front { 0x85 } else { 0xd5 });
    wr(phy + 0x0818, 0x01);
    wr(phy + 0x081c, 0x02);
    wr(phy + 0x0800, 0x03);
    delay_ms(1);
    wr(phy + 0x0800, 0x02);
    static LANES: [(usize, usize, bool); 5] = [
        (0x0000, 0x0900, false),
        (0x0700, 0x0c80, true), // the clock
        (0x0200, 0x0a00, false),
        (0x0400, 0x0b00, false),
        (0x0600, 0x0c00, false),
    ];
    for &(base, aux, clock) in &LANES[..if front { 3 } else { 5 }] {
        let (lane, aux) = (phy + base, phy + aux);
        wr(lane + 0x30, 0x00);
        wr(aux + 0x00, 0x05);
        wr(aux + 0x08, 0x10);
        wr(aux + 0x04, 0x00);
        wr(aux + 0x04, 0x07);
        wr(lane + 0x04, 0x0c);
        wr(lane + 0x2c, 0x01);
        wr(lane + 0x34, 0x07);
        wr(lane + 0x10, 0x02);
        wr(lane + 0x1c, 0x08);
        wr(lane + 0x3c, 0xb8);
        wr(lane + 0x08, settle);
        wr(lane + 0x00, if clock { 0x80 } else { 0x8d });
        if clock {
            wr(lane + 0x0c, 0xa5);
        }
        wr(lane + 0x38, if clock { 0x1f } else { 0xfe });
        wr(lane + 0x14, 0x80);
        if clock {
            wr(lane + 0x28, 0x04);
        }
        wr(phy + 0x0800, 0x02);
        wr(phy + 0x0884, 0x01);
    }
}

// CSID0 and TFE0, from TFE0's page: status and clear of the receiver and of RDI0.
const RX_STATUS: usize = TFE0 + 0x0020;
const RX_CLEAR: usize = TFE0 + 0x0028;
const RDI_STATUS: usize = TFE0 + 0x0040;
const RDI_CLEAR: usize = TFE0 + 0x0048;
const IRQ_CMD: usize = TFE0 + 0x0080;
const RX_PACKETS: usize = TFE0 + 0x0160;
const RDI_CTRL: usize = TFE0 + 0x0308;
const REG_UPDATE: usize = TFE0 + 0x102c;
const WM: usize = TFE0 + 0x2300; // bus client 7, RDI0's writer
const WM_ADDRESS: usize = WM + 0x04;
const WM_WRITTEN: usize = WM + 0x68;
/// RDI0's last line has come in.
const INPUT_EOF: u32 = 1 << 9;

fn clear_rdi(status: u32) {
    wr(RDI_CLEAR, status);
    wr(IRQ_CMD, 1);
}
/// Name the buffer of the next frame to begin.
fn name(buffer: usize) {
    wr(WM_ADDRESS, address(buffer));
    wr(REG_UPDATE, 0x2);
}
fn address(buffer: usize) -> u32 {
    port::RAW_IOVA + (buffer * port::RAW_STEP) as u32
}
fn tfe_start(sensor: &Sensor, first: usize) {
    let raw = &sensor.raw;
    // 1. Reset CSID0.
    wr(TFE0 + 0x0010, 0x1f);
    let _ = poll(TFE0 + 0x0070, 1, 1, 10_000);
    wr(TFE0 + 0x0078, 0xffff_ffff);
    wr(IRQ_CMD, 1);
    // 2. The receiver: four lanes from CSIPHY0 (PHY 1 here), or two from CSIPHY2 (PHY 3).
    let lanes = if sensor.front { 1 | 0x10 << 4 | 3 << 20 } else { 3 | 0x3210 << 4 | 1 << 20 };
    wr(TFE0 + 0x0100, lanes);
    wr(TFE0 + 0x0104, 1 << 6 | 1); // MISR and ECC
    wr(TFE0 + 0x0024, 0x0fff_ffff);
    // The PHY's bridge, as a D-PHY.
    let ppi = if sensor.front { PPI2 } else { PPI0 };
    wr(ppi + 0x007c, 1);
    let _ = poll(ppi + 0x0068, 1, 1, 5_000);
    wr(ppi + 0x0074, 0xf);
    wr(ppi + 0x0078, 1);
    wr(ppi + 0x0060, 0x70);
    // 3. RDI0: virtual channel 0, data type 0x2b (RAW10), passed through packed (0xf), on.
    wr(TFE0 + 0x0300, 0x2b << 16 | 0xf << 12 | 1 << 31);
    wr(TFE0 + 0x0304, 1);
    wr(TFE0 + 0x03b0, 0x9);
    wr(RDI_CTRL, 1); // from the next frame's start
    wr(TFE0 + 0x0044, 0x3ffff);
    clear_rdi(0xffff_ffff);
    // 4. TFE0's RDI0 module.
    wr(TFE0 + 0x1018, 0);
    wr(TFE0 + 0x101c, 0);
    wr(TFE0 + 0x1460, 1);
    // 5. Its writer, line by line: the width in 64-bit words, the height, the stride.
    wr(WM + 0x1c, 0x0f);
    wr(WM_ADDRESS, address(first));
    wr(WM + 0x08, raw.bytes() as u32);
    wr(WM + 0x0c, (raw.height as u32) << 16 | ((raw.width * 10 + 63) / 64) as u32);
    wr(WM + 0x10, 0);
    wr(WM + 0x14, raw.stride as u32);
    wr(WM + 0x18, 0x0a); // MIPI RAW10
    wr(WM + 0x30, 0);
    wr(WM + 0x34, 1);
    wr(WM + 0x38, 0);
    wr(WM + 0x3c, 1); // keep every frame (0 drops them all)
    wr(WM, 1);
    wr(REG_UPDATE, 0x2);
}

// ---------- services/camera/process.rs's backend ----------
/// This backend sets the exposure itself, from whole frames.
pub const OWN_EXPOSURE: bool = true;
pub fn init() {}
pub fn set_exposure(_level: u32) {}

pub fn start(_level: u32) -> Result<Format, u32> {
    let sensor: &'static Sensor = if shared::get(shared::W_FACING) != 0 { &FRONT } else { &REAR };
    let c = camera();
    // `stop` undoes whatever was reached, so a failed start leaves nothing powered.
    c.on = Some(sensor);
    let front = sensor.front;
    power_on(front)?;
    clocks_on(front)?;
    let (sda, scl) = if front { (GPIO_SDA1, GPIO_SCL1) } else { (GPIO_SDA, GPIO_SCL) };
    pin_state(sda, 0x7);
    pin_state(scl, 0x7);
    if !cci_init() {
        return Err(6);
    }
    M0.speed(&FAST_PLUS);
    M1.speed(&FAST);
    let id = if front { front_probe() } else { rear_probe() };
    if id != sensor.id {
        return Err((if front { 0x20000 } else { 0x10000 }) | id);
    }
    let (init, full) = if front {
        (front_table(&front_tables::INIT), front_table(&front_tables::FULL))
    } else {
        (rear_table(&rear_tables::INIT), rear_table(&rear_tables::FULL))
    };
    if !init {
        return Err(7);
    }
    if !full {
        return Err(8);
    }
    if !c.clean {
        port::drop_lines(port::RAW, 3 * port::RAW_STEP);
        c.clean = true;
    }
    c.writer = true;
    csiphy_start(front, 24);
    tfe_start(sensor, c.ring.begin());
    // An indoor exposure to begin with: the longest shutter of a full-speed frame, twice amplified.
    c.auto = Auto::new((sensor.limits.frame_lines - sensor.limits.margin) * 64);
    c.shutter = sensor.limits.split(c.auto.exposure);
    c.old_shutter = c.shutter;
    if !front {
        rear_exposure(&c.shutter);
    }
    if !stream(front, true) {
        return Err(9);
    }
    c.focus = if front || !lens_start() { Focus::fixed() } else { Focus::sweep(14) };
    expose(sensor, &c.shutter);
    let settle = settle(front);
    (c.place, c.point) = (Place::MIDDLE, shared::get(shared::W_POINT));
    (c.waited, c.lost, c.seen) = (0, 0, 0);
    (c.polled, c.ended, c.naming) = (ticks(), ticks(), None);
    shared::set(W_AUX, settle << 16);
    Ok(Format {
        width: sensor.raw.width as u32 / 2,
        height: sensor.raw.height as u32 / 2,
        stride: sensor.raw.width as u32 / 2,
        format: FORMAT_RAW8 | sensor.bayer,
        sensor: sensor.id,
    })
}
fn rear_probe() -> u32 {
    let mut id = 0;
    for _ in 0..5 {
        id = M0.read(REAR_ADDRESS, &[0, 0], 2).unwrap_or(id);
        if id == REAR_ID {
            break;
        }
        delay_ms(2);
    }
    id
}
fn front_probe() -> u32 {
    let mut id = 0;
    for _ in 0..8 {
        if front_write(0xfd, 0x00) {
            if let (Some(hi), Some(lo)) = (M1.read(FRONT_ADDRESS, &[0x01], 1), M1.read(FRONT_ADDRESS, &[0x02], 1)) {
                id = hi << 8 | lo;
                if id == FRONT_ID {
                    break;
                }
            }
        }
        delay_ms(3);
    }
    id
}
/// The PHY's settle count with which packets arrive: stock's 24, or the first of the others.
fn settle(front: bool) -> u32 {
    for settle in [24, 30, 36, 18, 42] {
        if settle != 24 {
            csiphy_start(front, settle);
            wr(RX_CLEAR, 0x0fff_ffff);
            clear_rdi(0xffff_ffff);
        }
        // Several frames' time: the first comes a while after the stream is turned on.
        let start = ticks();
        while ticks().wrapping_sub(start) < 150 * TICKS_MS {
            if rd(RX_PACKETS) > 0 {
                return settle;
            }
            delay_ms(1);
        }
    }
    0
}

pub fn stop() {
    let c = camera();
    let Some(sensor) = c.on.take() else { return };
    c.naming = None;
    if core::mem::take(&mut c.writer) {
        let _ = stream(sensor.front, false);
        wr(WM, 0);
        wr(REG_UPDATE, 0x2);
        wr(RDI_CTRL, 0);
        wr(TFE0 + 0x0100, 0);
        delay_ms(5);
    }
    power_off(sensor.front);
}

pub fn invalidate(_offset: usize, _len: usize) {}

/// The next preview goes to `offset` in the window.
pub fn arm(offset: usize) {
    camera().preview = offset;
}

/// Look at the hardware; true once a new preview is where `arm` said.
pub fn frame_done() -> bool {
    let c = camera();
    let Some(sensor) = c.on.filter(|_| c.writer) else { return false };
    let now = ticks();
    let before = core::mem::replace(&mut c.polled, now);
    name_next(c, now);
    let status = rd(RDI_STATUS);
    c.seen |= status;
    shared::set(W_RECEIVER, rd(RX_STATUS));
    shared::set(W_PACKETS, rd(RX_PACKETS));
    shared::set(W_WRITTEN, rd(WM_WRITTEN));
    shared::set(W_SEEN, c.seen);
    if status & INPUT_EOF == 0 {
        // Frames stopped coming: begin again with the next one, so the preview cannot freeze.
        if now.wrapping_sub(c.ended) > 250 * TICKS_MS {
            c.ended = now;
            c.lost += 1;
            shared::set(W_LOST, c.lost);
            c.naming = None;
            wr(RX_CLEAR, 0x0fff_ffff);
            clear_rdi(0xffff_ffff);
            wr(RDI_CTRL, 1);
            name(c.ring.begin());
        }
        return false;
    }
    clear_rdi(status);
    c.ended = now;
    let time = |lines: u32| lines as u64 * sensor.limits.line_ns as u64 * 192 / 10_000;
    let (a, b, active) = (time(c.shutter.frame_lines), time(c.old_shutter.frame_lines), time(sensor.raw.height as u32));
    c.naming = Some(frame::naming(before, now, (a.min(b) - active, a.max(b) - active), a.min(b), TICKS_MS / 2));
    let Some(done) = c.ring.ended() else {
        c.lost += 1;
        shared::set(W_LOST, c.lost);
        return false;
    };
    match c.ring.still {
        frame::Still::Wanted => c.waited += 1,
        frame::Still::Held if c.dropped => c.ring.still = frame::Still::Free,
        _ => {}
    }
    develop(c, sensor, done);
    true
}

/// Name the next frame's buffer once the running frame has surely begun; not at
/// all when the next may have begun as well (its frame is then lost, not mixed).
fn name_next(c: &mut Camera, now: u64) {
    let Some((from, until)) = c.naming else { return };
    if from >= until || now >= until {
        c.naming = None;
    } else if now >= from {
        c.naming = None;
        name(c.ring.name(c.auto.settled() && c.focus.settled() || c.waited > PATIENCE));
    }
}

/// Look where somebody touched the picture (the runtime's words): at once, whatever was looked at before.
fn look(c: &mut Camera) {
    let point = shared::get(shared::W_POINT);
    if point == c.point {
        return;
    }
    c.point = point;
    let at = shared::get(shared::W_POINT_AT);
    c.place = if point == 0 { Place::MIDDLE } else { Place::touched(at & 0xffff, at >> 16) };
    if c.focus.moves() {
        c.focus = Focus::sweep(1);
        let _ = lens(c.focus.at);
    }
}

/// The preview from a raw frame, and what it says about exposure and focus.
fn develop(c: &mut Camera, sensor: &Sensor, buffer: usize) {
    let raw = &sensor.raw;
    let src = port::raw(buffer);
    let (width, height) = (raw.width / 2, raw.height / 2);
    let mut light = Light::default();
    let mut cell = 0;
    while cell * 4 < raw.height {
        // The first two lines of every four: both colours of each line's pair.
        let from = unsafe { src.add(cell * 4 * raw.stride) };
        port::drop_lines(from as usize, 2 * raw.stride);
        for i in 0..2 {
            let to = port::window(c.preview + (cell * 2 + i) * width);
            unsafe { frame::bin_line(from.add(i * raw.stride), to, raw.width) };
        }
        if cell % 8 == 4 {
            let line = unsafe { core::slice::from_raw_parts(port::window(c.preview + cell * 2 * width), width) };
            light.line(line, cell * 2, height, sensor.green, &c.place);
        }
        cell += 1;
    }
    if c.auto.settled() {
        c.old_shutter = c.shutter;
    }
    // Neither changes under a still that is on its way.
    if c.ring.still != frame::Still::Coming {
        look(c);
        let lighter = if c.place.is_touched() { shared::get(shared::W_LIGHTER) as i32 } else { 0 };
        if let Some(shutter) = c.auto.frame(&light, &sensor.limits, lighter) {
            c.shutter = shutter;
            expose(sensor, &shutter);
        }
        let noise = 3 + (c.shutter.gain / 128) as i32;
        let score = unsafe { frame::sharpness(src, raw, sensor.green, noise, &c.place) };
        let sharp = c.focus.settled();
        if let Some(at) = c.focus.frame(score, light.level()) {
            let _ = lens(at);
            // It was sharp and looks again: the picture is another one, and what was touched is gone.
            if sharp {
                c.place = Place::MIDDLE;
            }
        }
        let state = if !c.place.is_touched() { 2 } else if c.focus.settled() && c.auto.settled() { 1 } else { 0 };
        shared::set(shared::W_POINT_STATE, c.point << 2 | state);
    }
    shared::set(shared::W_EXPOSURE, sensor.limits.micros(c.shutter.lines));
    shared::set(shared::W_GAIN, c.shutter.gain * 8);
    shared::set(W_AUX, (c.focus.settled() as u32) << 31 | c.focus.at as u32);
}

// ---------- stills ----------
/// Take the next frame that suits; false while no sensor streams or the last still is in use.
pub fn still_request() -> bool {
    let c = camera();
    match c.ring.still {
        _ if !c.writer => return false,
        frame::Still::Free => c.ring.still = frame::Still::Wanted,
        // One nobody waited for is on its way: that one.
        frame::Still::Coming if c.dropped => {}
        _ => return false,
    }
    (c.waited, c.told, c.dropped) = (0, false, false);
    true
}
/// The still, once, when it is whole.
pub fn still_take() -> Option<Still> {
    let c = camera();
    let sensor = c.on?;
    if c.ring.still != frame::Still::Held || c.told {
        return None;
    }
    c.told = true;
    // What the Open Runtime (or an earlier look here) cached of this memory is old.
    port::drop_lines(port::raw(frame::STILL) as usize, sensor.raw.bytes());
    Some(Still {
        offset: port::RAW - crate::process::WINDOW,
        format: Format {
            width: sensor.raw.width as u32,
            height: sensor.raw.height as u32,
            stride: sensor.raw.stride as u32,
            format: FORMAT_RAW10 | sensor.bayer,
            sensor: sensor.id,
        },
        exposure_us: sensor.limits.micros(c.shutter.lines),
        gain: c.shutter.gain * 8,
        lens: c.focus.at as u32,
    })
}
/// The Open Runtime is done with it, or nobody waits for it any more.
pub fn still_release() {
    let c = camera();
    // While it is on its way TFE0 still writes there: `frame_done` frees it then.
    if c.writer && c.ring.still == frame::Still::Coming {
        c.dropped = true;
    } else {
        c.ring.still = frame::Still::Free;
    }
}

pub fn preview(_f: &Format, _offset: usize) {}
pub fn request() -> Option<u32> {
    None
}
pub fn developer(_request: u32) {}
pub fn note_state(_state: u32, _frames: u32) {}
