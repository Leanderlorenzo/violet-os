//! The shade under what lies on something light: the OS Store's card on its page, and the white shape while a finger has it (docs/design/os-store/v29.md, "Measured", 1: a menu's shade is there in its first picture, soft and wide, and never says "edge").
//! In the dark there is none: there what floats is told by its own grey.
//!
//! It is drawn before what lies there, and only round it: what is under that is left as it is. Each row is one share between the two ends, and its sides are the same in every row, so a shade under a card costs what a few lines of words cost.
use crate::{
    canvas::{blend_slice_w, mix_w},
    faceplate::SCALE,
    Canvas,
};

/// How a thing lies over what is under it: so far down its shade falls, so soft it is on both sides of the edge (points), and so much of it there is at the most.
#[derive(Clone, Copy, Debug)]
pub struct Lies {
    pub down: f32,
    pub soft: f32,
    pub much: f32,
}

/// The shade of a box (left, top, width, height) with that corner, in points; `there`: how much of it there is by now.
pub fn under(cv: &mut Canvas, at: [f32; 4], corner: f32, lies: Lies, there: f32) {
    let much = lies.much * there.clamp(0.0, 1.0) * 256.0;
    let ([x, y, w, h], soft) = (at.map(|v| v * SCALE), lies.soft * SCALE);
    if much < 0.5 || w < 1.0 || h < 1.0 {
        return;
    }
    let (r, clip) = ((corner * SCALE).min(w / 2.0).min(h / 2.0), cv.clip());
    let (top, mid) = (y + lies.down * SCALE, [x + w / 2.0, y + h / 2.0 + lies.down * SCALE]);
    // (half of it at the edge, nothing `soft` outside)
    let share = |d: f32| {
        let t = ((soft - d) / (2.0 * soft)).clamp(0.0, 1.0);
        (much * t * t * (3.0 - 2.0 * t)).round() as u32
    };
    let away = |i: i32, m: f32, half: f32| (i as f32 + 0.5 - m).abs() - half + r;
    let (from, to) = (((x - soft).floor() as i32).max(clip.x0), ((x + w + soft).ceil() as i32).min(clip.x1));
    // (between these two the distance is only up or down; and these are whole under the box itself)
    let (a, b) = (((x + r).ceil() as i32).clamp(from, to.max(from)), ((x + w - r).floor() as i32).clamp(from, to.max(from)));
    let own = [(y + r).ceil() as i32, (y + h - r).floor() as i32];
    if from >= to {
        return;
    }
    let sides: Vec<u32> = (from..to).map(|i| share(away(i, mid[0], w / 2.0) - r)).collect();
    for row in ((top - soft).floor() as i32).max(clip.y0)..((top + h + soft).ceil() as i32).min(clip.y1) {
        let v = away(row, mid[1], h / 2.0);
        let line = &mut cv.px[row as usize * cv.w..][..to as usize];
        let covered = (own[0]..own[1]).contains(&row);
        let ends = if covered { [a.min(x.ceil() as i32).max(from), b.max((x + w).floor() as i32).min(to)] } else { [a, b] };
        for part in [from..ends[0], ends[1].max(ends[0])..to] {
            for i in part {
                let much = if v <= 0.0 { sides[(i - from) as usize] } else {
                    let u = away(i, mid[0], w / 2.0);
                    share(u.max(0.0).hypot(v) + u.max(v).min(0.0) - r)
                };
                if much > 0 {
                    line[i as usize] = mix_w(line[i as usize], 0xFF00_0000, much);
                }
            }
        }
        // (where the box has no bend its own rows hide this)
        if b > a && !(row as f32 >= y.ceil() && (row as f32) < (y + h).floor()) {
            blend_slice_w(&mut line[a as usize..b as usize], 0xFF00_0000, share(v - r));
        }
    }
}

#[cfg(test)]
mod tests;
