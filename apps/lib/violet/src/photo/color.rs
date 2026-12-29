//! What colour the light is, and from it how a raw frame's numbers become
//! colours: the sensor's tuning (tuning.rs) picked and mixed for one picture.
use super::raw::Raw;

/// Everything here is for one image sensor. Ranges are of the light's
/// brightness index (`lux`) or colour temperature; between two ranges the
/// values are mixed.
pub struct Tuning {
    pub sensor: u32,
    /// (red/green, blue/green) of a grey card, bluest daylight first, then three
    /// fluorescent lamps, then warmer and warmer light.
    pub grey: &'static [(f32, f32)],
    pub matrices: &'static [Matrix],
    pub tones: &'static [Tone],
    pub meshes: &'static [Mesh],
    /// Shot noise: the variance per signal (1 is white) at gain 1, and what each gain adds.
    pub shot: (f32, f32),
    pub optics: Optics,
}
pub struct Matrix {
    pub lux: (f32, f32),
    pub kelvin: (f32, f32),
    /// White-balanced sensor colours to sRGB's, linear, row by row.
    pub m: [f32; 9],
}
pub struct Tone {
    pub lux: (f32, f32),
    pub curve: [u8; 257],
}
/// Lens shading.
pub struct Mesh {
    pub kelvin: (f32, f32),
    pub gains: [[u16; COLUMNS * ROWS]; 4],
}
pub struct Optics {
    pub focal_mm: f32,
    pub f_number: f32,
    /// The focal length on 35 mm film.
    pub focal_35: u16,
}
pub const COLUMNS: usize = 17;
pub const ROWS: usize = 13;

/// The brightness index Qualcomm's tuning is written in: the exposure a scene
/// needs, in steps of 3%. About 200 is daylight, 350 a room, 430 a dark one.
pub fn lux_index(exposure_us: u32, gain_256: u32) -> f32 {
    (exposure_us.max(1) as f32 * gain_256.max(1) as f32 / 256.0).ln() / 1.03f32.ln()
}

/// Which two of `ranges` a value lies in or between, and how far towards the second.
fn place(ranges: impl Iterator<Item = (f32, f32)>, value: f32) -> (usize, usize, f32) {
    let (mut last, mut before) = (0, f32::MIN);
    for (i, (from, to)) in ranges.enumerate() {
        if value < from {
            return if i == 0 { (0, 0, 0.0) } else { (last, i, (value - before) / (from - before)) };
        }
        (last, before) = (i, to);
        if value <= to {
            break;
        }
    }
    (last, last, 0.0)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The points of `grey` along which daylight and lamps with a filament lie, and
/// their temperatures; the fluorescent ones stand beside it.
const LOCUS: [(usize, f32); 7] = [(0, 9000.0), (1, 6500.0), (2, 5000.0), (3, 4000.0), (7, 2850.0), (8, 2300.0), (9, 1900.0)];

/// The light's colour as the sensor sees it on grey, and its temperature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct White {
    /// red/green and blue/green.
    pub ratio: (f32, f32),
    pub kelvin: f32,
}
impl White {
    /// Towards `other` by `t`: a viewfinder's colours drift rather than jump.
    pub fn towards(&self, other: &White, t: f32) -> White {
        let ln = |a: f32, b: f32| mix(a.ln(), b.ln(), t).exp();
        White { ratio: (ln(self.ratio.0, other.ratio.0), ln(self.ratio.1, other.ratio.1)), kelvin: ln(self.kelvin, other.kelvin) }
    }
    /// Noon.
    pub fn day(tuning: &Tuning) -> White {
        White { ratio: tuning.grey.get(2).copied().unwrap_or((0.6, 0.6)), kelvin: 5000.0 }
    }
}

