//! Host tests (`make test-unit`) of the Moto G Play 2024's camera: the shipped
//! Camera service (services/camera/process.rs) and backend (camera.rs) on a
//! simulated phone. The phone is strict: a register outside the pages the
//! supervisor maps for Camera, a sensor spoken to without its supplies or clock,
//! or an I2C queue the controller would refuse, fails the test. It proves the
//! decisions and their order, not that the hardware agrees.
#![allow(dead_code)]

#[path = "../../runtime/protocol.rs"]
mod protocol;
#[path = "../../services/camera/process.rs"]
mod process;
#[path = "camera.rs"]
mod camera_backend;
#[path = "s5kjns_tables.rs"]
mod rear_tables;
#[path = "camera_frame.rs"]
mod frame;

/// What camera.rs calls the port: registers, time and memory of the phone below.
mod phone {
    use super::sim::{with, Phone};
    pub const RAW: usize = 0x0c00_0000;
    pub const RAW_STEP: usize = 0x0100_0000;
    pub const RAW_IOVA: u32 = 0x2000_0000;
    pub fn rd(addr: usize) -> u32 {
        with(|p| p.read(addr))
    }
    pub fn wr(addr: usize, val: u32) {
        with(|p| p.write(addr, val))
    }
    pub fn ticks() -> u64 {
        with(|p| {
            p.advance(20);
            p.now
        })
    }
    pub fn drop_lines(at: usize, bytes: usize) {
        with(|p| p.dropped(at, bytes))
    }
    pub fn raw(buffer: usize) -> *const u8 {
        with(|p| p.raw[buffer].as_ptr())
    }
    pub fn window(offset: usize) -> *mut u8 {
        with(|p| {
            assert!(offset < Phone::WINDOW, "a preview at {offset:#x} is outside the window");
            unsafe { p.window.as_mut_ptr().add(offset) }
        })
    }
}

mod sim {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::{Mutex, MutexGuard};

    pub const MS: u64 = 19_200;
    const GCC_TOP: usize = 0x0900_b000;
    const CCI: usize = 0x0901_0000;
    const TFE: usize = 0x0901_4000;

