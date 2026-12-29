//! The pictures kept on this phone, in /data/camera: one JPEG each, named by when it was taken, and in `views` one of each
//! as large as the glass, which is what a page shows. What is said about a picture is read from the file itself.
//!
//! **A picture is on the disk before it is developed.** The view of what was in the viewfinder is written as soon as the frame is
//! taken; the picture itself follows a second or two later under the same name. Where the application ends in between,
//! `settle` makes the one out of the other when it starts again. Every file is written whole beside its name and then given it.
//! What is thrown away lies in `gone` until the seven seconds are over, or the application starts anew.
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub fn folder() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = tests::HERE.with_borrow(|h| h.clone()) {
        return dir;
    }
    match std::env::var("VIOLET_FAKE_DATA") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir).join("camera"),
        _ => PathBuf::from("/data/camera"),
    }
}
pub fn views(folder: &Path) -> PathBuf {
    folder.join("views")
}
fn gone(folder: &Path) -> PathBuf {
    folder.join("gone")
}

fn names(dir: &Path) -> impl Iterator<Item = String> {
    let files = fs::read_dir(dir).into_iter().flatten();
    files.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("IMG_") && n.ends_with(".jpg"))
}
/// The pictures' names, newest first.
pub fn list(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = names(folder).chain(names(&views(folder))).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.dedup();
    all
}
/// What an application that ended in the middle of something left: a picture that was not developed is kept as large as the glass
/// showed it, half a file and what was thrown away go. How many pictures were saved so.
pub fn settle(folder: &Path) -> usize {
    let _ = fs::remove_dir_all(gone(folder));
    for file in [folder.to_path_buf(), views(folder)].iter().flat_map(fs::read_dir).flatten().flatten() {
        if file.file_name().to_string_lossy().starts_with(PART) {
            let _ = fs::remove_file(file.path());
        }
    }
    let left: Vec<String> = names(&views(folder)).filter(|n| !folder.join(n).exists()).collect();
    left.iter().filter(|n| fs::read(views(folder).join(n)).and_then(|jpeg| keep(folder, n, &jpeg)).is_ok()).count()
}

/// A name for a picture taken at `when` ("YYYY:MM:DD HH:MM:SS") that no file has and none of `soon`.
pub fn name(folder: &Path, when: &str, soon: &[String]) -> String {
    let stamp: String = when.chars().map(|c| if c == ' ' { '_' } else { c }).filter(|c| c.is_ascii_digit() || *c == '_').collect();
    // Two within a second, or a clock set back: the next free number.
    (0..)
        .map(|n| if n == 0 { format!("IMG_{stamp}.jpg") } else { format!("IMG_{stamp}_{n:04}.jpg") })
        .find(|n| !soon.contains(n) && !folder.join(n).exists() && !views(folder).join(n).exists())
        .unwrap_or_default()
}
const PART: &str = ".part-";
/// Store a file in `dir`: whole and on the disk, or not at all.
pub fn keep(dir: &Path, name: &str, jpeg: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let part = dir.join(format!("{PART}{name}"));
    let stored = File::create(&part).and_then(|mut f| {
        f.write_all(jpeg)?;
        f.sync_all()
    });
    stored.and_then(|_| fs::rename(&part, dir.join(name))).inspect_err(|_| drop(fs::remove_file(&part)))
}

/// The picture is developed: it and its view, in place of the view there was. Where that was thrown away meanwhile they go there too, and
/// where it is gone for good they are not wanted any more.
pub fn developed(folder: &Path, name: &str, jpeg: &[u8], view: &[u8]) -> std::io::Result<()> {
    if views(folder).join(name).exists() {
        keep(folder, name, jpeg)?;
        // (thrown away in this very moment: with the other one)
        return if views(folder).join(name).exists() { keep(&views(folder), name, view) } else { throw(folder, name) };
    }
    if gone(folder).join(format!("view-{name}")).exists() {
        keep(&gone(folder), name, jpeg)?;
        return keep(&gone(folder), &format!("view-{name}"), view);
    }
    Ok(())
}

