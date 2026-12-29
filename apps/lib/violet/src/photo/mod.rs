//! Pictures from the camera's raw frames, all in software: `Raw` reads a frame,
//! `estimate` finds the colour of the light, `take` makes a JPEG with its EXIF.
//! camera.rs opens the camera; the colour tuning of the Moto G Play 2024's two
//! sensors is its factory software's (targets/moto-g-play-2024/extract_camera.py).
pub mod color;
mod develop;
mod finder;
pub mod jpeg;
pub mod raw;
pub mod stretch;
#[rustfmt::skip]
mod tuning;

pub use color::{estimate, look, lux_index, tiles, tuning, Look, Tuning, White};
pub use finder::Finder;
pub use raw::Raw;
pub use stretch::Lay;

/// A small picture, rows of 0xAARRGGBB as the sensor lies (not turned upright).
#[derive(Clone, Debug, PartialEq)]
pub struct Thumb {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

/// How the sensor was set for a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shot {
    pub sensor: u32,
    pub exposure_us: u32,
    /// Analogue gain x 256.
    pub gain: u32,
    pub front: bool,
    /// How much of the frame is wanted: its middle, so many times as narrow (0 and 1: all of it).
    pub zoom: f32,
}
/// Quarter turns to the right that set the picture upright.
pub type Turn = u8;

pub struct Photo {
    pub jpeg: Vec<u8>,
    /// The same, as large as the glass shows it (a JPEG of its own, which says the same of itself): what a page of pictures reads.
    pub view: Vec<u8>,
    pub thumb: Thumb,
    pub white: White,
}
/// Fine enough that the coder is not what limits a 12 megapixel picture.
pub const QUALITY: u32 = 93;

/// Develop a frame. `when` is the local time, "YYYY:MM:DD HH:MM:SS", or empty.
pub fn take(raw: &Raw, shot: &Shot, turn: Turn, when: &str, threads: usize) -> Photo {
    let tuning = color::tuning(shot.sensor);
    let white = estimate(&tiles(raw, tuning), tuning, lux_index(shot.exposure_us, shot.gain));
    take_in(raw, shot, white, turn, when, threads)
}
/// The same in a light that is known.
pub fn take_in(raw: &Raw, shot: &Shot, white: White, turn: Turn, when: &str, threads: usize) -> Photo {
    let tuning = color::tuning(shot.sensor);
    let raw = &raw.part(shot.zoom);
    let lux = lux_index(shot.exposure_us, shot.gain);
    let look = look(tuning, &white, lux);
    let tables = jpeg::Tables::new(QUALITY);
    let (strips, thumb) = develop::develop(raw, tuning, &look, shot.gain as f32 / 256.0, &tables, threads);
    let near = raw.lies.width as f32 / raw.width as f32;
    let exif = exif((raw.width, raw.height), near, shot, tuning, turn, when, &small(&thumb));
    let view = coded(&thumb, 1, 88, &exif);
    Photo { jpeg: jpeg::wrap(&tables, raw.width, raw.height, &exif, &strips), view, thumb, white }
}
/// A picture of the viewfinder as a file, at once, before the frame is developed: `w` wide, and `turn` as `take`'s. (A mirror's is turned round: a picture is not a mirror.)
pub fn quick(px: &[u32], w: usize, shot: &Shot, turn: Turn, when: &str) -> Vec<u8> {
    let mut thumb = Thumb { width: w, height: px.len() / w.max(1), pixels: px.to_vec() };
    if shot.front {
        thumb.pixels.chunks_exact_mut(w).for_each(|row| row.reverse());
    }
    let exif = exif((thumb.width & !1, thumb.height & !1), shot.zoom.max(1.0), shot, color::tuning(shot.sensor), turn, when, &small(&thumb));
    coded(&thumb, 1, 88, &exif)
}

/// The EXIF thumbnail: the small picture halved until it is at most 320 wide.
fn small(thumb: &Thumb) -> Vec<u8> {
    coded(thumb, thumb.width.max(thumb.height).div_ceil(320).max(1), 82, &[])
}
/// A picture `shrink` times smaller as a JPEG; empty if there would be next to nothing of it.
fn coded(thumb: &Thumb, shrink: usize, quality: u32, exif: &[u8]) -> Vec<u8> {
    let (w, h) = (thumb.width / shrink & !1, thumb.height / shrink & !1);
    if w < 16 || h < 16 {
        return Vec::new();
    }
    let mut y = vec![0f32; w * h];
    let (mut cb, mut cr) = (vec![128f32; w / 2 * (h / 2)], vec![128f32; w / 2 * (h / 2)]);
    let area = (shrink * shrink) as f32;
    for j in 0..h {
        for i in 0..w {
            let mut sum = [0f32; 3];
            for k in 0..shrink * shrink {
                let p = thumb.pixels[(j * shrink + k / shrink) * thumb.width + i * shrink + k % shrink];
                (0..3).for_each(|c| sum[c] += (p >> (16 - 8 * c) & 0xff) as f32 / area);
            }
            let l = 0.299 * sum[0] + 0.587 * sum[1] + 0.114 * sum[2];
            y[j * w + i] = l;
            cb[j / 2 * (w / 2) + i / 2] += (sum[2] - l) * 0.564_334 / 4.0;
            cr[j / 2 * (w / 2) + i / 2] += (sum[0] - l) * 0.713_267 / 4.0;
        }
    }
    let tables = jpeg::Tables::new(quality);
    let strip = jpeg::strip(&tables, &jpeg::Strip { width: w, height: h, y: &y, cb: &cb, cr: &cr }, 0, h);
    jpeg::wrap(&tables, w, h, exif, &[strip])
}