    /// A sensor on its I2C master: what was written, and what it streams.
    #[derive(Default)]
    pub struct Chip {
        pub regs: HashMap<u32, u32>,
        pub log: Vec<(u32, u32)>,
        pub streaming: bool,
    }
    /// What decides how a frame looks: read as the frame two before it begins.
    #[derive(Clone, Copy, Default)]
    struct Look {
        exposure: u64,
        lens: i64,
    }
    /// A part of the frame (its lines, and its groups of four pixels) with a light and a distance of its own.
    #[derive(Clone)]
    pub struct Other {
        pub lines: std::ops::Range<usize>,
        pub groups: std::ops::Range<usize>,
        pub scene: u64,
        pub sharp_at: i64,
    }
    pub struct Phone {
        pub now: u64,
        regs: HashMap<usize, u32>,
        pages: BTreeSet<usize>,
        pub raw: Vec<Vec<u8>>,
        pub window: Vec<u8>,
        queue: Vec<u32>,
        reply: Option<u32>,
        pub rear: Chip,
        pub front: Chip,
        pub lens: Vec<(u32, u32)>,
        pub dvdd: bool,
        /// The order supplies, clocks and resets changed in.
        pub order: Vec<&'static str>,
        /// The scene: raw counts (of 255) above black per 10^6 line-gains, and where the lens is sharp.
        pub scene: u64,
        pub sharp_at: i64,
        pub other: Option<Other>,
        /// The rear sensor's ID, for one that is not there.
        pub rear_id: u32,
        /// Frames begun, the running frame's buffer, when it began and its end.
        pub frames: u64,
        writing: usize,
        named: usize,
        began: Option<u64>,
        ended: bool,
        /// The running frame's look and length, and the next two frames' looks.
        looks: [Look; 3],
        length: u64,
        packets: u32,
        /// Which frame is in each buffer, and each buffer's lines still in the cache.
        pub holds: [u64; 3],
        pub stale: [bool; 3],
        /// The still's buffer must not be written while this is set.
        pub guard_still: bool,
        pub silent: bool,
    }
    static PHONE: Mutex<Option<Phone>> = Mutex::new(None);
    static TEST: Mutex<()> = Mutex::new(());
    pub fn with<T>(f: impl FnOnce(&mut Phone) -> T) -> T {
        f(PHONE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().unwrap())
    }
    /// A fresh phone, for one test at a time (the backend keeps its state in a static).
    pub fn boot() -> MutexGuard<'static, ()> {
        let guard = TEST.lock().unwrap_or_else(|e| e.into_inner());
        *PHONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Phone::new());
        crate::camera_backend::reset();
        for w in &crate::process::shared::HOST {
            w.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        guard
    }

    impl Phone {
        pub const WINDOW: usize = 0xc0_0000;
        fn new() -> Phone {
            Phone {
                now: 1000 * MS,
                regs: HashMap::new(),
                pages: mapped_pages(),
                raw: vec![vec![0; 0x0100_0000]; 3],
                window: vec![0; Phone::WINDOW + 64],
                queue: vec![],
                reply: None,
                rear: Chip::default(),
                front: Chip::default(),
                lens: vec![],
                dvdd: false,
                order: vec![],
                scene: 400,
                sharp_at: 430,
                other: None,
                rear_id: 0x38ee,
                frames: 0,
                writing: 0,
                named: 0,
                began: None,
                ended: false,
                looks: [Look::default(); 3],
                length: 0,
                packets: 0,
                holds: [0; 3],
                stale: [true; 3],
                guard_still: false,
                silent: false,
            }
        }
        fn reg(&self, addr: usize) -> u32 {
            *self.regs.get(&addr).unwrap_or(&0)
        }
        fn check(&self, addr: usize) {
            assert!(self.pages.contains(&(addr >> 12)), "register {addr:#x} is not mapped for Camera");
            assert_eq!(addr % 4, 0, "register {addr:#x}");
            // The camera block's own registers answer only with its power and clocks on;
            // on the phone a stray access there stops the processor.
            if (0x0901_2000..0x0901_b000).contains(&addr) || addr >= 0x0902_0000 {
                assert!(self.block_powered() && self.gate(0x0900_901c), "register {addr:#x} has no clock");
            }
        }
        pub fn gate(&self, addr: usize) -> bool {
            self.reg(addr) & 1 != 0
        }
        pub fn block_powered(&self) -> bool {
            self.regs.get(&(GCC_TOP + 4)).is_some_and(|v| v & 1 == 0)
        }
        /// GPIO `base` drives high.
        pub fn high(&self, base: usize) -> bool {
            self.reg(base) & 1 << 9 != 0 && self.reg(base + 4) & 2 != 0
        }
        pub fn rear_powered(&self) -> bool {
            [0x0900_5000, 0x0900_0000, 0x0900_6000, 0x0900_1000].iter().all(|&p| self.high(p))
                && self.gate(0x0900_8018)
                && self.reg(0x0900_2000) >> 2 & 0xf == 1
        }
        pub fn front_powered(&self) -> bool {
            [0x0900_5000, 0x0901_b000, 0x0901_c000].iter().all(|&p| self.high(p))
                && self.dvdd
                && self.gate(0x0900_8034)
                && self.reg(0x0901_d000) >> 2 & 0xf == 1
        }

        pub fn read(&mut self, addr: usize) -> u32 {
            self.check(addr);
            let v = self.reg(addr);
            match addr {
                // The power switch reports on in bit 31.
                _ if addr == GCC_TOP + 4 => v & 0x7fff_ffff | ((v & 1 == 0) as u32) << 31,
                // A clock's gate reports off in bit 31, and stays off without the block's power.
                _ if is_gate(addr) => {
                    let needs = !matches!(addr, 0x0900_8018 | 0x0900_8034 | 0x0900_d008);
                    let on = v & 1 != 0 && (!needs || self.block_powered());
                    v & 0x7fff_ffff | (!on as u32) << 31
                }
                0x0900_7000 => v | if v & 7 == 6 || v & 7 == 7 { 1 << 31 } else { 0 },
                _ if addr == CCI + 0x118 || addr == CCI + 0x218 => self.reply.take().expect("a read of an empty FIFO"),
                _ if addr == CCI + 0x11c || addr == CCI + 0x21c => self.reply.is_some() as u32,
                _ if addr == CCI + 0x404 || addr == CCI + 0x604 => self.queue.len() as u32,
                _ if addr == TFE + 0x70 || addr == 0x0901_9068 || addr == 0x0901_9468 => 1,
                _ if addr == TFE + 0x160 => self.packets,
                _ if addr == TFE + 0x2368 => 0x2000_0000 + (self.writing as u32) * 0x0100_0000,
                _ => v,
            }
        }
        pub fn write(&mut self, addr: usize, v: u32) {
            self.check(addr);
            let was = self.reg(addr);
            let level = |v: u32| v & 2 != 0;
            for (base, on, off) in [
                (0x0900_5000, "vio", "vio off"),
                (0x0900_0000, "vdig", "vdig off"),
                (0x0900_6000, "vana", "vana off"),
                (0x0900_1000, "reset released", "reset"),
                (0x0901_b000, "front vana", "front vana off"),
                (0x0901_c000, "front reset released", "front reset"),
            ] {
                if addr == base + 4 && level(v) != level(was) {
                    self.order.push(if level(v) { on } else { off });
                }
            }
            if addr == 0x0900_8018 && v & 1 != was & 1 {
                self.order.push(if v & 1 != 0 { "mclk" } else { "mclk off" });
            }
            match addr {
                // A source takes its configuration at once.
                _ if is_source(addr) => {
                    self.regs.insert(addr, v & !1);
                }
                _ if (CCI..CCI + 0x1000).contains(&addr) => self.cci(addr - CCI, v),
                _ if addr == TFE + 0x48 => {
                    let left = self.reg(TFE + 0x40) & !v;
                    self.regs.insert(TFE + 0x40, left);
                }
                _ if addr == TFE + 0x102c => {
                    assert_eq!(v, 2, "only RDI0's registers are updated");
                    let at = self.reg(TFE + 0x2304).checked_sub(0x2000_0000).expect("a frame below its memory");
                    assert_eq!(at % 0x0100_0000, 0);
                    self.named = (at / 0x0100_0000) as usize;
                    assert!(self.named < 3, "a frame above its memory");
                }
                _ => {
                    self.regs.insert(addr, v);
                }
            }
        }
        fn cci(&mut self, at: usize, v: u32) {
            let status = CCI + 0xc0c;
            match at {
                0x004 if v & 1 != 0 && v != 0x3f1 || v == 0x3f1 && at == 4 => {
                    assert!(self.gate(0x0900_a018) && self.block_powered(), "the I2C controller has no clock");
                    self.queue.clear();
                    let s = self.reg(status) | 0x0100_0000;
                    self.regs.insert(status, s);
                }
                0xc08 => {
                    let s = self.reg(status) & !v;
                    self.regs.insert(status, s);
                }
                0x410 | 0x610 => self.queue.push(v),
                0x008 => {
                    let queue = std::mem::take(&mut self.queue);
                    let s = self.reg(status) | self.run(v, &queue);
                    self.regs.insert(status, s);
                }
                _ => {
                    self.regs.insert(CCI + at, v);
                }
            }
        }
        /// The controller's queue: the address with the retry count, the lock, bytes, a
        /// read, the unlock, a report. The status bits it raises.
        fn run(&mut self, start: u32, queue: &[u32]) -> u32 {
            let master = match start {
                2 => 0,
                8 => 1,
                _ => panic!("queue start {start:#x}"),
            };
            let (nack, done, report) = [(0x0000_0040, 1, 1 << 8), (0x0040_0000, 1 << 12, 1 << 20)][master];
            assert_eq!((queue[0] & 0xf, queue[0] >> 16, queue[1]), (1, 3, 6), "queue {queue:x?}");
            let address = queue[0] >> 4 & 0xfff;
            let count = (queue[2] >> 4 & 0xf) as usize;
            let mut bytes = vec![];
            for i in 0..count {
                bytes.push((queue[2 + (i + 1) / 4] >> (8 * ((i + 1) % 4)) & 0xff) as u8);
            }
            let words = 1 + count / 4;
            self.advance(9 * (count as u64 + 1) * 19 * if master == 0 { 1 } else { 3 });
            match queue[2] & 0xf {
                0x9 => {
                    assert_eq!(queue[2 + words..], [7, 0x108], "queue {queue:x?}");
                    if self.i2c(master, address, &bytes) { report } else { nack }
                }
                0xb => {
                    let n = queue[3] >> 4 & 0xf;
                    assert_eq!((queue[3] & 0xf, &queue[4..]), (0xa, &[7][..]), "queue {queue:x?}");
                    match self.i2c_read(master, address, &bytes) {
                        Some(v) => {
                            self.reply = Some(if n == 2 { (v >> 8 & 0xff) << 8 | (v & 0xff) << 16 } else { v << 8 });
                            done
                        }
                        None => nack,
                    }
                }
                other => panic!("queue command {other:#x}"),
            }
        }
        fn i2c(&mut self, master: usize, address: u32, b: &[u8]) -> bool {
            match (master, address) {
                (0, 0x56) => {
                    if !self.rear_powered() || self.rear_id != 0x38ee {
                        return false;
                    }
                    let reg = (b[0] as u32) << 8 | b[1] as u32;
                    let v = b[2..].iter().fold(0, |a, &x| a << 8 | x as u32);
                    self.rear.log.push((reg, v));
                    self.rear.regs.insert(reg, v);
                    if reg == 0x0100 {
                        assert_eq!(b.len(), 3);
                        self.rear.streaming = v == 1;
                        self.began = None;
                    }
                }
                (0, 0x0c) => {
                    if !self.high(0x0900_e000) {
                        return false;
                    }
                    let v = b[1..].iter().fold(0, |a, &x| a << 8 | x as u32);
                    self.lens.push((b[0] as u32, v));
                }
                (1, 0x10) => {
                    if !self.front_powered() {
                        return false;
                    }
                    let page = if b[0] == 0xfd { 0 } else { self.front.regs.get(&0xfd).copied().unwrap_or(0) };
                    let reg = page << 8 | b[0] as u32;
                    self.front.log.push((reg, b[1] as u32));
                    self.front.regs.insert(reg, b[1] as u32);
                    if reg == 0xa0 {
                        self.front.streaming = b[1] == 1;
                        self.began = None;
                    }
                }
                _ => return false,
            }
            true
        }
        fn i2c_read(&mut self, master: usize, address: u32, b: &[u8]) -> Option<u32> {
            match (master, address, b) {
                (0, 0x56, [0, 0]) if self.rear_powered() => Some(self.rear_id),
                (1, 0x10, [1]) if self.front_powered() => Some(0x08),
                (1, 0x10, [2]) if self.front_powered() => Some(0x46),
                _ => None,
            }
        }

        pub fn dropped(&mut self, at: usize, bytes: usize) {
            // The backend passes the mapped address, or a pointer into a buffer here.
            for i in 0..3 {
                let base = self.raw[i].as_ptr() as usize;
                let mapped = 0x0c00_0000 + i * 0x0100_0000;
                if (at..at + bytes).contains(&mapped) || (base..base + 0x0100_0000).contains(&at) {
                    self.stale[i] = false;
                }
            }
        }

        // ---------- time, and the sensor's frames ----------
        fn geometry(&self) -> Option<(usize, usize, u64, u64)> {
            // width, height, line (ns), frame (lines)
            if self.silent || !self.gate(TFE + 0x2300) {
                return None;
            }
            if self.rear.streaming && self.rear_powered() {
                let get = |r| *self.rear.regs.get(&r).unwrap_or(&0);
                assert_eq!(self.reg(TFE + 0x100), 3 | 0x3210 << 4 | 1 << 20);
                assert_eq!(self.reg(0x0901_2814), 0xd5, "CSIPHY0's lanes");
                Some((get(0x034c) as usize, get(0x034e) as usize, 7886, get(0x0340) as u64))
            } else if self.front.streaming && self.front_powered() {
                let get = |r| *self.front.regs.get(&r).unwrap_or(&0);
                assert_eq!(self.reg(TFE + 0x100), 1 | 0x10 << 4 | 3 << 20);
                Some((3264, 2448, 13283, 2501 + ((get(0x105) << 8 | get(0x106)) / 2) as u64))
            } else {
                None
            }
        }
        fn look(&self) -> Look {
            let rear = self.rear.streaming;
            let get = |r| *if rear { &self.rear } else { &self.front }.regs.get(&r).unwrap_or(&0) as u64;
            let exposure = if rear {
                get(0x0202) * get(0x0204)
            } else {
                (get(0x102) << 16 | get(0x103) << 8 | get(0x104)) / 2 * get(0x124) * 2
            };
            if rear {
                assert!(get(0x0202) + 8 <= get(0x0340), "a shutter longer than its frame");
                assert!((32..=0x800).contains(&get(0x0204)), "gain {:#x}", get(0x0204));
            }
            Look { exposure, lens: self.lens.iter().rev().find(|l| l.0 == 3).map_or(0, |l| l.1 as i64) }
        }
        pub fn advance(&mut self, ticks: u64) {
            self.now += ticks;
            let Some((width, height, line, lines)) = self.geometry() else { return };
            assert!(width * 10 / 8 <= self.reg(TFE + 0x2314) as usize);
            assert_eq!(self.reg(TFE + 0x230c), (height as u32) << 16 | (width * 10 / 64) as u32 + (width * 10 % 64 != 0) as u32);
            let time = |lines: u64| lines * line * 192 / 10_000;
            loop {
                let Some(began) = self.began else {
                    // The first frame comes two frames after the stream is turned on.
                    self.began = Some(self.now + time(2 * lines) - time(lines));
                    self.ended = true;
                    self.looks = [self.look(); 3];
                    self.length = lines;
                    return;
                };
                if !self.ended && self.now >= began + time(height as u64) {
                    self.fill(height / 2, height);
                    self.ended = true;
                    let s = self.reg(TFE + 0x40) | 1 << 9;
                    self.regs.insert(TFE + 0x40, s);
                } else if self.ended && self.now >= began + time(self.length) {
                    self.began = Some(began + time(self.length));
                    self.length = lines;
                    self.looks = [self.looks[1], self.looks[2], self.look()];
                    self.ended = false;
                    self.frames += 1;
                    self.packets += height as u32;
                    self.writing = self.named;
                    assert!(!(self.guard_still && self.writing == 0), "a frame over the still the Open Runtime holds");
                    self.holds[self.writing] = self.frames;
                    self.stale[self.writing] = true;
                    self.fill(0, height / 2);
                } else {
                    return;
                }
            }
        }
        /// Lines `from..to` of the running frame. The first eight pixels of a line are the
        /// frame's number; the rest a grey as bright as the exposure makes it, whose greens
        /// alternate the more the nearer the lens is to its best place.
        fn fill(&mut self, from: usize, to: usize) {
            let stride = self.reg(TFE + 0x2314) as usize;
            let line = self.line(stride, self.scene, self.sharp_at);
            // Something else, brighter and at another distance, in a part of the picture.
            let other = self.other.clone().map(|o| { let line = self.line(stride, o.scene, o.sharp_at); (o, line) });
            for y in from..to {
                let out = &mut self.raw[self.writing][y * stride..][..stride];
                out.copy_from_slice(&line);
                if let Some((o, line)) = &other {
                    if o.lines.contains(&y) {
                        let bytes = o.groups.start * 5..o.groups.end * 5;
                        out[bytes.clone()].copy_from_slice(&line[bytes]);
                    }
                }
            }
        }
        fn line(&self, stride: usize, scene: u64, sharp_at: i64) -> Vec<u8> {
            let look = self.looks[0];
            let level = (look.exposure * scene / 1_000_000) as i64;
            let detail = if self.rear.streaming { (60 - (look.lens - sharp_at).abs() / 6).max(4) } else { 0 };
            let green = if self.rear.streaming { 0 } else { 1 };
            let v = |x: i64| (16 + x).clamp(0, 255) as u8;
            let mut group = [v(level); 5];
            group[green] = v(level * (100 + detail) / 100);
            group[green + 2] = v(level * (100 - detail) / 100);
            let mut line: Vec<u8> = group.iter().copied().cycle().take(stride).collect();
            line[..10].fill(self.frames as u8);
            line
        }
    }

    fn is_gate(addr: usize) -> bool {
        matches!(
            addr,
            0x0900_8018 | 0x0900_8034 | 0x0900_d008 | 0x0900_b028 | 0x0900_b044 | 0x0900_b054 | 0x0900_b05c | 0x0900_a018
                | 0x0900_c018 | 0x0900_c050 | 0x0900_901c | 0x0900_907c | 0x0900_9088 | 0x0900_9090 | 0x0900_90ac
        )
    }
    fn is_source(addr: usize) -> bool {
        matches!(
            addr,
            0x0900_8000 | 0x0900_801c | 0x0900_b010 | 0x0900_b02c | 0x0900_a000 | 0x0900_c000 | 0x0900_c038 | 0x0900_9004
                | 0x0900_9064 | 0x0900_9094
        )
    }
    /// The pages the supervisor maps for Camera, from its own table.
    fn mapped_pages() -> BTreeSet<usize> {
        include_str!("fogona_supervisor.h")
            .lines()
            .filter_map(|l| l.trim().strip_prefix("{CAMERA, 0x"))
            .map(|l| usize::from_str_radix(l.split("0x").nth(1).unwrap().split('u').next().unwrap(), 16).unwrap() >> 12)
            .collect()
    }
}

