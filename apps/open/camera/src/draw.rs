//! How the Camera looks: black, the picture, and one row under it. view.rs says what there is, place.rs where it stands.
//!
//! At rest only the live picture is another one from frame to frame, and only its place is drawn and shown. While something is on its way all
//! of the glass is drawn: the live picture once, a body or two, the row.
use crate::body::{veiled, Place};
use crate::place::{self as at, ACROSS, LIVE};
use crate::signs;
use crate::view::{Key, Page, View};
use std::time::Instant;
use violet::canvas::mix_slices;
use violet::corner::{Cut, CURVE};
use violet::faceplate::{self as fp, spring::smoothstep as smooth, studio as st, SCALE};
use violet::{mix, Canvas, Color, Rect};

/// A tone with so much of it there, for what is written.
fn ink(c: Color, there: f32) -> Color {
    c & 0xff_ffff | ((there.clamp(0.0, 1.0) * 253.0) as u32 + 1).min(254) << 24
}
fn glass(top: f32, foot: f32) -> Rect {
    Rect::new(0, fp::px(top), fp::px(at::W), fp::px(foot))
}
/// A circle's line, so much of it there, on a shade that keeps it seen on something white.
fn circle(cv: &mut Canvas, (x, y): (f32, f32), r: f32, line: f32, there: f32) {
    let (x, y, r, line) = (x * SCALE, y * SCALE, r * SCALE, line * SCALE);
    let reach = r + line + 6.0;
    let room = Rect::new((x - reach) as i32, (y - reach) as i32, (x + reach) as i32 + 1, (y + reach) as i32 + 1).intersect(cv.clip());
    for py in room.y0..room.y1 {
        for px in room.x0..room.x1 {
            let far = ((px as f32 + 0.5 - x).hypot(py as f32 + 0.5 - y) - r).abs() - line / 2.0;
            if far < 5.0 {
                cv.blend(px, py, at::BLACK, 0.20 * there * (1.0 - far.max(0.0) / 5.0).powi(2));
                cv.blend(px, py, at::WHITE, there * (0.5 - far).clamp(0.0, 1.0));
            }
        }
    }
}

/// "Today, 08:12", "24 December, 21:39" of an EXIF time.
pub fn day(when: &str, today: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let part = |a: usize, b: usize| when.get(a..b).and_then(|s| s.parse::<usize>().ok());
    match (part(5, 7), part(8, 10), when.get(11..16)) {
        (Some(_), Some(_), Some(time)) if today.len() == 10 && when.starts_with(today) => format!("Today, {time}"),
        (Some(month @ 1..=12), Some(day), Some(time)) => format!("{day} {}, {time}", MONTHS[month - 1]),
        _ => String::new(),
    }
}
/// "1×", "1.4×".
pub fn times(zoom: f32) -> String {
    let tenths = (zoom * 10.0).round() as i32;
    if tenths % 10 == 0 { format!("{}×", tenths / 10) } else { format!("{}.{}×", tenths / 10, tenths % 10) }
}

impl View {
    /// Go on to `now` and draw what is another than before; where that is.
    pub fn frame(&mut self, cv: &mut Canvas, now: Instant) -> Option<Rect> {
        let another = self.step(now) | std::mem::take(&mut self.dirty);
        let fresh = std::mem::take(&mut self.fresh);
        let live = self.page == Page::Live && !self.look.moving() && self.look.value == 0.0;
        if live && self.fly.is_empty() {
            if !another && !fresh {
                return None;
            }
            self.live_picture(cv, 1.0, now);
            if !another {
                return Some(glass(at::TOP, at::FOOT));
            }
            cv.fill(glass(at::FOOT, at::H), at::BLACK);
            // (over the picture there is nothing of ours, but for what a body left there)
            cv.fill(glass(0.0, at::TOP), at::BLACK);
            self.row(cv);
            return Some(cv.bounds());
        }
        if !another && !(fresh && self.shows_live() > 0.0) {
            return None;
        }
        self.asks();
        let seen = self.shows_live();
        for (from, to) in [(0.0, if seen > 0.0 { at::TOP } else { at::H }), (at::FOOT, at::H)] {
            cv.fill(glass(from, to), at::BLACK);
        }
        if seen > 0.0 {
            self.live_picture(cv, seen, now);
        }
        if self.roll.value > 0.0 {
            self.tiles(cv);
        }
        self.row(cv);
        self.pictures(cv);
        self.bodies(cv);
        Some(cv.bounds())
    }
    /// What will be seen next is read while nothing moves.
    fn asks(&mut self) {
        if self.page == Page::Photo {
            for i in [self.at, self.at + 1, self.at.wrapping_sub(1)] {
                self.wishes(i, true);
            }
        }
        if self.page == Page::All || self.roll.value > 0.0 {
            let step = at::TILE + at::TILE_GAP;
            let first = ((self.scroll.offset() - at::TOP) / step).floor().max(0.0) as usize;
            for i in first * ACROSS..(first + 9) * ACROSS {
                self.wishes(i, false);
            }
        }
    }