/// Estimate the light from a picture's tiles (black taken off, shading undone).
/// A tile counts the more the nearer its colour is to what grey can look like
/// under real light; what remains is averaged and brought back to that line. So a
/// lawn or a red wall does not turn the picture the other way.
pub fn estimate(tiles: &[[f32; 3]], tuning: &Tuning, lux: f32) -> White {
    let day = White::day(tuning);
    let usable = |t: &&[f32; 3]| t.iter().all(|&v| v > 0.004) && t.iter().all(|&v| v < 0.92);
    if tuning.grey.len() < 10 {
        // No measured greys: the picture's own mean is grey.
        let (mut sum, mut n) = ([0f32; 3], 0f32);
        for t in tiles.iter().filter(usable) {
            (0..3).for_each(|c| sum[c] += t[c]);
            n += 1.0;
        }
        if n < 1.0 {
            return day;
        }
        return White { ratio: ((sum[0] / sum[1]).clamp(0.2, 3.0), (sum[2] / sum[1]).clamp(0.2, 3.0)), kelvin: 5000.0 };
    }
    let line: Vec<(f32, f32, f32)> = LOCUS.iter().map(|&(i, k)| (tuning.grey[i].0.ln(), tuning.grey[i].1.ln(), k)).collect();
    let lamps: Vec<(f32, f32)> = tuning.grey[4..7].iter().map(|g| (g.0.ln(), g.1.ln())).collect();
    let (mut x, mut y, mut total) = (0f32, 0f32, 0f32);
    for t in tiles.iter().filter(usable) {
        let p = ((t[0] / t[1]).ln(), (t[2] / t[1]).ln());
        let (d, _, kelvin) = nearest(&line, p);
        // Fluorescent light, indoors only.
        let lamp = lamps.iter().map(|l| (l.0 - p.0).hypot(l.1 - p.1)).fold(f32::MAX, f32::min);
        let d = if lux > 260.0 { d.min(lamp + 0.03) } else { d };
        let near = (-(d / 0.10) * (d / 0.10)).exp();
        // Out of doors the light is not a lamp's, and a blue tile is likelier sky than shade.
        let likely = if lux < 240.0 { if kelvin < 4000.0 { 0.05 } else if kelvin > 7000.0 { 0.4 } else { 1.0 } } else if kelvin > 7000.0 { 0.3 } else { 1.0 };
        let w = near * likely * t[1].sqrt();
        x += p.0 * w;
        y += p.1 * w;
        total += w;
    }
    // A few tiles' worth of noon keeps a picture with nothing grey in it sensible.
    let prior = 0.004 * tiles.len() as f32;
    let centre = (day.ratio.0.ln(), day.ratio.1.ln());
    let p = ((x + centre.0 * prior) / (total + prior), (y + centre.1 * prior) / (total + prior));
    let (d, foot, kelvin) = nearest(&line, p);
    let keep = if d > 0.12 { 0.12 / d } else { 1.0 };
    let p = (mix(foot.0, p.0, keep), mix(foot.1, p.1, keep));
    White { ratio: (p.0.exp(), p.1.exp()), kelvin }
}
/// The distance from `p` to a line of (x, y, temperature), the nearest point on it and the temperature there.
fn nearest(line: &[(f32, f32, f32)], p: (f32, f32)) -> (f32, (f32, f32), f32) {
    let mut best = (f32::MAX, (0.0, 0.0), 0.0);
    for s in line.windows(2) {
        let (dx, dy) = (s[1].0 - s[0].0, s[1].1 - s[0].1);
        let t = (((p.0 - s[0].0) * dx + (p.1 - s[0].1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let foot = (s[0].0 + dx * t, s[0].1 + dy * t);
        let d = (p.0 - foot.0).hypot(p.1 - foot.1);
        if d < best.0 {
            best = (d, foot, 1.0 / mix(1.0 / s[0].2, 1.0 / s[1].2, t));
        }
    }
    best
}

/// A picture's own settings.
pub struct Look {
    /// White balance; the least is 1, so what clips in the sensor clips to white.
    pub gains: [f32; 3],
    pub matrix: [f32; 9],
    /// The tone curve over 0..=1, 0..=255.
    pub tone: Vec<f32>,
    /// Shading gains of red, green in red's rows, green in blue's rows, blue; empty without a tuning.
    pub mesh: [Vec<f32>; 4],
}
pub const TONES: usize = 4096;

pub fn look(tuning: &Tuning, white: &White, lux: f32) -> Look {
    let gains = [1.0 / white.ratio.0, 1.0, 1.0 / white.ratio.1];
    let least = gains.iter().copied().fold(f32::MAX, f32::min);
    let mut matrix = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    if !tuning.matrices.is_empty() {
        // Runs of matrices with one brightness, each in order of temperature.
        let runs: Vec<&[Matrix]> = tuning.matrices.chunk_by(|a, b| a.lux == b.lux).collect();
        let at = |run: &[Matrix]| {
            let (i, j, t) = place(run.iter().map(|m| m.kelvin), white.kelvin);
            std::array::from_fn::<f32, 9, _>(|k| mix(run[i].m[k], run[j].m[k], t))
        };
        let (i, j, t) = place(runs.iter().map(|r| r[0].lux), lux);
        let (a, b) = (at(runs[i]), at(runs[j]));
        matrix = std::array::from_fn(|k| mix(a[k], b[k], t));
    }
    let tone = if tuning.tones.is_empty() {
        (0..=TONES).map(|i| 255.0 * (i as f32 / TONES as f32).powf(1.0 / 2.2)).collect()
    } else {
        let (i, j, t) = place(tuning.tones.iter().map(|t| t.lux), lux);
        let curve: Vec<f32> = (0..257).map(|k| mix(tuning.tones[i].curve[k] as f32, tuning.tones[j].curve[k] as f32, t)).collect();
        // The table is in whole steps: smooth it, so skies do not show them.
        let smooth: Vec<f32> = (0..257).map(|k| if k < 2 || k > 254 { curve[k] } else { (curve[k - 2] + 2.0 * curve[k - 1] + 2.0 * curve[k] + 2.0 * curve[k + 1] + curve[k + 2]) / 8.0 }).collect();
        (0..=TONES)
            .map(|i| {
                let at = i as f32 * 256.0 / TONES as f32;
                let k = (at as usize).min(255);
                mix(smooth[k], smooth[k + 1], at - k as f32)
            })
            .collect()
    };
    let mesh = std::array::from_fn(|c| {
        if tuning.meshes.is_empty() {
            return Vec::new();
        }
        let (i, j, t) = place(tuning.meshes.iter().map(|m| m.kelvin), white.kelvin);
        (0..COLUMNS * ROWS).map(|k| mix(tuning.meshes[i].gains[c][k] as f32, tuning.meshes[j].gains[c][k] as f32, t) / 1024.0).collect()
    });
    Look { gains: gains.map(|g| g / least), matrix, tone, mesh }
}

/// Shading at a place in the picture, 0..=1 across and down.
pub fn shade(mesh: &[f32], x: f32, y: f32) -> f32 {
    if mesh.is_empty() {
        return 1.0;
    }
    let (x, y) = (x.clamp(0.0, 1.0) * (COLUMNS - 1) as f32, y.clamp(0.0, 1.0) * (ROWS - 1) as f32);
    let (i, j) = ((x as usize).min(COLUMNS - 2), (y as usize).min(ROWS - 2));
    let (tx, ty) = (x - i as f32, y - j as f32);
    let row = |j: usize| mix(mesh[j * COLUMNS + i], mesh[j * COLUMNS + i + 1], tx);
    mix(row(j), row(j + 1), ty)
}

/// The mean colour of each of 48 x 36 tiles, black taken off and shading undone
/// (by the noon mesh: the light is not known yet).
pub fn tiles(raw: &Raw, tuning: &Tuning) -> Vec<[f32; 3]> {
    const ACROSS: usize = 48;
    const DOWN: usize = 36;
    let mesh = look(tuning, &White::day(tuning), 300.0).mesh;
    let mut out = Vec::with_capacity(ACROSS * DOWN);
    let (cells_x, cells_y) = (raw.width / 2, raw.height / 2);
    for ty in 0..DOWN {
        for tx in 0..ACROSS {
            let mut sum = [0f32; 4];
            // Eight by six cells spread over the tile.
            for sy in 0..6 {
                for sx in 0..8 {
                    let cx = (tx * 8 + sx) * cells_x / (ACROSS * 8);
                    let cy = (ty * 6 + sy) * cells_y / (DOWN * 6);
                    let cell = raw.cell(cx, cy);
                    (0..4).for_each(|c| sum[c] += cell[c]);
                }
            }
            let at = ((tx as f32 + 0.5) / ACROSS as f32, (ty as f32 + 0.5) / DOWN as f32);
            let v: [f32; 4] = std::array::from_fn(|c| sum[c] / 48.0);
            // A clipped tile stays clipped, whatever its shading.
            if v.iter().any(|&v| v > 0.95) {
                out.push([1.0; 3]);
                continue;
            }
            let v: [f32; 4] = std::array::from_fn(|c| v[c] * shade(&mesh[c], at.0, at.1));
            // Shading may take a dim corner past 1; it is the ratio that counts.
            let over = v.iter().copied().fold(1.0, f32::max);
            out.push([v[0] / over * 0.9, (v[1] + v[2]) / 2.0 / over * 0.9, v[3] / over * 0.9]);
        }
    }
    out
}

/// For a sensor without a tuning: the picture's mean is grey and nothing else is known.
pub static PLAIN: Tuning = Tuning {
    sensor: 0,
    grey: &[],
    matrices: &[],
    tones: &[],
    meshes: &[],
    shot: (1.0e-4, 1.0e-4),
    optics: Optics { focal_mm: 0.0, f_number: 0.0, focal_35: 0 },
};
pub fn tuning(sensor: u32) -> &'static Tuning {
    super::tuning::ALL.iter().find(|t| t.sensor == sensor).copied().unwrap_or(&PLAIN)
}