// The kernel's edge: Power answers for the front sensor's supply.
#[no_mangle]
extern "C" fn ipc_call(slot: u32, m: &mut protocol::Message) {
    assert_eq!((slot, m.op, m.key), (6, protocol::EXECUTE, protocol::CAMERA_DVDD));
    sim::with(|p| p.dvdd = m.value == 1);
    *m = protocol::Message::result(m.value);
}
#[no_mangle]
extern "C" fn ipc_receive(_: u32, _: &mut protocol::Message) -> u32 {
    unreachable!()
}
#[no_mangle]
extern "C" fn ipc_reply(_: &mut protocol::Message) {}
#[no_mangle]
extern "C" fn delay_ms(_: u32) {}

use process::{shared, Camera};
use sim::{boot, with, MS};
use std::cell::Cell;

/// The service on the phone, passed once a millisecond.
struct Service {
    camera: Camera,
    facing: u32,
    seen: Cell<u32>,
    last: Cell<u8>,
}
impl Service {
    fn start(facing: u32) -> Service {
        shared::set(shared::W_FACING, facing);
        shared::set(shared::W_WANT, 1);
        let mut s = Service { camera: Camera::new(), facing, seen: Cell::new(0), last: Cell::new(0) };
        s.pass();
        s
    }
    fn pass(&mut self) {
        self.camera.pass(&mut self.facing);
        with(|p| p.advance(MS));
        self.look();
    }
    /// Each new preview is one whole frame, later than the last.
    fn look(&self) {
        let frames = shared::get(shared::W_FRAMES);
        if frames == self.seen.replace(frames) {
            return;
        }
        let (at, width, height) = (shared::get(shared::W_OFFSET) as usize, shared::get(shared::W_WIDTH) as usize, shared::get(shared::W_HEIGHT) as usize);
        with(|p| {
            let number = p.window[at];
            for y in 0..height {
                assert_eq!(p.window[at + y * width], number, "line {y} of preview {frames} is of another frame");
            }
            assert_ne!(number, self.last.replace(number), "a frame shown twice");
        });
    }
    fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.pass();
        }
    }
    fn until(&mut self, ms: u32, what: impl Fn() -> bool) -> u32 {
        for i in 0..ms {
            if what() {
                return i;
            }
            self.pass();
        }
        panic!("not within {ms} ms");
    }
    /// Ask for still `number`; its answer.
    fn still(&mut self, number: u32) -> [u32; shared::STILL_WORDS] {
        shared::set(shared::W_STILL, number);
        self.until(6000, || shared::get(shared::W_STILL_SEQ) == number);
        std::array::from_fn(|i| shared::get(shared::W_STILL_ANSWER + i))
    }
}
fn level() -> u32 {
    // The preview's mean green over black, of 239, in the middle.
    let (at, width) = (shared::get(shared::W_OFFSET) as usize, shared::get(shared::W_WIDTH) as usize);
    with(|p| p.window[at + 700 * width..][500..900].iter().step_by(2).map(|&v| v as u32 - 16).sum::<u32>() / 200)
}