    // ---------- the live picture ----------
    fn live_picture(&mut self, cv: &mut Canvas, seen: f32, now: Instant) {
        let place = glass(at::TOP, at::FOOT);
        let cut = Cut::new(place, at::CORNER * SCALE, CURVE);
        let (wide, veil) = (LIVE.0, self.veil.value.clamp(0.0, 1.0));
        let here = |v: &Vec<u32>| v.len() == LIVE.0 * LIVE.1;
        let (live, soft) = (here(&self.live), here(&self.soft));
        let dark = 1.0 - seen * (1.0 - 0.34 * self.counts.value.clamp(0.0, 1.0));
        let width = cv.w;
        for y in 0..LIVE.1 {
            let line = place.y0 + y as i32;
            let out = &mut cv.px[line as usize * width..][..wide];
            let own = |v: &'_ [u32]| -> *const [u32] { &v[y * wide..][..wide] };
            // Safety: rows of two buffers nothing writes to meanwhile.
            let (a, b) = unsafe { (live.then(|| &*own(&self.live)), soft.then(|| &*own(&self.soft))) };
            match (a, b) {
                (Some(a), _) if veil <= 0.004 => out.copy_from_slice(a),
                (_, Some(b)) if veil >= 0.996 => out.copy_from_slice(b),
                (Some(a), Some(b)) => mix_slices(out, a, b, (veil * 256.0) as u32),
                // (nothing was seen yet: it comes out of the black)
                (Some(a), None) => veiled_black(out, a, veil),
                _ => out.fill(at::BLACK),
            }
            if dark > 0.004 {
                let light = ((1.0 - dark) * 256.0) as u32;
                out.iter_mut().for_each(|p| *p = 0xff00_0000 | (*p & 0xff00ff) * light >> 8 & 0xff00ff | (*p & 0xff00) * light >> 8 & 0xff00);
            }
            let (from, to) = cut.whole(line);
            for x in (0..from).chain(to.max(from)..wide as i32) {
                let p = &mut out[x as usize];
                *p = mix(at::BLACK, *p, cut.at(x, line) as f32 / 255.0);
            }
        }
        // Over it: as much of it as there is of the picture.
        let there = smooth(0.35, 1.0, seen);
        if there <= 0.0 {
            return;
        }
        if self.thirds_in.value > 0.004 {
            let much = (self.thirds_in.value * there * 0.38 * 256.0) as u32;
            for i in 1..3 {
                cv.blend_span_weight(place.y0 + (LIVE.1 * i / 3) as i32, 0, wide as i32, at::WHITE, much);
                for y in place.y0..place.y1 {
                    cv.blend_span_weight(y, (wide * i / 3) as i32, (wide * i / 3) as i32 + 1, at::WHITE, much);
                }
            }
        }
        if self.dark {
            for (i, line) in ["The camera did not start", "Touch to try again"].iter().enumerate() {
                st::words_centred(cv, &self.fonts, line, at::W / 2.0, at::TOP + at::HIGH / 2.0 - 20.0 + 20.0 * i as f32, [at::WHITE, at::SECOND][i]);
            }
            return;
        }
        self.marked(cv, there);
        self.nearness(cv, there);
        if self.counts.value > 0.004 {
            let left = self.left(now).unwrap_or(1).max(1);
            let style = fp::t().readout_xl;
            self.fonts.label_mid(cv, style, &left.to_string(), 0.0, at::W, at::TOP + (at::HIGH - style.line) / 2.0, ink(at::WHITE, self.counts.value * there));
        }
    }
    /// The place that was touched: a circle that comes to it, and the light's line beside it once that is pulled.
    fn marked(&self, cv: &mut Canvas, there: f32) {
        let Some(m) = &self.mark else { return };
        let place = glass(at::TOP, at::FOOT);
        cv.set_clip(place);
        let seen = m.seen.value.clamp(0.0, 1.0) * there;
        circle(cv, m.at, 27.0 + 10.0 * (1.0 - m.seen.value), if m.sharp { 2.0 } else { 1.4 }, seen * if m.sharp { 1.0 } else { 0.8 });
        let line = m.line.value.clamp(0.0, 1.0) * seen;
        if line > 0.004 {
            let half = 46.0;
            let x = (m.at.0 + if m.at.0 > at::W - 70.0 { -46.0 } else { 46.0 }) * SCALE;
            let (y, dot) = (m.at.1 * SCALE, (m.at.1 - m.light as f32 / 16.0 * half) * SCALE);
            for (wide, tone, much) in [(5.0, at::BLACK, 0.16), (3.0, at::WHITE, 0.62)] {
                for py in ((y - half * SCALE) as i32).max(place.y0)..((y + half * SCALE) as i32).min(place.y1) {
                    if (py as f32 - dot).abs() > 15.0 {
                        cv.blend_span_weight(py, (x - wide / 2.0) as i32, (x + wide / 2.0).ceil() as i32, tone, (much * line * 256.0) as u32);
                    }
                }
            }
            circle(cv, (x / SCALE, dot / SCALE), 4.0, 2.0, line);
        }
        cv.reset_clip();
    }
    /// How near it is, on the picture's foot.
    fn nearness(&self, cv: &mut Canvas, there: f32) {
        let k = self.touch.of(&Key::Near);
        let (x, y, w, h) = k.rect(at::W / 2.0 - at::NEAR.0 / 2.0, at::NEAR_Y - at::NEAR.1 / 2.0, at::NEAR.0, at::NEAR.1);
        cv.round_rect_alpha(fp::bounds(x, y, w, h), h, at::BLACK, (0.42 + 0.16 * k.tone) * there);
        let style = st::text_style();
        self.fonts.label_mid(cv, style, &times(self.zoom.value), 0.0, at::W, at::NEAR_Y - style.line / 2.0, ink(at::WHITE, there));
    }

