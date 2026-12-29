//! A ground laid over rows of a picture so that no line is seen in it (version 29).
//!
//! A dark tile is 23 of 255 lighter than the page. Where it goes out of sight over fifty points there are only 23 steps for a hundred rows, each as wide as the tile: those are the "weird lines" the owner saw at the top of Home. So
//! what is between two steps is not rounded away here: of the pixels of a row as many get the lighter one as the share says, and which ones those are says `GRAIN`. It is an even noise without any direction (void and cluster, 32 by
//! 32, each row evened out by itself), so the eye takes it for the tone between the two, also with its contrast stretched eight times. It lies still on the glass, whatever scrolls under it, and it is the same in every picture.
//!
//! What has the ground's own tone already stays exactly that, and with a share of nothing everything does.
use crate::Color;

/// All of the ground: shares are counted in so many parts, finer than a step of a white picture.
pub const ALL: u32 = 1 << 15;

/// So near to the ground's tone lies what is broad and calm: a tile, a card, a row that is pressed. What is written and what is a picture goes further from it.
pub const SMALL: u8 = 32;

/// `dst`, the pixels from (`x`, `y`) of the glass on, `w` of `ALL` of the way to `c`.
#[inline]
pub fn lay(dst: &mut [u32], c: Color, w: u32, at: (usize, usize)) {
    lay_soft(dst, c, w, w, at);
}
/// The same, and the first `SMALL` steps of what lies between a pixel and `c` go only `small` of the way (no more than `w`): so letters and pictures go out of sight, and the tile they stand on hardly changes.
pub fn lay_soft(dst: &mut [u32], c: Color, w: u32, small: u32, (x, y): (usize, usize)) {
    if w == 0 {
        return;
    }
    if small >= ALL {
        return crate::canvas::fill_u32(dst, c | 0xFF00_0000);
    }
    // (what is left of the way from the ground to a pixel, all of it and of its first steps besides; a step has seven parts)
    let (all, first) = ((ALL - w.min(ALL)).min(ALL - 1) as i16, (w.min(ALL) - small.min(w)).min(ALL - 1) as i16);
    let own = [c & 255, c >> 8 & 255, c >> 16 & 255].map(|v| v as i16);
    let grain = &GRAIN[(y & 31) * 32..][..32];
    let one = |p: &mut u32, x: usize| {
        let (a, d) = (*p, i32::from(grain[x & 31]));
        let of = |v: i32, share: i16| ((v << 7) * i32::from(share) * 2 + 0x8000) >> 16;
        let to = |shift: u32, own: i16| {
            let (own, far) = (i32::from(own), (a >> shift & 255) as i32 - i32::from(own));
            ((((own << 7) + of(far, all) + of(far.clamp(-i32::from(SMALL), i32::from(SMALL)), first) + d) >> 7) as u32) << shift
        };
        *p = 0xFF00_0000 | to(16, own[2]) | to(8, own[1]) | to(0, own[0]);
    };
    // (up to where eight pixels lie beside each other in the grain too)
    let begins = (x.wrapping_neg() & 7).min(dst.len());
    let (head, rest) = dst.split_at_mut(begins);
    head.iter_mut().enumerate().for_each(|(i, p)| one(p, x + i));
    let x = x + begins;
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let (rest, x) = {
        use core::arch::aarch64::*;
        let (eights, last) = rest.split_at_mut(rest.len() & !7);
        let four = [own[0], own[1], own[2], 0, own[0], own[1], own[2], 0];
        let n = eights.len();
        // SAFETY: NEON is there by the cfg; every load and store is within a chunk of eight pixels, and within the 32 of a row of the grain, for x is a multiple of eight.
        unsafe {
            let (own, most, least, alpha) = (vld1q_s16(four.as_ptr()), vdupq_n_s16(i16::from(SMALL)), vdupq_n_s16(-i16::from(SMALL)), vdupq_n_u32(0xFF00_0000));
            for (i, eight) in eights.chunks_exact_mut(8).enumerate() {
                let g = vld1_u8(grain.as_ptr().add((x + i * 8) & 31));
                let g = vcombine_u8(g, g);
                let g = vzip1q_u8(g, g);
                for (at, g) in [(eight.as_mut_ptr(), vzip1q_u8(g, g)), (eight.as_mut_ptr().add(4), vzip2q_u8(g, g))] {
                    let p = vreinterpretq_u8_u32(vld1q_u32(at));
                    let lay = |p: uint8x8_t, g: uint8x8_t| {
                        let far = vsubq_s16(vreinterpretq_s16_u16(vmovl_u8(p)), own);
                        let near = vmaxq_s16(vminq_s16(far, most), least);
                        let (far, near) = (vqrdmulhq_n_s16(vshlq_n_s16::<7>(far), all), vqrdmulhq_n_s16(vshlq_n_s16::<7>(near), first));
                        let all = vaddq_s16(vaddq_s16(vshlq_n_s16::<7>(own), far), vaddq_s16(near, vreinterpretq_s16_u16(vmovl_u8(g))));
                        vqshrun_n_s16::<7>(all)
                    };
                    let (lo, hi) = (lay(vget_low_u8(p), vget_low_u8(g)), lay(vget_high_u8(p), vget_high_u8(g)));
                    vst1q_u32(at, vorrq_u32(vreinterpretq_u32_u8(vcombine_u8(lo, hi)), alpha));
                }
            }
        }
        (last, x + n)
    };
    rest.iter_mut().enumerate().for_each(|(i, p)| one(p, x + i));
}