#[test]
fn the_rear_sensor_starts_in_stocks_order_and_its_largest_mode() {
    let _phone = boot();
    let mut s = Service::start(0);
    assert_eq!((shared::get(shared::W_STATE), shared::get(shared::W_ERROR)), (process::STATE_STREAMING, 0));
    with(|p| assert_eq!(p.order, ["mclk", "vio", "vdig", "vana", "reset released"]));
    let format = [shared::W_WIDTH, shared::W_HEIGHT, shared::W_STRIDE, shared::W_FORMAT, shared::W_SENSOR].map(shared::get);
    assert_eq!(format, [2040, 1536, 2040, process::FORMAT_RAW8 | process::BAYER_GBRG, 0x38ee]);
    // The factory's two tables, register by register, then the stream.
    let tables: Vec<(u32, u32)> =
        rear_tables::INIT.iter().chain(&rear_tables::FULL).filter(|r| r[0] != 0xffff).map(|r| (r[0] as u32, r[1] as u32)).collect();
    with(|p| {
        assert_eq!(p.rear.log[..tables.len()], tables[..]);
        let next: Vec<u32> = p.rear.log[tables.len()..][..6].iter().map(|r| r.0).collect();
        assert_eq!(next, [0x0340, 0x0202, 0x0204, 0x6028, 0x0101, 0x0100]);
    });
    s.run(300);
    assert!(shared::get(shared::W_FRAMES) >= 7, "{} previews in 300 ms", shared::get(shared::W_FRAMES));
}