    // ---------- the row under it ----------
    fn row(&mut self, cv: &mut Canvas) {
        let (look, roll) = (self.look.value.clamp(0.0, 1.0), self.roll.value.clamp(0.0, 1.0));
        let live = 1.0 - smooth(0.0, 0.6, look);
        let one = smooth(0.4, 1.0, look) * (1.0 - smooth(0.0, 0.5, roll));
        self.between(cv, live, one);

        // The shutter: its disc closes while the camera is off, and is a square while it counts.
        let (x, y) = (at::W / 2.0 * SCALE, at::ROW_Y * SCALE);
        let shut = self.shut.value.clamp(0.0, 1.0);
        cv.ring(x, y, (at::RING - at::RING_LINE / 2.0) * SCALE, at::RING_LINE * SCALE, at::WHITE);
        let tone = if self.dark { at::QUIET } else { mix(at::WHITE, 0xffd0_d0d0, shut) };
        let counts = self.counts.value.clamp(0.0, 1.0);
        let r = (at::DISC - 3.0 * shut) * (1.0 - 0.58 * smooth(0.0, 1.0, look));
        let r = r + (13.0 - r) * counts;
        let corner = r + (5.0 - r) * counts;
        let side = r * SCALE;
        if counts > 0.0 {
            cv.soft_rect_in(Rect::new((x - side).round() as i32, (y - side).round() as i32, (x + side).round() as i32, (y + side).round() as i32), corner * SCALE, 2.0, tone);
        } else {
            cv.circle(x, y, side, tone);
        }
        if self.timer > 0 {
            let style = fp::t().title;
            self.fonts.label_mid(cv, style, &self.timer.to_string(), 0.0, at::W, at::ROW_Y - style.line / 2.0, ink(at::BLACK, live * (1.0 - counts)));
        }

        // At the left the last picture; under one that is shown the way to all of them.
        let k = self.touch.of(&Key::Left);
        let key = |k: &fp::touch::Pressed, p: Place| p.moved(k.scale(at::SIDE, at::SIDE), (0.0, 0.0));
        let place = key(&k, at::left_key());
        let ground = |cv: &mut Canvas, p: &Place, tone: f32, there: f32| cv.soft_rect(p.room(), p.corner, ink(mix(at::KEY, at::KEY_DOWN, tone), there));
        // While it is out of its corner, or on its way there, what stood there before is seen. Another one than the last goes out over that,
        // which stands there again by then.
        let other = look > 0.0 && self.page == Page::Live && self.at > 0;
        let i = if other { 0 } else if look > 0.0 { usize::MAX } else { self.fly.len() };
        let last = self.names.get(i).and_then(|n| self.tiles.get(n)).cloned().flatten();
        if look > 0.0 || last.is_none() {
            ground(cv, &place, k.tone, live.max(one));
        }
        match last {
            Some(p) => {
                // (it is gone before the next one lies on it)
                let old = self.fly.iter().map(|f| smooth(0.35, 0.85, f.way.value)).fold(0.0, f32::max);
                self.bodies.draw(cv, &p, &place, (1.0, (0.5, 0.5)), if other { live } else { 1.0 }, (0.25 * k.tone).max(old));
            }
            None => self.wishes(i, false),
        }
        signs::all(cv, (at::LEFT, at::ROW_Y), 24.0, one, at::WHITE);

        // At the right the other camera; under a picture the can, which keeps what was thrown into it for a while.
        let k = self.touch.of(&Key::Right);
        ground(cv, &key(&k, at::right_key()), k.tone, live.max(one));
        signs::round(cv, (at::RIGHT, at::ROW_Y), 24.0, self.turned(), live * if self.dark { 0.4 } else { 1.0 }, at::WHITE);
        let back = self.gone.as_ref().map_or(0.0, |g| smooth(0.62, 1.0, g.way.value));
        let there = one * if self.names.is_empty() && self.gone.is_none() { 0.4 } else { 1.0 };
        fp::taken::can(cv, (at::RIGHT, at::ROW_Y), 22.0, 0.0, back, there, at::WHITE);
    }
    /// Between the picture and the shutter: a line, and what it becomes; when a picture was taken; what has to be said.
    fn between(&mut self, cv: &mut Canvas, live: f32, one: f32) {
        let top = at::GAP_Y - st::text_style().line / 2.0;
        if let Some(what) = self.said() {
            return st::words_centred(cv, &self.fonts, what, at::W / 2.0, top, at::WHITE);
        }
        if one > 0.004 {
            let name = self.names.get(self.at);
            let words = match name.and_then(|n| self.when.get(n)) {
                Some(when) => day(when, &self.today),
                None if name.is_none() => "No pictures".into(),
                None => String::new(),
            };
            st::words_centred(cv, &self.fonts, &words, at::W / 2.0, top, ink(at::WHITE, one));
        }
        if live <= 0.004 {
            return;
        }
        if self.tray.far() <= 0.0 && !self.tray.moving() {
            let r = fp::bounds(at::W / 2.0 - at::LINE.0 / 2.0, at::GAP_Y - at::LINE.1 / 2.0, at::LINE.0, at::LINE.1);
            return cv.round_rect_alpha(r, at::LINE.1, at::QUIET, live);
        }
        // What is written on it: a sign and a word each, white where it is on.
        let (timer, thirds, fonts) = (self.timer, self.thirds, &self.fonts);
        let tones = [Key::Timer, Key::Thirds].map(|k| self.touch.of(&k).tone);
        let what = timer as u64 | (thirds as u64) << 8 | ((tones[0] * 15.0) as u64) << 16 | ((tones[1] * 15.0) as u64) << 24;
        self.tray.draw(cv, [0, 0], what, |cv, dx, dy| {
            let (dx, dy) = (dx as f32 / SCALE, dy as f32 / SCALE);
            let (left, half) = (at::W / 2.0 - at::TRAY.0 / 2.0 + dx, at::TRAY.0 / 2.0);
            let words = [if timer > 0 { format!("{timer} s") } else { "Timer".into() }, "Grid".into()];
            for (i, word) in words.iter().enumerate() {
                let on = [timer > 0, thirds][i];
                let tone = mix(if on { at::WHITE } else { at::SECOND }, at::WHITE, tones[i] * 0.5);
                let wide = 20.0 + 8.0 + fonts.width(st::text_style(), word);
                let x = (left + half * i as f32 + (half - wide) / 2.0 + [3.0, -3.0][i]).round();
                let middle = (x + 10.0, at::GAP_Y + dy);
                if i == 0 { signs::timer(cv, middle, 20.0, timer as f32 / 12.0, 1.0, tone) } else { signs::thirds(cv, middle, 20.0, 1.0, tone) }
                fonts.label(cv, st::text_style(), word, x + 28.0, top + dy, tone);
            }
        });
    }