/// Out of the pictures, but not yet gone.
pub fn throw(folder: &Path, name: &str) -> std::io::Result<()> {
    fs::create_dir_all(gone(folder))?;
    let _ = fs::rename(views(folder).join(name), gone(folder).join(format!("view-{name}")));
    match fs::rename(folder.join(name), gone(folder).join(name)) {
        // (one that is still being developed has no picture yet, only its view)
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
/// And back again.
pub fn bring_back(folder: &Path, name: &str) {
    let _ = fs::rename(gone(folder).join(format!("view-{name}")), views(folder).join(name));
    let _ = fs::rename(gone(folder).join(name), folder.join(name));
}
/// It is gone for good.
pub fn forget(folder: &Path, name: &str) {
    let _ = fs::remove_file(gone(folder).join(name));
    let _ = fs::remove_file(gone(folder).join(format!("view-{name}")));
}

/// What a picture's file says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub width: u32,
    pub height: u32,
    /// Quarter turns to the right that set it upright.
    pub turn: u8,
    pub when: String,
    /// The shutter as a fraction of a second, in microseconds.
    pub exposure_us: u32,
    pub iso: u32,
    pub thumb: Vec<u8>,
}
/// Read the EXIF block of `file`'s first 64 KiB. A file without one, or a broken one, has no facts.
pub fn facts(path: &Path) -> Facts {
    let mut head = Vec::new();
    let _ = File::open(path).and_then(|f| f.take(66_000).read_to_end(&mut head));
    exif(&head).unwrap_or_default()
}
fn exif(head: &[u8]) -> Option<Facts> {
    let size = u16::from_be_bytes([*head.get(4)?, *head.get(5)?]) as usize;
    if head.get(..4)? != [0xff, 0xd8, 0xff, 0xe1] || head.get(6..12)? != b"Exif\0\0" {
        return None;
    }
    let tiff = head.get(12..4 + size)?;
    if tiff.get(..4)? != b"II*\0" {
        return None;
    }
    let u16_at = |at: usize| Some(u16::from_le_bytes(tiff.get(at..at.checked_add(2)?)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(tiff.get(at..at.checked_add(4)?)?.try_into().ok()?));
    // The value of `tag` in the directory at `at`: its kind, count and where its four bytes are.
    let find = |at: usize, tag: u16| -> Option<(u16, u32, usize)> {
        (0..u16_at(at)? as usize).map(|i| at + 2 + 12 * i).find(|&e| u16_at(e) == Some(tag)).and_then(|e| Some((u16_at(e + 2)?, u32_at(e + 4)?, e + 8)))
    };
    let number = |at: usize, tag: u16| find(at, tag).and_then(|(kind, _, v)| if kind == 3 { u16_at(v).map(u32::from) } else { u32_at(v) });
    let main = u32_at(4)? as usize;
    let mut f = Facts::default();
    f.turn = match number(main, 0x0112) {
        Some(6) => 1,
        Some(3) => 2,
        Some(8) => 3,
        _ => 0,
    };
    if let Some(shot) = number(main, 0x8769).map(|v| v as usize) {
        f.width = number(shot, 0xa002).unwrap_or(0);
        f.height = number(shot, 0xa003).unwrap_or(0);
        f.iso = number(shot, 0x8827).unwrap_or(0);
        if let Some((5, _, v)) = find(shot, 0x829a) {
            let at = u32_at(v)? as usize;
            let (a, b) = (u32_at(at)? as u64, u32_at(at + 4)? as u64);
            f.exposure_us = (a * 1_000_000).checked_div(b).unwrap_or(0).min(u32::MAX as u64) as u32;
        }
        if let Some((2, n @ 5..=64, v)) = find(shot, 0x9003) {
            let at = u32_at(v)? as usize;
            f.when = String::from_utf8_lossy(tiff.get(at..at + n as usize - 1)?).into_owned();
        }
    }
    let next = u32_at(main + 2 + 12 * u16_at(main)? as usize)? as usize;
    if next != 0 {
        if let (Some(at), Some(n)) = (number(next, 0x0201), number(next, 0x0202)) {
            f.thumb = tiff.get(at as usize..(at as usize).checked_add(n as usize)?)?.to_vec();
        }
    }
    Some(f)
}

/// A decoded picture, upright, rows of 0xAARRGGBB.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub px: Vec<u32>,
}
/// Decode a JPEG at the smallest of its eighths that is at least `least` on its longer side
/// (0: whole), and turn it.
pub fn decode(jpeg: impl Read, least: u16, turn: u8) -> Option<Pixels> {
    let mut d = jpeg_decoder::Decoder::new(jpeg);
    d.set_max_decoding_buffer_size(256 << 20);
    if least > 0 {
        // (It stops at the first size that is enough either way: only the length counts here.)
        d.scale(least, u16::MAX).ok()?;
    }
    let rgb = d.decode().ok()?;
    let info = d.info()?;
    if info.pixel_format != jpeg_decoder::PixelFormat::RGB24 {
        return None;
    }
    let (w, h) = (info.width as usize, info.height as usize);
    let at = |x: usize, y: usize| {
        let p = &rgb[(y * w + x) * 3..][..3];
        0xff00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32
    };
    Some(turned(w, h, turn, at))
}
/// A picture `w` by `h` as it lies, set upright.
pub fn turned(w: usize, h: usize, turn: u8, at: impl Fn(usize, usize) -> u32) -> Pixels {
    let (width, height) = if turn & 1 == 1 { (h, w) } else { (w, h) };
    let mut px = vec![0u32; width * height];
    // By blocks, so both the reading and the writing stay near each other.
    for by in (0..height).step_by(32) {
        for bx in (0..width).step_by(32) {
            for y in by..(by + 32).min(height) {
                for x in bx..(bx + 32).min(width) {
                    px[y * width + x] = match turn & 3 {
                        0 => at(x, y),
                        1 => at(y, h - 1 - x),
                        2 => at(w - 1 - x, h - 1 - y),
                        _ => at(w - 1 - y, x),
                    };
                }
            }
        }
    }
    Pixels { width, height, px }
}

#[cfg(test)]
#[path = "album_tests.rs"]
pub mod tests;