#[test]
fn previews_keep_the_sensors_pace_and_none_is_torn() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(500);
    let (frames, shown, lost) = (with(|p| p.frames), shared::get(shared::W_FRAMES), shared::get(37));
    s.run(3000);
    let (frames, shown) = (with(|p| p.frames) - frames, shared::get(shared::W_FRAMES) - shown);
    assert!(frames >= 85 && shown as u64 + 1 >= frames, "{shown} previews of {frames} frames");
    assert_eq!(shared::get(37), lost, "no frame is lost while Camera runs on time");
}

#[test]
fn a_camera_held_up_loses_frames_but_mixes_none() {
    let _phone = boot();
    let mut s = Service::start(0);
    let mut seed = 7u32;
    for _ in 0..4000 {
        s.pass();
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        // Now and then something else runs for up to 90 ms: nearly three frames.
        if seed >> 16 & 31 == 0 {
            with(|p| p.advance((seed >> 21) as u64 % 90 * MS));
        }
    }
    assert!(shared::get(shared::W_FRAMES) > 60);
}

#[test]
fn exposure_settles_in_the_dark_and_in_the_sun() {
    // Raw counts per 10^6 line-gains: a dim room, an ordinary one, daylight, full sun.
    for scene in [12u64, 400, 20_000, 300_000] {
        let _phone = boot();
        with(|p| p.scene = scene);
        let mut s = Service::start(0);
        s.run(5000);
        let (lines, gain) = with(|p| (p.rear.regs[&0x0202], p.rear.regs[&0x0204]));
        assert!((38..=54).contains(&level()), "scene {scene}: green {} with {lines} lines, gain {gain}", level());
        let writes = with(|p| p.rear.log.len());
        s.run(1000);
        assert_eq!(with(|p| p.rear.log.len()), writes, "scene {scene}: exposure keeps changing");
        // Mains light: whole 1/120 s, unless the light is too strong for one.
        assert!(lines < 1056 || lines % 1056 == 0, "{lines} lines");
        assert_eq!(shared::get(shared::W_GAIN), gain * 8);
    }
}

