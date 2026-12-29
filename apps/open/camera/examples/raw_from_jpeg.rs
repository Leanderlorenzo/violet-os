//! What the Moto G Play 2024's rear sensor would give for a picture: the two files a
//! host build of Camera reads in place of the camera (violet::camera, VIOLET_CAMERA_INPUT).
//!
//!   cargo run -p camera --example raw_from_jpeg -- PICTURE.jpg FOLDER [GAIN [SHUTTER_US [LIGHT]]]
//!
//! PICTURE stands upright and is 3072 x 4080 or larger; LIGHT is one of the tuning's grey
//! points (1 is noon under a clear sky, 7 a filament lamp).
use violet::photo::color::{shade, TONES};
use violet::photo::{look, lux_index, tuning, White};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: f32| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(or);
    let mut d = jpeg_decoder::Decoder::new(std::fs::File::open(&a[0])?);
    let rgb = d.decode()?;
    let wide = d.info().ok_or("not a picture")?.width as usize;
    let (gain, us, light) = (number(2, 1.0), number(3, 400.0) as u32, number(4, 1.0) as usize);
    let (w, h, stride) = (4080usize, 3072usize, 5104usize);

    let tuning = tuning(0x38ee);
    let kelvin = [9000.0, 6500.0, 5000.0, 4000.0, 4000.0, 4000.0, 4000.0, 2850.0, 2300.0, 1900.0][light];
    let look = look(tuning, &White { ratio: tuning.grey[light], kelvin }, lux_index(us, (gain * 256.0) as u32));
    let m = look.matrix;
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
    let det = m[0] * c(4, 5, 7, 8) - m[1] * c(3, 5, 6, 8) + m[2] * c(3, 4, 6, 7);
    let back = [c(4, 5, 7, 8), -c(1, 2, 7, 8), c(1, 2, 4, 5), -c(3, 5, 6, 8), c(0, 2, 6, 8), -c(0, 2, 3, 5), c(3, 4, 6, 7), -c(0, 1, 6, 7), c(0, 1, 3, 4)];
    let linear: Vec<f32> = (0..256).map(|v| look.tone.partition_point(|&t| t < v as f32) as f32 / TONES as f32).collect();

    let mut seed = 1u32;
    let mut normal = || {
        (0..12).fold(-6.0f32, |s, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            s + (seed >> 8) as f32 / (1 << 24) as f32
        })
    };
    let mut raw = vec![0u8; stride * h];
    for y in 0..h {
        for x in 0..w {
            // The sensor lies a quarter to the left of upright.
            let p = &rgb[(x * wide + h - 1 - y) * 3..][..3];
            // Green, blue; red, green.
            let (kind, i) = [(2, 1), (3, 2), (0, 0), (1, 1)][y % 2 * 2 + x % 2];
            let v: f32 = (0..3).map(|k| back[i * 3 + k] / det * linear[p[k] as usize]).sum();
            let v = v / look.gains[i] / shade(&look.mesh[kind], x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32);
            let noise = ((tuning.shot.0 + tuning.shot.1 * gain) * v.max(0.0) + 4.0e-7 + 1.0e-7 * gain * gain).sqrt();
            let n = ((v + normal() * noise) * 959.0 + 64.0).round().clamp(0.0, 1023.0) as u32;
            let at = y * stride + x / 4 * 5;
            raw[at + x % 4] = (n >> 2) as u8;
            raw[at + 4] |= ((n & 3) << (2 * (x % 4))) as u8;
        }
    }
    let words = |v: &[u32]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    const GBRG: u32 = 2 << 8;
    let bytes = raw.len() as u32;
    let mut still = words(&[0x3153_4356, bytes, 4080, 3072, stride as u32, 2 | GBRG, 0x38ee, us, (gain * 256.0) as u32, 430, 0, 0, 0, 0, 0, 0]);
    still.extend(&raw);
    // As targets/moto-g-play-2024/camera_frame.rs `bin_line` makes it.
    let mut preview = words(&[0x3146_4356, 1, 2040, 1536, 2040, 1 | GBRG, 0x38ee, 2]);
    for line in 0..1536 {
        let from = &raw[(line / 2 * 4 + line % 2) * stride..];
        preview.extend((0..2040).map(|x| ((from[x / 2 * 5 + x % 2] as u16 + from[x / 2 * 5 + x % 2 + 2] as u16 + 1) / 2) as u8));
    }
    std::fs::create_dir_all(&a[1])?;
    std::fs::write(format!("{}/camera-still", a[1]), still)?;
    std::fs::write(format!("{}/camera", a[1]), preview)?;
    Ok(())
}