    // ---------- pictures ----------
    /// The one that is shown, those beside it, and the way of it between its three places.
    fn pictures(&mut self, cv: &mut Canvas) {
        let (look, roll) = (self.look.value.clamp(0.0, 1.0), self.roll.value.clamp(0.0, 1.0));
        // (among all of them it is a tile like the others)
        if look <= 0.0 || self.page == Page::All && !self.roll.moving() && roll >= 1.0 {
            return;
        }
        // From all of them back to the live picture nothing is carried.
        if self.page == Page::Live && roll > 0.0 {
            return;
        }
        let comes_back = self.gone.as_ref().is_some_and(|g| g.back);
        let rests = look >= 1.0 && roll <= 0.0;
        for i in [self.at.wrapping_sub(1), self.at + 1, self.at] {
            let (own, Some(name)) = (i == self.at, self.names.get(i)) else { continue };
            let aside = (i as f32 - self.at as f32) * (at::W + at::BESIDE) + self.slide.value;
            if !own && (!rests || aside.abs() >= at::W) || own && comes_back {
                continue;
            }
            // (one that is not read yet stands there as its tile is, soft, and gets sharp where it is)
            let Some(picture) = self.views.get(name).or_else(|| self.tiles.get(name).and_then(|t| t.as_ref())).cloned() else {
                if own && rests {
                    let r = at::picture().moved(1.0, (aside * SCALE, 0.0));
                    cv.soft_rect(r.room(), r.corner, at::KEY);
                }
                continue;
            };
            let mut place = at::whole(picture.size()).moved(1.0, (aside * SCALE, 0.0));
            let mut near = (1.0, (0.5, 0.5));
            let mut seen = 1.0;
            if own {
                let (px, py) = (self.pull[0].value, self.pull[1].value);
                let pulled = (py.max(0.0).hypot(px) / 420.0).clamp(0.0, 1.0);
                let size = self.near.size.value;
                place = place.moved((1.0 - 0.26 * pulled) * size.min(1.0), (px * SCALE, py * SCALE));
                near = (size.max(1.0), self.near.at);
                place = at::left_key().towards(&place, look).towards(&at::tile(self.at, self.scroll.offset()), roll);
                // (the corner has the newest one: another one runs out as it gets there)
                if self.at != self.fly.len() && self.page == Page::Live {
                    seen = smooth(0.02, 0.34, look);
                }
            }
            let large = self.more.as_ref().filter(|m| own && m.0 == *name && near.0 > 1.0).map(|m| m.1.clone());
            self.bodies.draw(cv, large.as_ref().unwrap_or(&picture), &place, near, seen, 0.0);
        }
    }
    fn tiles(&mut self, cv: &mut Canvas) {
        let there = self.roll.value.clamp(0.0, 1.0) * self.look.value.clamp(0.0, 1.0);
        let scrolled = self.scroll.offset();
        let step = at::TILE + at::TILE_GAP;
        let first = ((scrolled - at::TOP) / step).floor().max(0.0) as usize * ACROSS;
        // (the one that is on its way is no tile yet)
        let away = (self.roll.moving() || self.roll.value < 1.0) && self.page != Page::Live;
        let foot = fp::px(at::ROW_Y - at::RING - 10.0);
        cv.set_clip(Rect::new(0, 0, fp::px(at::W), foot));
        for i in first..self.names.len() {
            let place = at::tile(i, scrolled);
            if place.at[1] >= foot as f32 {
                break;
            }
            if away && i == self.at {
                continue;
            }
            let dark = 0.25 * self.touch.of(&Key::Tile(i)).tone;
            match self.names.get(i).and_then(|n| self.tiles.get(n)).cloned().flatten() {
                Some(p) => self.bodies.draw(cv, &p, &place, (1.0, (0.5, 0.5)), there, dark),
                None => cv.soft_rect(place.room(), place.corner, ink(at::KEY, there)),
            }
        }
        cv.reset_clip();
        // Behind the time they go softly, and out of sight before the shutter.
        let end = at::ROW_Y - at::RING - 10.0;
        fp::edges::Page::new().head(fp::edges::TIME, scrolled).foot_ends(end, end, 44.0).on(at::BLACK).over(cv);
    }
    /// What goes into its corner because it was taken, and what goes into the can and comes out of it.
    fn bodies(&mut self, cv: &mut Canvas) {
        if let Some((g, picture)) = self.gone.as_ref().and_then(|g| Some((g, g.picture.clone()?))) {
            let k = g.way.value.clamp(0.0, 1.0);
            if k < 1.0 {
                let place = g.from.towards(&at::in_the_can(), k);
                self.bodies.draw(cv, &picture, &place, (1.0, (0.5, 0.5)), 1.0 - smooth(0.90, 0.995, k), 0.0);
            }
        }
        for i in 0..self.fly.len() {
            let (picture, k) = (self.fly[i].picture.clone(), self.fly[i].way.value.clamp(0.0, 1.0));
            self.bodies.draw(cv, &picture, &at::picture().towards(&at::left_key(), k), (1.0, (0.5, 0.5)), 1.0, 0.0);
        }
    }
}

/// A row that comes out of the black: `gone` of it is not there yet.
fn veiled_black(out: &mut [u32], row: &[u32], gone: f32) {
    out.fill(at::BLACK);
    veiled(out, row, 1.0 - gone, 0.0);
}