#[test]
fn focus_finds_the_sharpest_place_and_looks_again_when_the_picture_changes() {
    for sharp in [160i64, 430, 700] {
        let _phone = boot();
        with(|p| p.sharp_at = sharp);
        let mut s = Service::start(0);
        s.run(4000);
        let at = |p: &mut sim::Phone| p.lens.iter().rev().find(|l| l.0 == 3).unwrap().1 as i64;
        assert!((with(at) - sharp).abs() <= 20, "the lens is at {} for {sharp}", with(at));
        let moves = with(|p| p.lens.len());
        s.run(1500);
        assert_eq!(with(|p| p.lens.len()), moves, "the lens rests");
        with(|p| p.sharp_at = 300);
        s.run(5000);
        assert!((with(at) - 300).abs() <= 20, "after the change the lens is at {}", with(at));
    }
}

/// Something near and eight times as bright in a corner of the picture: at 7/8 across and 1/4 down.
fn with_a_lamp() {
    with(|p| {
        p.sharp_at = 200;
        p.other = Some(sim::Other { lines: 480..1060, groups: 780..1010, scene: 3200, sharp_at: 660 });
    });
}
/// The mean green over black of the preview about a place of it.
fn level_at(x: usize, y: usize) -> u32 {
    let (at, width) = (shared::get(shared::W_OFFSET) as usize, shared::get(shared::W_WIDTH) as usize);
    with(|p| p.window[at + (y & !1) * width..][x & !1..(x & !1) + 100].iter().step_by(2).map(|&v| v as u32 - 16).sum::<u32>() / 50)
}

#[test]
fn a_place_that_is_touched_gets_sharp_and_light_and_is_given_up_with_the_picture() {
    let _phone = boot();
    with_a_lamp();
    let mut s = Service::start(0);
    s.run(4000);
    let at = |p: &mut sim::Phone| p.lens.iter().rev().find(|l| l.0 == 3).unwrap().1 as i64;
    assert!((with(at) - 200).abs() <= 20, "the middle is sharp first");
    assert!(level_at(1750, 400) > 150, "and the lamp too bright: {}", level_at(1750, 400));
    assert_eq!(shared::get(shared::W_POINT_STATE), 2, "nothing is touched");
    // Touched: 7/8 across, a quarter down.
    shared::set(shared::W_POINT_AT, 896 | 256 << 16);
    shared::set(shared::W_POINT, 1);
    s.run(60);
    assert_eq!(shared::get(shared::W_POINT_STATE), 1 << 2, "it looks at once");
    let took = s.until(2500, || shared::get(shared::W_POINT_STATE) == 1 << 2 | 1);
    println!("a place that is touched is sharp and light after {} ms", took + 60);
    assert!((with(at) - 660).abs() <= 20, "the lens is at {}", with(at));
    assert!((30..=75).contains(&level_at(1750, 400)), "the lamp is as light as a page: {}", level_at(1750, 400));
    // A stop darker, and lighter again.
    let before = level_at(1750, 400);
    shared::set(shared::W_LIGHTER, (-8i32) as u32);
    s.run(1200);
    let dark = level_at(1750, 400);
    assert!(dark * 100 < before * 70, "{before} became {dark}");
    shared::set(shared::W_LIGHTER, 8);
    s.run(1500);
    assert!(level_at(1750, 400) > before * 5 / 4, "{before} became {}", level_at(1750, 400));
    // The phone is turned to something else: the middle counts again, and as light as it is.
    with(|p| (p.other, p.sharp_at) = (None, 300));
    s.until(4000, || shared::get(shared::W_POINT_STATE) & 3 == 2);
    s.run(4000);
    assert!((with(at) - 300).abs() <= 20);
    assert!((38..=54).contains(&level()), "{}", level());
}

