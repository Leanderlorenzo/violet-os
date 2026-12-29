//! The Camera backend's way to the hardware and to memory (camera.rs): registers,
//! the timer, cache lines and the frame buffers. The host test (test_camera.rs)
//! puts a simulated phone here.
use core::ptr::{read_volatile, write_volatile};

/// The three raw frame buffers TFE0 writes, 16 MiB apart: the still first, then
/// the preview's two (camera_frame.rs `Ring`). Mapped cacheable; fogona_supervisor.h
/// `fogona_camera_raw` gives the Open Runtime the still's alone, read-only.
pub const RAW: usize = 0x0c00_0000;
pub const RAW_STEP: usize = 0x0100_0000;
/// The same memory as TFE0 addresses it (loader/speaker_dma.rs `fogona_camera_map`).
pub const RAW_IOVA: u32 = 0x2000_0000;

#[inline]
pub fn rd(addr: usize) -> u32 {
    unsafe { read_volatile(addr as *const u32) }
}
#[inline]
pub fn wr(addr: usize, val: u32) {
    unsafe {
        write_volatile(addr as *mut u32, val);
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
    }
}
/// The 19.2 MHz counter.
pub fn ticks() -> u64 {
    // Cortex-A73 Erratum 858921 (SM6225 BIG core 2).
    let (a, b): (u64, u64);
    unsafe {
        core::arch::asm!(
            "mrs {a}, cntvct_el0",
            "mrs {b}, cntvct_el0",
            a = out(reg) a,
            b = out(reg) b,
            options(nostack, preserves_flags)
        )
    };
    if ((a ^ b) >> 32) & 1 != 0 { a } else { b }
}
/// Drop this process's cached copy of what TFE0 has written. The processor never
/// writes a raw buffer, so there is no line to write back over the frame.
pub fn drop_lines(at: usize, bytes: usize) {
    let mut line = at & !63;
    unsafe {
        while line < at + bytes {
            core::arch::asm!("dc civac, {}", in(reg) line, options(nostack, preserves_flags));
            line += 64;
        }
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
    }
}
pub fn raw(buffer: usize) -> *const u8 {
    (RAW + buffer * RAW_STEP) as *const u8
}
pub fn window(offset: usize) -> *mut u8 {
    (crate::process::WINDOW + offset) as *mut u8
}
