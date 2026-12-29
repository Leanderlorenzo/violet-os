//! A baseline JPEG encoder for pictures made in strips: 4:2:0, the standard
//! Huffman tables, and a restart marker after every row of blocks. So strips of
//! rows are coded apart, on as many threads as there are, and joined as they are.

/// Quantisers for a quality, and the DCT's own scale folded in.
pub struct Tables {
    raw: [[u8; 64]; 2],
    scale: [[f32; 64]; 2],
    dc: [Codes; 2],
    ac: [Codes; 2],
}
struct Codes {
    code: [u16; 256],
    size: [u8; 256],
}

const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42,
    49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// ISO/IEC 10918-1, Annex K.
const LUMA: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62,
    18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112,
    100, 103, 99,
];
const CHROMA: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
const DC_COUNTS: [[u8; 16]; 2] = [[0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0]];
const DC_VALUES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AC_COUNTS: [[u8; 16]; 2] =
    [[0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d], [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77]];
const AC_VALUES: [[u8; 162]; 2] = [
    [
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81,
        0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18,
        0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
        0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
        0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
        0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5,
        0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
    [
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08,
        0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25,
        0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74,
        0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97,
        0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba,
        0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4,
        0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
];

impl Codes {
    fn new(counts: &[u8; 16], values: &[u8]) -> Codes {
        let mut t = Codes { code: [0; 256], size: [0; 256] };
        let (mut code, mut k) = (0u16, 0);
        for (length, &count) in counts.iter().enumerate() {
            for _ in 0..count {
                t.code[values[k] as usize] = code;
                t.size[values[k] as usize] = length as u8 + 1;
                code += 1;
                k += 1;
            }
            code <<= 1;
        }
        t
    }
}
impl Tables {
    pub fn new(quality: u32) -> Tables {
        let quality = quality.clamp(1, 100);
        let percent = if quality < 50 { 5000 / quality } else { 200 - quality * 2 };
        let raw = [LUMA, CHROMA].map(|t| t.map(|v| ((v as u32 * percent + 50) / 100).clamp(1, 255) as u8));
        // The fast DCT below leaves each term scaled by its row's and its column's factor.
        const F: [f32; 8] = [1.0, 1.387_039_8, 1.306_563, 1.175_875_6, 1.0, 0.785_694_96, 0.541_196_1, 0.275_899_38];
        let scale = raw.map(|t| std::array::from_fn(|i| 1.0 / (t[i] as f32 * F[i / 8] * F[i % 8] * 8.0)));
        Tables {
            raw,
            scale,
            dc: DC_COUNTS.map(|c| Codes::new(&c, &DC_VALUES)),
            ac: [0, 1].map(|i| Codes::new(&AC_COUNTS[i], &AC_VALUES[i])),
        }
    }
}

/// Arai, Agui and Nakajima's DCT, in place, without its last multiplications.
fn dct(b: &mut [f32; 64]) {
    #[inline(always)]
    fn pass(b: &mut [f32; 64], at: usize, step: usize) {
        let v = |i: usize| at + i * step;
        let (s07, d07) = (b[v(0)] + b[v(7)], b[v(0)] - b[v(7)]);
        let (s16, d16) = (b[v(1)] + b[v(6)], b[v(1)] - b[v(6)]);
        let (s25, d25) = (b[v(2)] + b[v(5)], b[v(2)] - b[v(5)]);
        let (s34, d34) = (b[v(3)] + b[v(4)], b[v(3)] - b[v(4)]);
        let (a, d) = (s07 + s34, s07 - s34);
        let (e, f) = (s16 + s25, s16 - s25);
        b[v(0)] = a + e;
        b[v(4)] = a - e;
        let z = (f + d) * std::f32::consts::FRAC_1_SQRT_2;
        b[v(2)] = d + z;
        b[v(6)] = d - z;
        let (p, q, r) = (d34 + d25, d25 + d16, d16 + d07);
        let z5 = (p - r) * 0.382_683_43;
        let z2 = 0.541_196_1 * p + z5;
        let z4 = 1.306_563 * r + z5;
        let z3 = q * std::f32::consts::FRAC_1_SQRT_2;
        let (z11, z13) = (d07 + z3, d07 - z3);
        b[v(5)] = z13 + z2;
        b[v(3)] = z13 - z2;
        b[v(1)] = z11 + z4;
        b[v(7)] = z11 - z4;
    }
    for i in 0..8 {
        pass(b, i * 8, 1);
    }
    for i in 0..8 {
        pass(b, i, 8);
    }
}

struct Bits {
    out: Vec<u8>,
    hold: u64,
    count: u32,
}
impl Bits {
    fn put(&mut self, code: u32, size: u32) {
        self.hold = self.hold << size | code as u64;
        self.count += size;
        while self.count >= 8 {
            self.count -= 8;
            let b = (self.hold >> self.count) as u8;
            self.out.push(b);
            if b == 0xff {
                self.out.push(0);
            }
        }
    }
    /// Fill the last byte with ones.
    fn flush(&mut self) {
        if self.count > 0 {
            self.put((1 << (8 - self.count)) - 1, 8 - self.count);
        }
        (self.hold, self.count) = (0, 0);
    }
    fn block(&mut self, b: &mut [f32; 64], scale: &[f32; 64], dc: &Codes, ac: &Codes, last: &mut i32) {
        dct(b);
        let mut q = [0i32; 64];
        for i in 0..64 {
            q[i] = (b[i] * scale[i]).round() as i32;
        }
        let size = |v: i32| 32 - v.unsigned_abs().leading_zeros();
        // A negative number is written as itself less one, in its own number of bits.
        let bits = |v: i32, n: u32| (if v < 0 { v - 1 } else { v }) as u32 & ((1u32 << n) - 1);
        let d = q[0] - std::mem::replace(last, q[0]);
        let n = size(d);
        self.put(dc.code[n as usize] as u32, dc.size[n as usize] as u32);
        self.put(bits(d, n), n);
        let mut zeros = 0;
        for &z in &ZIGZAG[1..] {
            let v = q[z as usize].clamp(-1023, 1023);
            if v == 0 {
                zeros += 1;
                continue;
            }
            while zeros > 15 {
                self.put(ac.code[0xf0] as u32, ac.size[0xf0] as u32);
                zeros -= 16;
            }
            let n = size(v);
            let symbol = (zeros << 4 | n) as usize;
            self.put(ac.code[symbol] as u32, ac.size[symbol] as u32);
            self.put(bits(v, n), n);
            zeros = 0;
        }
        if zeros > 0 {
            self.put(ac.code[0] as u32, ac.size[0] as u32);
        }
    }
}

/// A strip of the picture: brightness `width` wide, blue and red differences
/// half that, all 0..=255 (128 is no colour), rows from its top.
pub struct Strip<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a [f32],
    pub cb: &'a [f32],
    pub cr: &'a [f32],
}
/// Code a strip that begins `top` rows down a picture `height` high; `top` is a
/// multiple of 16, and so is the strip's height unless it is the last. Edges are
/// repeated to whole blocks.
pub fn strip(t: &Tables, s: &Strip, top: usize, height: usize) -> Vec<u8> {
    let mut w = Bits { out: Vec::with_capacity(s.width * s.height / 3), hold: 0, count: 0 };
    let (half, half_high) = (s.width.div_ceil(2), s.height.div_ceil(2));
    let mut block = [0f32; 64];
    let load = |from: &[f32], wide: usize, high: usize, x: usize, y: usize, block: &mut [f32; 64]| {
        if x + 8 <= wide && y + 8 <= high {
            for i in 0..8 {
                let line = &from[(y + i) * wide + x..][..8];
                for j in 0..8 {
                    block[i * 8 + j] = line[j] - 128.0;
                }
            }
        } else {
            for i in 0..64 {
                block[i] = from[(y + i / 8).min(high - 1) * wide + (x + i % 8).min(wide - 1)] - 128.0;
            }
        }
    };
    for row in 0..s.height.div_ceil(16) {
        let mut last = [0i32; 3];
        for column in 0..s.width.div_ceil(16) {
            let (x, y) = (column * 16, row * 16);
            for (dx, dy) in [(0, 0), (8, 0), (0, 8), (8, 8)] {
                load(s.y, s.width, s.height, x + dx, y + dy, &mut block);
                w.block(&mut block, &t.scale[0], &t.dc[0], &t.ac[0], &mut last[0]);
            }
            for (plane, last) in [s.cb, s.cr].into_iter().zip(&mut last[1..]) {
                load(plane, half, half_high, column * 8, row * 8, &mut block);
                w.block(&mut block, &t.scale[1], &t.dc[1], &t.ac[1], last);
            }
        }
        w.flush();
        let number = top / 16 + row;
        if (number + 1) * 16 < height {
            w.out.extend([0xff, 0xd0 + (number % 8) as u8]);
        }
    }
    w.out
}

/// The file around the strips: `exif` is an APP1 segment's body, or empty.
pub fn wrap(t: &Tables, width: usize, height: usize, exif: &[u8], strips: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(strips.iter().map(Vec::len).sum::<usize>() + exif.len() + 1024);
    let segment = |out: &mut Vec<u8>, marker: u8, body: &[u8]| {
        out.extend([0xff, marker]);
        out.extend((body.len() as u16 + 2).to_be_bytes());
        out.extend(body);
    };
    out.extend([0xff, 0xd8]);
    if exif.is_empty() {
        segment(&mut out, 0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    } else {
        segment(&mut out, 0xe1, exif);
    }
    for i in 0..2 {
        let mut body = vec![i as u8];
        body.extend(ZIGZAG.map(|z| t.raw[i][z as usize]));
        segment(&mut out, 0xdb, &body);
    }
    let (h, w) = ((height as u16).to_be_bytes(), (width as u16).to_be_bytes());
    segment(&mut out, 0xc0, &[8, h[0], h[1], w[0], w[1], 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    for i in 0..2 {
        for (class, counts, values) in [(0u8, &DC_COUNTS[i], &DC_VALUES[..]), (0x10, &AC_COUNTS[i], &AC_VALUES[i][..])] {
            let mut body = vec![class | i as u8];
            body.extend(counts);
            body.extend(values);
            segment(&mut out, 0xc4, &body);
        }
    }
    segment(&mut out, 0xdd, &(width.div_ceil(16) as u16).to_be_bytes());
    segment(&mut out, 0xda, &[3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
    for s in strips {
        out.extend_from_slice(s);
    }
    out.extend([0xff, 0xd9]);
    out
}