#[test]
fn a_sweep_ends_soon_after_the_sharpest_place() {
    for (sharp, most) in [(200i64, 1050u32), (430, 1300), (700, 1550)] {
        let _phone = boot();
        with(|p| p.sharp_at = sharp);
        let mut s = Service::start(0);
        s.run(600);
        shared::set(shared::W_POINT_AT, 512 | 512 << 16);
        shared::set(shared::W_POINT, 1);
        s.run(60);
        let took = s.until(3000, || shared::get(shared::W_POINT_STATE) == 1 << 2 | 1) + 60;
        println!("sharp at {sharp} after {took} ms");
        assert!(took <= most, "sharp at {sharp} after {took} ms");
    }
}

#[test]
fn a_still_is_one_whole_frame_that_stays_until_it_is_released() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(4000);
    let answer = s.still(1);
    assert_eq!(answer[..7], [0, 0x0100_0000, 4080, 3072, 5104, process::FORMAT_RAW10 | process::BAYER_GBRG, 0x38ee]);
    let (lines, gain, lens) = with(|p| (p.rear.regs[&0x0202], p.rear.regs[&0x0204], p.lens.last().unwrap().1));
    assert_eq!(answer[7..], [lines * 7886 / 1000, gain * 8, lens]);
    let number = with(|p| {
        assert!(!p.stale[0], "the cache may hold older lines of the still");
        p.guard_still = true;
        p.raw[0][0]
    });
    let before = shared::get(shared::W_FRAMES);
    s.run(2000);
    assert!(shared::get(shared::W_FRAMES) - before > 50, "the preview goes on");
    with(|p| {
        for y in 0..3072 {
            assert_eq!(p.raw[0][y * 5104], number, "line {y}");
        }
        p.guard_still = false;
    });
    // Released, the next one is another frame.
    shared::set(shared::W_STILL_DONE, 1);
    s.run(5);
    assert_eq!(s.still(2)[0], 0);
    with(|p| assert_ne!(p.raw[0][0], number));
}

#[test]
fn a_settled_camera_takes_a_still_within_three_frames() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(4000);
    shared::set(shared::W_STILL, 1);
    let waited = s.until(1000, || shared::get(shared::W_STILL_SEQ) == 1);
    assert!(waited <= 105, "{waited} ms");
}

#[test]
fn a_still_waits_for_focus_but_not_for_ever() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(200);
    shared::set(shared::W_STILL, 1);
    s.run(400);
    assert_eq!(shared::get(shared::W_STILL_SEQ), 0, "the lens is still looking");
    s.until(2600, || shared::get(shared::W_STILL_SEQ) == 1);
    assert_eq!(shared::get(shared::W_STILL_ANSWER), 0);
}

#[test]
fn stills_are_refused_without_a_stream_and_ended_with_it() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(300);
    // Asked for, then the app leaves: answered, not left waiting.
    shared::set(shared::W_STILL, 1);
    s.run(20);
    shared::set(shared::W_WANT, 0);
    s.run(40);
    assert_eq!((shared::get(shared::W_STILL_SEQ), shared::get(shared::W_STILL_ANSWER)), (1, process::STILL_REFUSED));
    assert_eq!(s.still(2)[0], process::STILL_REFUSED);
    // Back again: stills work.
    shared::set(shared::W_WANT, 1);
    s.run(100);
    assert_eq!(s.still(3)[0], 0);
    // One held across a stop and a start stays whole.
    with(|p| p.guard_still = true);
    shared::set(shared::W_WANT, 0);
    s.run(40);
    shared::set(shared::W_WANT, 1);
    s.run(1000);
}

#[test]
fn a_still_given_up_is_forgotten_and_the_next_one_comes() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(4000);
    for number in 1..40u32 {
        shared::set(shared::W_STILL, number);
        s.run(1 + number * 3);
        shared::set(shared::W_STILL_DONE, number);
        s.run(number % 7);
    }
    assert_eq!(s.still(100)[0], 0);
}