/// An EXIF block (the APP1 segment's body): how the picture lies, when and how it was taken, a thumbnail. `near`: how many times
/// as wide as the picture the sensor's frame was.
fn exif((width, height): (usize, usize), near: f32, shot: &Shot, tuning: &Tuning, turn: Turn, when: &str, thumb: &[u8]) -> Vec<u8> {
    enum V<'a> {
        Text(&'a str),
        Short(u16),
        Long(u32),
        Ratio(u32, u32),
        Raw(&'a [u8]),
    }
    /// One directory at `at` (from the TIFF header): its entries, then what does not fit in them.
    fn directory(at: usize, entries: &[(u16, V)], next: u32) -> Vec<u8> {
        let mut out = (entries.len() as u16).to_le_bytes().to_vec();
        let mut more: Vec<u8> = Vec::new();
        let after = at + 2 + entries.len() * 12 + 4;
        for (tag, v) in entries {
            let (kind, count, bytes) = match v {
                V::Text(s) => (2u16, s.len() as u32 + 1, [s.as_bytes(), &[0]].concat()),
                V::Short(v) => (3, 1, v.to_le_bytes().to_vec()),
                V::Long(v) => (4, 1, v.to_le_bytes().to_vec()),
                V::Ratio(a, b) => (5, 1, [a.to_le_bytes(), b.to_le_bytes()].concat()),
                V::Raw(b) => (7, b.len() as u32, b.to_vec()),
            };
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(count.to_le_bytes());
            if bytes.len() <= 4 {
                out.extend(&bytes);
                out.extend(&[0; 4][bytes.len()..]);
            } else {
                out.extend(((after + more.len()) as u32).to_le_bytes());
                more.extend(&bytes);
                more.resize(more.len().next_multiple_of(2), 0);
            }
        }
        out.extend(next.to_le_bytes());
        out.extend(more);
        out
    }
    let optics = &tuning.optics;
    // How to turn it, as EXIF counts: 1 upright, 6 a quarter to the right, 3 a half, 8 a quarter to the left.
    let orientation = [1u16, 6, 3, 8][turn as usize & 3];
    let camera = if shot.front { "front camera" } else { "rear camera" };
    let when = if when.len() == 19 { Some(when) } else { None };
    let mut shot_tags = vec![
        (0x829a, V::Ratio(shot.exposure_us, 1_000_000)),
        (0x8827, V::Short((shot.gain * 100 / 256).min(65535) as u16)),
        (0x9000, V::Raw(b"0232")),
    ];
    if optics.f_number > 0.0 {
        shot_tags.insert(1, (0x829d, V::Ratio((optics.f_number * 100.0).round() as u32, 100)));
    }
    if let Some(when) = when {
        shot_tags.push((0x9003, V::Text(when)));
    }
    if optics.focal_mm > 0.0 {
        shot_tags.push((0x920a, V::Ratio((optics.focal_mm * 100.0).round() as u32, 100)));
    }
    shot_tags.extend([(0xa001, V::Short(1)), (0xa002, V::Long(width as u32)), (0xa003, V::Long(height as u32))]);
    // (how much of the frame it is, and what lens would have seen as much)
    if near > 1.0 {
        shot_tags.push((0xa404, V::Ratio((near * 100.0).round() as u32, 100)));
    }
    if optics.focal_35 > 0 {
        shot_tags.push((0xa405, V::Short((optics.focal_35 as f32 * near).round() as u16)));
    }
    shot_tags.push((0xa434, V::Text(camera)));
    let main = |shot_at: u32| {
        let mut tags = vec![(0x010f, V::Text("Motorola")), (0x0110, V::Text("moto g play - 2024")), (0x0112, V::Short(orientation)), (0x0131, V::Text("VioletOS"))];
        if tuning.sensor == 0 {
            tags.drain(..2);
        }
        if let Some(when) = when {
            tags.push((0x0132, V::Text(when)));
        }
        tags.push((0x8769, V::Long(shot_at)));
        tags
    };
    const START: usize = 8;
    let shot_at = START + directory(START, &main(0), 0).len();
    let shot_dir = directory(shot_at, &shot_tags, 0);
    let thumb_at = shot_at + shot_dir.len();
    let thumb_tags = |data: u32| [(0x0103, V::Short(6)), (0x0112, V::Short(orientation)), (0x0201, V::Long(data)), (0x0202, V::Long(thumb.len() as u32))];
    let data_at = thumb_at + directory(thumb_at, &thumb_tags(0), 0).len();
    // A segment holds 64 KiB: without the thumbnail if it would not fit.
    let with_thumb = !thumb.is_empty() && data_at + thumb.len() + 8 < 65533;
    let mut out = b"Exif\0\0II*\0\x08\0\0\0".to_vec();
    out.extend(directory(START, &main(shot_at as u32), if with_thumb { thumb_at as u32 } else { 0 }));
    out.extend(shot_dir);
    if with_thumb {
        out.extend(directory(thumb_at, &thumb_tags(data_at as u32), 0));
        out.extend(thumb);
    }
    out
}

#[cfg(test)]
mod tests;