/// Which pixels are the first to get the lighter of two steps. In every row are the same 32 numbers, four apart: so no row is lighter than its share by more than a thirtieth of a step, and none can be seen as a line.
#[rustfmt::skip]
static GRAIN: [u8; 1024] = [
    26, 102, 74, 2, 38, 54, 6, 114, 58, 10, 122, 98, 46, 14, 70, 62, 118, 94, 42, 82, 78, 34, 50, 22, 106, 66, 30, 86, 126, 18, 110, 90,
    33, 125, 25, 61, 117, 97, 85, 37, 77, 89, 9, 105, 17, 29, 121, 101, 13, 49, 73, 1, 57, 113, 81, 53, 93, 41, 109, 21, 69, 45, 5, 65,
    10, 46, 74, 110, 30, 54, 22, 122, 86, 34, 58, 98, 62, 114, 38, 70, 14, 94, 126, 26, 18, 82, 102, 2, 6, 66, 118, 42, 90, 78, 50, 106,
    93, 85, 13, 101, 69, 1, 113, 57, 17, 25, 121, 37, 77, 5, 109, 53, 33, 73, 49, 105, 61, 89, 45, 125, 97, 65, 21, 29, 9, 81, 41, 117,
    70, 50, 34, 46, 114, 18, 54, 74, 90, 106, 14, 58, 86, 62, 26, 118, 6, 82, 102, 2, 122, 10, 42, 66, 30, 110, 94, 78, 98, 126, 38, 22,
    109, 125, 45, 105, 57, 93, 113, 17, 21, 61, 73, 101, 5, 117, 89, 25, 97, 41, 13, 85, 33, 65, 121, 81, 69, 29, 1, 37, 49, 9, 77, 53,
    46, 18, 34, 94, 50, 66, 90, 30, 114, 6, 70, 126, 86, 42, 10, 78, 122, 22, 74, 54, 38, 102, 14, 62, 26, 106, 118, 82, 110, 58, 2, 98,
    45, 105, 73, 113, 13, 1, 125, 57, 85, 37, 21, 9, 33, 93, 53, 81, 41, 89, 109, 77, 121, 49, 65, 97, 25, 61, 17, 5, 29, 101, 69, 117,
    38, 86, 50, 46, 114, 58, 26, 66, 98, 78, 118, 54, 90, 122, 14, 30, 22, 62, 34, 2, 102, 42, 10, 94, 126, 74, 106, 82, 18, 110, 70, 6,
    25, 81, 13, 33, 105, 113, 49, 9, 45, 5, 121, 21, 89, 57, 97, 109, 125, 101, 65, 17, 93, 117, 41, 61, 29, 1, 69, 85, 53, 77, 37, 73,
    102, 126, 86, 22, 42, 70, 74, 106, 38, 58, 82, 26, 2, 90, 18, 50, 34, 6, 122, 46, 14, 62, 94, 54, 66, 114, 30, 98, 118, 10, 110, 78,
    5, 61, 89, 21, 117, 1, 69, 29, 125, 41, 85, 65, 121, 37, 77, 9, 109, 81, 57, 113, 101, 53, 17, 97, 25, 105, 45, 13, 33, 93, 49, 73,
    14, 26, 66, 110, 22, 50, 30, 102, 74, 6, 114, 46, 94, 10, 118, 54, 98, 18, 90, 34, 2, 82, 126, 42, 58, 122, 70, 86, 62, 106, 38, 78,
    125, 77, 49, 97, 61, 69, 113, 85, 29, 73, 105, 1, 53, 65, 121, 25, 21, 117, 13, 57, 101, 45, 17, 89, 37, 9, 81, 33, 109, 5, 41, 93,
    58, 118, 10, 50, 22, 102, 66, 6, 26, 70, 46, 114, 42, 90, 62, 122, 2, 86, 74, 54, 106, 34, 98, 78, 94, 14, 38, 126, 30, 82, 110, 18,
    21, 89, 29, 65, 117, 41, 25, 61, 109, 81, 17, 57, 121, 5, 13, 97, 69, 53, 113, 101, 9, 77, 1, 37, 125, 85, 105, 45, 93, 49, 33, 73,
    106, 118, 42, 78, 94, 2, 66, 110, 34, 74, 102, 62, 26, 114, 54, 22, 98, 18, 10, 70, 30, 122, 90, 38, 82, 14, 46, 58, 6, 86, 126, 50,
    89, 1, 33, 93, 57, 65, 121, 105, 49, 25, 9, 97, 81, 21, 109, 125, 13, 77, 113, 41, 61, 37, 69, 29, 53, 73, 101, 5, 117, 85, 17, 45,
    42, 106, 66, 38, 82, 14, 10, 30, 70, 110, 26, 122, 54, 18, 78, 58, 50, 98, 74, 2, 102, 86, 118, 90, 6, 114, 34, 126, 46, 22, 62, 94,
    65, 113, 17, 93, 89, 125, 57, 77, 41, 105, 69, 45, 25, 117, 81, 21, 5, 101, 33, 61, 109, 1, 29, 49, 121, 37, 13, 73, 85, 53, 97, 9,
    70, 26, 86, 14, 58, 46, 6, 106, 34, 50, 30, 98, 82, 2, 122, 90, 78, 114, 18, 102, 66, 54, 38, 110, 94, 74, 22, 118, 42, 62, 10, 126,
    73, 45, 81, 65, 77, 53, 109, 93, 69, 5, 113, 89, 9, 105, 41, 21, 125, 49, 29, 101, 17, 97, 61, 1, 25, 37, 117, 57, 13, 121, 85, 33,
    10, 118, 34, 110, 14, 6, 26, 46, 126, 62, 38, 90, 50, 22, 70, 98, 2, 86, 30, 66, 94, 54, 122, 106, 42, 114, 82, 102, 18, 74, 58, 78,
    125, 81, 9, 65, 97, 117, 85, 53, 21, 33, 101, 57, 89, 25, 113, 69, 41, 109, 73, 121, 1, 17, 45, 77, 93, 5, 37, 61, 29, 105, 13, 49,
    102, 10, 74, 26, 54, 2, 78, 46, 90, 38, 98, 18, 122, 42, 82, 110, 66, 14, 94, 30, 70, 106, 22, 62, 6, 114, 50, 126, 86, 34, 118, 58,
    73, 45, 125, 93, 65, 41, 97, 109, 1, 117, 77, 5, 101, 53, 17, 29, 61, 9, 105, 33, 69, 121, 89, 113, 37, 81, 57, 13, 25, 85, 49, 21,
    90, 74, 94, 62, 2, 126, 46, 10, 26, 34, 18, 82, 30, 110, 38, 102, 122, 86, 78, 54, 6, 70, 14, 42, 58, 118, 22, 98, 50, 114, 66, 106,
    49, 41, 1, 25, 69, 101, 37, 77, 113, 89, 125, 57, 17, 65, 85, 29, 61, 53, 33, 121, 117, 97, 45, 9, 109, 13, 93, 105, 73, 5, 81, 21,
    98, 62, 82, 118, 106, 54, 114, 10, 66, 30, 18, 74, 110, 86, 2, 94, 26, 14, 102, 46, 6, 38, 78, 122, 90, 70, 42, 22, 58, 50, 34, 126,
    5, 97, 17, 61, 41, 1, 77, 45, 117, 89, 33, 101, 13, 25, 49, 121, 29, 113, 73, 69, 85, 109, 53, 21, 37, 9, 57, 125, 105, 81, 93, 65,
    6, 94, 118, 26, 34, 122, 74, 38, 46, 102, 2, 82, 126, 18, 58, 110, 90, 78, 22, 62, 30, 66, 86, 10, 114, 98, 50, 106, 14, 42, 70, 54,
    65, 37, 45, 85, 101, 61, 89, 13, 105, 57, 29, 49, 73, 109, 81, 5, 33, 25, 113, 97, 9, 125, 93, 17, 117, 69, 1, 41, 53, 77, 21, 121,
];