#[test]
fn the_front_sensor_streams_whole_frames_and_stills() {
    let _phone = boot();
    with(|p| p.scene = 900);
    let mut s = Service::start(1);
    assert_eq!((shared::get(shared::W_STATE), shared::get(shared::W_ERROR)), (process::STATE_STREAMING, 0));
    with(|p| assert_eq!(p.order, ["front vana", "vio", "front reset released"]));
    s.run(4000);
    let lost = shared::get(37);
    let (frames, shown) = (with(|p| p.frames), shared::get(shared::W_FRAMES));
    s.run(2000);
    let (frames, shown) = (with(|p| p.frames) - frames, shared::get(shared::W_FRAMES) - shown);
    assert!(frames >= 55 && shown as u64 + 1 >= frames, "{shown} previews of {frames} frames");
    assert_eq!(shared::get(37), lost);
    assert_eq!([shared::W_WIDTH, shared::W_HEIGHT].map(shared::get), [1632, 1224]);
    let answer = s.still(1);
    assert_eq!(answer[..7], [0, 0x0100_0000, 3264, 2448, 4080, process::FORMAT_RAW10 | process::BAYER_BGGR, 0x0846]);
}

#[test]
fn the_front_shutter_grows_past_a_frame_in_the_dark() {
    let _phone = boot();
    with(|p| p.scene = 30);
    let mut s = Service::start(1);
    s.run(6000);
    let extra = with(|p| p.front.regs[&0x105] << 8 | p.front.regs[&0x106]);
    assert!(extra > 0, "the frame grew by {extra} half-lines");
    assert!((38..=54).contains(&{
        let (at, width) = (shared::get(shared::W_OFFSET) as usize, 1632);
        with(|p| p.window[at + 600 * width..][401..801].iter().step_by(2).map(|&v| v as u32 - 16).sum::<u32>() / 200)
    }));
}

#[test]
fn turning_the_camera_round_switches_one_off_before_the_other() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(200);
    shared::set(shared::W_FACING, 1);
    s.run(300);
    with(|p| assert!(p.front.streaming && !p.rear_powered() && p.front_powered()));
    assert_eq!(shared::get(shared::W_SENSOR), 0x0846);
    shared::set(shared::W_FACING, 0);
    s.run(300);
    with(|p| assert!(p.rear_powered() && !p.front_powered() && !p.dvdd));
}

#[test]
fn off_means_no_supply_no_clock_and_no_writer() {
    for facing in [0, 1] {
        let _phone = boot();
        let mut s = Service::start(facing);
        s.run(300);
        shared::set(shared::W_WANT, 0);
        s.run(2);
        with(|p| {
            for pin in [0x0900_5000, 0x0900_0000, 0x0900_6000, 0x0900_1000, 0x0900_e000, 0x0901_b000, 0x0901_c000] {
                assert!(!p.high(pin), "GPIO at {pin:#x} is high");
            }
            assert!(!p.dvdd && !p.block_powered() && !p.gate(0x0900_8018) && !p.gate(0x0900_8034));
            assert!(!p.gate(0x0901_6300), "TFE0's writer is on");
        });
        assert_eq!(shared::get(shared::W_STATE), process::STATE_OFF);
    }
}

#[test]
fn a_sensor_that_does_not_answer_is_an_error_and_leaves_nothing_on() {
    let _phone = boot();
    with(|p| p.rear_id = 0x1234);
    let _s = Service::start(0);
    assert_eq!((shared::get(shared::W_STATE), shared::get(shared::W_ERROR)), (process::STATE_FAILED, 0x11234));
    with(|p| assert!(!p.high(0x0900_5000) && !p.block_powered()));
}

#[test]
fn a_stream_that_stops_is_begun_again() {
    let _phone = boot();
    let mut s = Service::start(0);
    s.run(500);
    with(|p| p.silent = true);
    s.run(600);
    let (frames, lost) = (shared::get(shared::W_FRAMES), shared::get(37));
    assert!(lost >= 2);
    with(|p| p.silent = false);
    s.run(500);
    assert!(shared::get(shared::W_FRAMES) > frames + 8);
}

#[test]
fn a_preview_line_is_the_mean_of_each_colours_two_samples() {
    // 4080 pixels, and lengths that end in each remainder of the vector loop.
    for width in [8usize, 16, 24, 40, 48, 56, 3264, 4080] {
        let mut src = vec![0u8; width * 10 / 8];
        let mut seed = 1u32;
        for b in &mut src {
            seed = seed.wrapping_mul(69069).wrapping_add(1);
            *b = (seed >> 24) as u8;
        }
        let mut out = vec![0xeeu8; width / 2 + 4];
        unsafe { frame::bin_line(src.as_ptr(), out.as_mut_ptr(), width) };
        for x in 0..width / 2 {
            let p = x / 2 * 5 + x % 2;
            assert_eq!(out[x] as u16, (src[p] as u16 + src[p + 2] as u16 + 1) / 2, "pixel {x} of {width}");
        }
        assert_eq!(out[width / 2..], [0xee; 4], "past a line of {width}");
    }
}

#[test]
fn every_exposure_splits_into_a_shutter_and_gain_that_give_it() {
    let limits = frame::Limits { frame_lines: 4224, line_ns: 7886, margin: 24, gain_max: 2048 };
    let (mut exposure, mut last) = (128u32, 0u64);
    while exposure < limits.most() {
        let s = limits.split(exposure);
        let got = s.lines as u64 * s.gain as u64;
        assert!(got <= exposure as u64 && got * 100 >= exposure as u64 * 93, "{exposure} gives {s:?}");
        assert!(s.lines + limits.margin <= s.frame_lines && s.frame_lines <= 2 * 4224, "{s:?}");
        assert!(got * 100 >= last * 94, "darker at {exposure}");
        last = got;
        exposure += exposure / 23 + 1;
    }
}
