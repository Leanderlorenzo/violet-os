//! A raw Bayer frame in memory (runtime/open/abi.rs, CameraFrame and CameraStill).
pub const RAW8: u32 = 1;
pub const RAW10: u32 = 2;

/// A frame as the camera gives it. Values come out with black taken off, 1 is white.
#[derive(Clone, Copy)]
pub struct Raw<'a> {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    /// Low byte RAW8 or RAW10; next byte the Bayer order (0 RGGB, 1 GRBG, 2 GBRG, 3 BGGR).
    pub format: u32,
    pub data: &'a [u8],
    /// Where it lies in the sensor's frame, and how large that is: a part of a frame (`part`) has the shading of its own place.
    pub lies: Lies,
}
/// A part's left and top edge and the whole frame's width and height, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lies {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}
/// Black is 64 of 1023 on every sensor here.
const BLACK: f32 = 64.0;
const SCALE: f32 = 1.0 / (1023.0 - BLACK);

impl<'a> Raw<'a> {
    /// The frame, if its data are as long as its numbers say and it is large enough to develop.
    pub fn new(width: u32, height: u32, stride: u32, format: u32, data: &'a [u8]) -> Option<Raw<'a>> {
        let (width, height, stride) = (width as usize, height as usize, stride as usize);
        let line = match format & 0xff {
            RAW8 => width,
            RAW10 => width.checked_mul(5)?.div_ceil(4),
            _ => return None,
        };
        let sound = width % 8 == 0 && height % 2 == 0 && width >= 64 && height >= 64 && width <= 16384 && height <= 16384;
        (sound && stride >= line && data.len() >= stride.checked_mul(height)?).then_some(Raw { width, height, stride, format, data, lies: Lies { x: 0, y: 0, width, height } })
    }
    /// The middle of the frame, `zoom` times as narrow and as low (1: all of it), as a frame of its own with the same order of colours.
    pub fn part(&self, zoom: f32) -> Raw<'a> {
        let zoom = zoom.clamp(1.0, 8.0);
        // Whole groups of RAW10 and whole blocks of a JPEG: sixteen by sixteen.
        let less = |n: usize| (((n as f32 / zoom) as usize) & !15).clamp(64.min(n), n);
        let (width, height) = if zoom == 1.0 { (self.width, self.height) } else { (less(self.width), less(self.height)) };
        let (x, y) = ((self.width - width) / 2 & !7, (self.height - height) / 2 & !1);
        let bytes = if self.format & 0xff == RAW10 { x / 4 * 5 } else { x };
        Raw { width, height, data: &self.data[y * self.stride + bytes..], lies: Lies { x: self.lies.x + x, y: self.lies.y + y, ..self.lies }, ..*self }
    }
    /// Where red stands in the top left 2 x 2 pixels: row, column.
    pub fn red(&self) -> (usize, usize) {
        let order = (self.format >> 8 & 3) as usize;
        (order >> 1, order & 1)
    }
    /// The pixel's value, 0..=1023.
    fn at(&self, x: usize, y: usize) -> u32 {
        let line = &self.data[y * self.stride..];
        match self.format & 0xff {
            RAW10 => (line[x / 4 * 5 + x % 4] as u32) << 2 | line[x / 4 * 5 + 4] as u32 >> (2 * (x % 4)) & 3,
            _ => {
                let v = line[x] as u32;
                v << 2 | v >> 6
            }
        }
    }
    /// Red, green (red's row), green (blue's row) and blue of a 2 x 2 cell.
    pub fn cell(&self, cx: usize, cy: usize) -> [f32; 4] {
        let (ry, rx) = self.red();
        let v = |dx: usize, dy: usize| (self.at(cx * 2 + (rx ^ dx), cy * 2 + (ry ^ dy)) as f32 - BLACK) * SCALE;
        [v(0, 0), v(1, 0), v(0, 1), v(1, 1)]
    }
    /// One line.
    pub fn line(&self, y: usize, out: &mut [f32]) {
        let line = &self.data[y * self.stride..];
        let out = &mut out[..self.width];
        if self.format & 0xff == RAW10 {
            for (px, p) in out.chunks_exact_mut(4).zip(line.chunks_exact(5)) {
                for i in 0..4 {
                    px[i] = (((p[i] as u32) << 2 | (p[4] as u32 >> (2 * i)) & 3) as f32 - BLACK) * SCALE;
                }
            }
        } else {
            for (px, &p) in out.iter_mut().zip(line) {
                *px = (((p as u32) << 2 | p as u32 >> 6) as f32 - BLACK) * SCALE;
            }
        }
    }
}
