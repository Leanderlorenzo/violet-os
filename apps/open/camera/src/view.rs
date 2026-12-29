//! What the Camera shows, and what a finger does with it. draw.rs draws it, place.rs says where everything stands.
//!
//! Three states, one page: the live picture; a picture that was taken, in the very place of the live one; and all of them. Between them one
//! body moves: the picture goes into its corner when it was taken, comes out of it when that is touched, and goes into its tile among the
//! others. Two numbers say all of that (`look`, `roll`), a finger can take either of them at any moment, and nothing else moves by itself.
//!
//! The shutter stands under all three. In the live picture it takes one; anywhere else it is the way back to that.
use crate::album::{self, Pixels};
use crate::body::{Bodies, Place, Shown};
use crate::place::{self as at, ACROSS, LIVE, TILE_GAP};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use violet::faceplate::{self as fp, pours::{Pour, Shape}, scroll::Scroller, spring::{rubberband, Motion, Tracker}, touch::Touch, tokens::gesture, Typography};
use violet::frame;
use violet::photo::stretch;
use violet::{Pinch, PinchEvent};

/// What is thrown away can be had back for so long.
pub const STAYS: Duration = Duration::from_secs(7);
/// How long something is said, and the mark stands where one touched once it is sharp there.
const SAID: Duration = Duration::from_millis(3500);
const MARKED: Duration = Duration::from_millis(1600);
/// A place that is not sharp by then is let go of: there is nothing to see in it.
const LOOKS_FOR: Duration = Duration::from_millis(3200);
/// So far (points) or so fast (points a second) a picture is pulled to be let go of.
const LETS_GO: (f32, f32) = (84.0, 560.0);
/// Live pictures of a camera that was just turned on that are not shown: it does not know the light yet.
const BLIND: u32 = 4;
/// Pictures that are developed at once: one, and so many wait.
const WAITING: usize = 4;
/// Pictures kept ready beside the one that is shown, and tiles.
const READY: usize = 5;
const TILES: usize = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Live,
    Photo,
    All,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Shutter,
    Left,
    Right,
    Near,
    Line,
    Timer,
    Thirds,
    Tile(usize),
}
/// What the page cannot do itself.
#[derive(Clone, PartialEq, Debug)]
pub enum Do {
    /// Take the picture: how near.
    Shoot(f32),
    Round,
    /// Get this place of the picture sharp and light: 0..1 across and down, as it is seen.
    Look(f32, f32),
    Lighter(i32),
}
#[derive(Debug, PartialEq)]
pub enum Wish {
    /// A picture's tile; the picture as large as the glass; larger than that (true: all of it).
    Tile(String),
    View(String),
    More(String, bool),
}

/// The place that was touched in the live picture.
pub struct Mark {
    pub at: (f32, f32),
    pub seen: Motion,
    pub sharp: bool,
    /// How much lighter, in eighths of a stop, and how much of its line is there.
    pub light: i32,
    pub line: Motion,
    since: Instant,
}
/// A picture on its way from its place into the corner.
pub struct Fly {
    pub picture: Rc<Shown>,
    pub way: Motion,
}
/// A picture that was thrown away: it is in the key, and comes out again if that is touched.
pub struct Gone {
    pub name: String,
    i: usize,
    pub picture: Option<Rc<Shown>>,
    pub from: Place,
    /// 0 in its place, 1 in the key.
    pub way: Motion,
    until: Option<Instant>,
    pub back: bool,
}
/// The picture nearer: how many times, and which place of it is in the middle of its own.
pub struct Near {
    pub size: Motion,
    pub at: (f32, f32),
}
enum Grip {
    /// A key, or nothing; nothing else is meant by it.
    Key(Option<Key>),
    /// The live picture: a touch, a pull up or down for what stands under it, or for the light.
    Picture,
    Light(i32),
    Tray(f32),
    Zoom(f32),
    /// A picture: aside to the next, down (or to the right from the first) back into its corner; nearer it is moved.
    Photo,
    Slide,
    Pull,
    Shift,
    /// All of them: scrolled, or to the right back into the one.
    All,
    Back,
}
struct Finger {
    grip: Grip,
    /// Where it came down, and where what it does now began.
    begun: (f32, f32),
    from: (f32, f32),
    last: (f32, f32),
    trail: Tracker,
    down: Instant,
}

pub struct View {
    pub fonts: Typography,
    pub bodies: Bodies,
    ask: Sender<Wish>,
    pub does: Vec<Do>,
    pub page: Page,
    /// Newest first, and which one is shown.
    pub names: Vec<String>,
    pub at: usize,
    developing: usize,
    pub views: HashMap<String, Rc<Shown>>,
    pub tiles: HashMap<String, Option<Rc<Shown>>>,
    asked: HashSet<(u8, String)>,
    /// The picture larger than the glass, for looking nearer; and whether that is all of it.
    pub more: Option<(String, Rc<Shown>, bool)>,
    /// When each was taken, as its file says it, and which day it is.
    pub when: HashMap<String, String>,
    pub today: String,

    /// The live picture, and the same out of focus: what stands there while no camera does.
    pub live: Vec<u32>,
    pub fresh: bool,
    pub soft: Vec<u32>,
    pub veil: Motion,
    blind: u32,
    pub front: bool,
    turned: Motion,
    pub dark: bool,
    pub zoom: Motion,
    pub mark: Option<Mark>,
    pub tray: Pour,
    pub timer: u8,
    pub thirds: bool,
    pub thirds_in: Motion,
    pub count: Option<Instant>,
    pub counts: Motion,
    ticks: i32,
    taking: bool,
    pub shut: Motion,
    pub fly: Vec<Fly>,

    /// 0 the live picture, 1 one that was taken; 0 that one, 1 all of them.
    pub look: Motion,
    pub roll: Motion,
    pub scroll: Scroller,
    pub slide: Motion,
    pub pull: [Motion; 2],
    pub near: Near,
    pub gone: Option<Gone>,
    said: Option<(String, Instant)>,
    pub touch: Touch<Key>,
    finger: Option<Finger>,
    pinch: Pinch,
    /// How near it was as the two fingers came down, and how far they were apart.
    pinched: Option<(f32, f32)>,
    taps: Option<(Instant, (f32, f32))>,
    pub dirty: bool,
}

/// The line under the picture and what it becomes: the menus' own body and movement.
fn tray() -> Pour {
    let line = Shape::round([at::W / 2.0 - at::LINE.0 / 2.0, at::GAP_Y - at::LINE.1 / 2.0, at::LINE.0, at::LINE.1], at::QUIET);
    let card = Shape { at: [at::W / 2.0 - at::TRAY.0 / 2.0, at::GAP_Y - at::TRAY.1 / 2.0, at::TRAY.0, at::TRAY.1], corner: at::TRAY.1 / 2.0, tone: at::KEY };
    Pour::new(line, card).itself()
}
/// On its way to 1, from 0.
fn comes() -> Motion {
    let mut m = Motion::at(0.0);
    m.aim(1.0);
    m
}
/// From one picture to the next.
const NEXT: f32 = at::W + at::BESIDE;

impl View {
    pub fn new(names: Vec<String>, ask: Sender<Wish>) -> View {
        let still = Motion::at(0.0);
        View {
            fonts: Typography::load(),
            bodies: Bodies::default(),
            ask,
            does: Vec::new(),
            page: Page::Live,
            names,
            at: 0,
            developing: 0,
            views: HashMap::new(),
            tiles: HashMap::new(),
            asked: HashSet::new(),
            more: None,
            when: HashMap::new(),
            today: String::new(),
            live: Vec::new(),
            fresh: false,
            soft: Vec::new(),
            veil: Motion::at(1.0),
            blind: BLIND,
            front: false,
            turned: still,
            dark: false,
            zoom: Motion::at(1.0),
            mark: None,
            tray: tray(),
            timer: 0,
            thirds: false,
            thirds_in: still,
            count: None,
            counts: still,
            ticks: 0,
            taking: false,
            shut: still,
            fly: Vec::new(),
            look: still,
            roll: still,
            scroll: Scroller::new(at::H, 0.0),
            slide: still,
            pull: [still; 2],
            near: Near { size: Motion::at(1.0), at: (0.5, 0.5) },
            gone: None,
            said: None,
            touch: Touch::default(),
            finger: None,
            pinch: Pinch::new(),
            pinched: None,
            taps: None,
            dirty: true,
        }
    }

    // ---------- what the camera and the disk say ----------
    /// The camera is to be on: the live picture is seen, or about to be.
    pub fn wants_camera(&self) -> bool {
        !self.dark && (self.page == Page::Live || matches!(self.finger, Some(Finger { grip: Grip::Pull, .. })))
    }
    /// A live picture is in `live`; it is the front camera's or not.
    pub fn sees(&mut self, front: bool) {
        if front != self.front {
            return;
        }
        self.fresh = true;
        if self.blind > 0 {
            self.blind -= 1;
        }
        if self.blind == 0 && self.veil.target != 0.0 {
            self.veil.aim(0.0);
        }
    }
    /// The camera is off, or another one is turned on: what it saw last stands there out of focus.
    pub fn loses(&mut self) {
        if self.live.len() == LIVE.0 * LIVE.1 && self.blind == 0 {
            self.soft = soften(&self.live);
        }
        self.blind = BLIND;
        self.veil.aim(1.0);
        self.dirty = true;
    }
    /// It did not start.
    pub fn went_dark(&mut self) {
        self.loses();
        (self.dark, self.taking, self.count, self.mark) = (true, false, None, None);
        self.counts.set(0.0);
    }
    /// The frame is taken, and will be kept under this name: what the live picture shows goes into its corner. That picture.
    pub fn held(&mut self, name: String) -> Arc<Vec<u32>> {
        self.taking = false;
        let px = if self.live.len() == LIVE.0 * LIVE.1 { self.live.clone() } else { vec![at::BLACK; LIVE.0 * LIVE.1] };
        let kept = Arc::new(px.clone());
        let picture = Rc::new(Shown::new(px, LIVE.0));
        self.names.insert(0, name.clone());
        self.at = if self.page == Page::Live { 0 } else { self.at + 1 };
        if let Some(g) = &mut self.gone {
            g.i += 1;
        }
        self.tiles.insert(name.clone(), Some(picture.clone()));
        self.views.insert(name, picture.clone());
        self.keeps_near();
        if self.page == Page::Live {
            self.fly.push(Fly { picture, way: comes() });
        }
        self.dirty = true;
        kept
    }
    /// The frame could not be had.
    pub fn missed(&mut self) {
        (self.taking, self.dirty) = (false, true);
        self.developing = self.developing.saturating_sub(1);
        self.says("No picture");
    }
    /// The picture is developed and stored, or it is not.
    pub fn kept(&mut self, name: &str, stored: Result<(), String>) {
        self.developing = self.developing.saturating_sub(1);
        match stored {
            // (what is shown is asked for anew, and changes where it stands)
            Ok(()) => {
                let _ = self.ask.send(Wish::Tile(name.into()));
                let _ = self.ask.send(Wish::View(name.into()));
            }
            Err(why) => self.says(&why),
        }
        self.dirty = true;
    }
    pub fn developing(&self) -> usize {
        self.developing
    }
    pub fn tile(&mut self, name: String, px: Option<Pixels>) {
        self.asked.remove(&(0, name.clone()));
        if self.tiles.len() > TILES {
            let first = (self.scroll.offset() / (at::TILE + TILE_GAP)) as usize * ACROSS;
            let near: HashSet<&String> = self.names.iter().take(1).chain(self.names.iter().skip(first.saturating_sub(ACROSS * 4)).take(ACROSS * 14)).collect();
            self.tiles.retain(|n, _| near.contains(n));
        }
        self.tiles.insert(name, px.map(|p| Rc::new(Shown::new(p.px, p.width))));
        self.dirty = true;
    }
    pub fn view(&mut self, name: String, px: Option<Pixels>, when: String) {
        self.asked.remove(&(1, name.clone()));
        self.when.insert(name.clone(), when);
        if let Some(p) = px {
            self.views.insert(name, Rc::new(Shown::new(p.px, p.width)));
            self.keeps_near();
        }
        self.dirty = true;
    }
    pub fn more(&mut self, name: String, all: bool, px: Option<Pixels>) {
        self.asked.remove(&(2 + all as u8, name.clone()));
        if self.near.size.target > 1.0 && self.names.get(self.at) == Some(&name) {
            self.more = px.map(|p| (name, Rc::new(Shown::new(p.px, p.width)), all));
            self.dirty = true;
        }
    }
    /// Only the pictures about the one that is shown are kept as large as the glass.
    fn keeps_near(&mut self) {
        if self.views.len() > READY + 2 {
            let from = self.at.saturating_sub(READY / 2);
            let near: HashSet<&String> = self.names.iter().skip(from).take(READY).chain(self.names.first()).collect();
            self.views.retain(|n, _| near.contains(n));
        }
    }
    /// Ask for what is about to be seen, once.
    pub fn wishes(&mut self, i: usize, large: bool) {
        let Some(name) = self.names.get(i) else { return };
        let here = if large { self.views.contains_key(name) && self.when.contains_key(name) } else { self.tiles.contains_key(name) };
        if !here && self.asked.insert((large as u8, name.clone())) {
            let _ = self.ask.send(if large { Wish::View(name.clone()) } else { Wish::Tile(name.clone()) });
        }
    }
    pub fn leave(&mut self) {
        self.let_go();
        (self.count, self.taking) = (None, false);
        self.counts.set(0.0);
        self.touch.rest();
        self.forgets();
        self.loses();
        self.veil.set(1.0);
    }
    /// In front again: the files may have changed.
    pub fn arrive(&mut self, names: Vec<String>) {
        if self.developing == 0 && names != self.names {
            self.names = names;
            self.at = 0;
            if self.page != Page::Live && self.names.is_empty() {
                self.back_to_live();
            }
        }
        (self.dark, self.dirty) = (false, true);
    }
    /// Give back what can be read again.
    pub fn shed(&mut self) {
        self.more = None;
        let at = self.names.get(self.at).cloned();
        self.views.retain(|n, _| Some(n) == at.as_ref());
        self.tiles.clear();
        self.dirty = true;
    }
    pub fn says(&mut self, what: &str) {
        self.said = Some((what.into(), frame::time()));
        self.dirty = true;
    }
    pub fn said(&self) -> Option<&str> {
        self.said.as_ref().map(|s| s.0.as_str())
    }

    // ---------- a finger ----------
    fn hit(&self, x: f32, y: f32) -> Option<Key> {
        let about = |cx: f32, cy: f32, w: f32, h: f32| (x - cx).abs() <= w && (y - cy).abs() <= h;
        if about(at::LEFT, at::ROW_Y, 40.0, 44.0) {
            return (self.page != Page::All).then_some(Key::Left);
        }
        if about(at::RIGHT, at::ROW_Y, 40.0, 44.0) {
            return (self.page != Page::All).then_some(Key::Right);
        }
        // (from under the line down to the foot, as far as the two keys: nobody has to look for it)
        if about(at::W / 2.0, at::ROW_Y + 14.0, at::MEANT, 74.0) && y > at::GAP_Y + 24.0 {
            return Some(Key::Shutter);
        }
        match self.page {
            Page::Live => {
                if self.tray.far() > 0.5 && about(at::W / 2.0, at::GAP_Y, at::TRAY.0 / 2.0, 26.0) {
                    return Some(if x < at::W / 2.0 { Key::Timer } else { Key::Thirds });
                }
                if about(at::W / 2.0, at::GAP_Y, 80.0, 24.0) {
                    return Some(Key::Line);
                }
                about(at::W / 2.0, at::NEAR_Y, 34.0, 26.0).then_some(Key::Near)
            }
            Page::Photo => None,
            Page::All => {
                let (dx, dy, step) = (x - 8.0, y - at::TOP + self.scroll.offset(), at::TILE + TILE_GAP);
                if dx < 0.0 || dx >= ACROSS as f32 * step || dy < 0.0 || y > at::ROW_Y - at::RING - 14.0 {
                    return None;
                }
                let i = (dy / step) as usize * ACROSS + (dx / step) as usize;
                (i < self.names.len()).then_some(Key::Tile(i))
            }
        }
    }
    pub fn down(&mut self, x: f32, y: f32, stamp: u64, now: Instant) {
        let caught = self.page == Page::All && self.scroll.down(y, stamp, now);
        let key = if caught { None } else { self.hit(x, y) };
        let mut trail = Tracker::default();
        trail.start(stamp, x, y);
        let grip = match (self.page, key) {
            (_, Some(Key::Shutter)) => Grip::Key(key),
            (Page::Live, Some(Key::Near)) => Grip::Zoom(self.zoom.value),
            (_, Some(Key::Left | Key::Right | Key::Timer | Key::Thirds)) => Grip::Key(key),
            (Page::Live, Some(Key::Line)) => Grip::Tray(self.tray.far()),
            (Page::Live, _) => Grip::Picture,
            (Page::Photo, _) => Grip::Photo,
            (Page::All, _) => Grip::All,
        };
        if key == Some(Key::Shutter) {
            self.press(now);
        } else if let Some(k) = key.filter(|k| *k != Key::Line) {
            self.touch.down(k);
            // (what this touch will open is read while the finger is still on it)
            match k {
                Key::Tile(i) => self.wishes(i, true),
                Key::Left if self.page == Page::Live => self.wishes(0, true),
                _ => {}
            }
        }
        self.finger = Some(Finger { grip, begun: (x, y), from: (x, y), last: (x, y), trail, down: now });
        self.dirty = true;
    }
    pub fn moved(&mut self, x: f32, y: f32, stamp: u64) {
        let Some(mut f) = self.finger.take() else { return };
        f.trail.add(stamp, x, y);
        let (dx, dy) = (x - f.from.0, y - f.from.1);
        let (sx, sy) = (x - f.last.0, y - f.last.1);
        let past = dx.hypot(dy) > gesture::SLOP;
        let across = dx.abs() > dy.abs();
        f.last = (x, y);
        self.dirty = true;
        match f.grip {
            Grip::Key(Some(k)) if k != Key::Shutter => {
                if self.hit(x, y) == Some(k) { self.touch.back() } else { self.touch.leave() }
            }
            Grip::Picture if past => {
                f.from = (x, y);
                f.grip = match &self.mark {
                    _ if across => Grip::Key(None),
                    Some(m) => Grip::Light(m.light),
                    None => Grip::Tray(self.tray.far()),
                };
            }
            Grip::Light(from) => {
                // Up is lighter, a stop is 48 points.
                let light = (from as f32 - dy / 6.0).round().clamp(-16.0, 16.0) as i32;
                if let Some(m) = self.mark.as_mut().filter(|m| m.light != light) {
                    if light == 0 || light.abs() == 16 {
                        fp::feel::haptic("tick");
                    }
                    (m.light, m.since) = (light, frame::time());
                    m.line.aim(1.0);
                    self.does.push(Do::Lighter(light));
                }
            }
            Grip::Tray(from) if past => self.tray.put((from - dy / 70.0).clamp(0.0, 1.0)),
            Grip::Zoom(from) if past => {
                self.touch.leave();
                self.nears(from * (dx / 110.0).exp());
            }
            Grip::Photo if past => {
                f.from = (x, y);
                // (from the first one, and from the glass's edge, to the right is back)
                let back = dx > 0.0 && (self.at == 0 || f.begun.0 < fp::back::edge());
                f.grip = if self.near.size.target > 1.0 {
                    Grip::Shift
                } else if back || !across && dy > 0.0 {
                    Grip::Pull
                } else if across {
                    self.slide.set(self.slide.value);
                    Grip::Slide
                } else {
                    Grip::Key(None)
                };
            }
            Grip::Slide => {
                let ends = self.slide.value > 0.0 && self.at == 0 || self.slide.value < 0.0 && self.at + 1 >= self.names.len();
                self.slide.set(self.slide.value + sx * if ends { 0.35 } else { 1.0 });
            }
            Grip::Pull => {
                self.pull[0].set(dx);
                self.pull[1].set(if dy > 0.0 { dy } else { rubberband(dy, 160.0) });
            }
            Grip::Shift => self.shift(sx, sy),
            Grip::All => {
                if past && across && dx > 0.0 && !self.scroll.moving() {
                    self.scroll.cancel(frame::time());
                    self.touch.leave();
                    f.from = (x, y);
                    f.grip = Grip::Back;
                } else {
                    self.scroll.moved(y, stamp);
                    if past {
                        self.touch.leave();
                    }
                }
            }
            Grip::Back => self.roll.set((1.0 - dx / 260.0).clamp(0.0, 1.0)),
            _ => {}
        }
        self.finger = Some(f);
    }
    pub fn up(&mut self, stamp: u64, now: Instant) {
        let Some(f) = self.finger.take() else { return };
        self.dirty = true;
        if self.page == Page::All {
            self.scroll.up(stamp, now);
        }
        let (dx, dy) = (f.last.0 - f.from.0, f.last.1 - f.from.1);
        // (one that rested before it lifted throws nothing)
        let rested = f.trail.last().is_none_or(|t| stamp.saturating_sub(t) > 60_000);
        let (vx, vy) = if rested { (0.0, 0.0) } else { f.trail.velocity() };
        let still = dx.hypot(dy) <= gesture::SLOP;
        let held = self.touch.held().copied();
        self.touch.up();
        match f.grip {
            Grip::Key(Some(Key::Shutter)) => self.shut.aim(0.0),
            Grip::Key(Some(k)) if held == Some(k) => self.touched(k, now),
            Grip::Picture => self.marks(f.last, now),
            Grip::Tray(_) if still => self.tray_goes(self.tray.goes()),
            Grip::Tray(from) => self.tray_goes(if vy.abs() > 160.0 { vy < 0.0 } else { self.tray.far() > if from > 0.5 { 0.7 } else { 0.3 } }),
            Grip::Zoom(_) if still => {
                fp::feel::haptic("tick");
                self.zoom.aim(if self.zoom.target > 1.05 { 1.0 } else { 2.0 });
            }
            Grip::Photo => self.taps_photo(f.last, now, f.down),
            Grip::Slide => {
                let far = self.slide.value + vx * 0.18;
                let step = if far < -NEXT / 2.0 && self.at + 1 < self.names.len() { 1i32 } else if far > NEXT / 2.0 && self.at > 0 { -1 } else { 0 };
                self.steps(step, vx);
            }
            Grip::Pull => {
                let aside = self.at == 0 || f.begun.0 < fp::back::edge();
                let goes = |way: f32, speed: f32| way > LETS_GO.0 && speed > -200.0 || speed > LETS_GO.1 && way > 8.0;
                if goes(dy, vy) || aside && goes(dx, vx) { self.back_to_live() } else { self.pull.iter_mut().for_each(|p| p.aim(0.0)) }
            }
            Grip::Back => self.goes_one(dx > LETS_GO.0 && vx > -200.0 || vx > LETS_GO.1),
            Grip::All => {
                if let Some(k @ Key::Tile(_)) = held {
                    self.touched(k, now);
                }
            }
            _ => {}
        }
    }
    /// Whatever a finger was on lets go of it (another finger came, or the page is left).
    fn let_go(&mut self) {
        let Some(f) = self.finger.take() else { return };
        self.touch.up();
        self.shut.aim(0.0);
        match f.grip {
            Grip::Tray(_) => self.tray_goes(self.tray.far() > 0.5),
            Grip::Slide => self.steps(0, 0.0),
            Grip::Pull => self.pull.iter_mut().for_each(|p| p.aim(0.0)),
            Grip::Back => self.goes_one(false),
            Grip::All => self.scroll.cancel(frame::time()),
            _ => {}
        }
        self.dirty = true;
    }
    /// Each of several fingers (`violet::enable_multitouch`), in device pixels.
    pub fn fingers(&mut self, kind: u16, id: u16, x: f32, y: f32) {
        match self.pinch.touch(kind, id, x / fp::SCALE, y / fp::SCALE) {
            Some(PinchEvent::Start { cx, cy, span }) if cy < at::FOOT + 40.0 && self.page != Page::All => {
                self.let_go();
                let now = if self.page == Page::Live { self.zoom.value } else { self.near.size.value };
                self.pinched = Some((now, span.max(24.0)));
                if self.page == Page::Photo {
                    self.slide.set(0.0);
                    if now <= 1.0 {
                        self.near.at = self.under(cx, cy);
                    }
                }
            }
            Some(PinchEvent::Move { dx, dy, span, .. }) => {
                let Some((from, apart)) = self.pinched else { return };
                let to = from * span / apart;
                if self.page == Page::Live {
                    self.nears(to);
                } else {
                    // (smaller than it is it gives, and lets go into all of them)
                    self.near.size.set(if to < 1.0 { 1.0 - rubberband(1.0 - to, 0.9) } else if to > 6.0 { 6.0 + rubberband(to - 6.0, 2.0) } else { to });
                    self.shift(dx, dy);
                    self.reads_more();
                }
                self.dirty = true;
            }
            Some(PinchEvent::End { .. }) if self.pinched.take().is_some() => {
                if self.page == Page::Photo {
                    let size = self.near.size.value;
                    self.near.size.aim(size.clamp(1.0, 6.0));
                    if size < 0.88 { self.opens_all() } else { self.reads_more() }
                }
                self.dirty = true;
            }
            _ => {}
        }
    }
    /// A key of the volume.
    pub fn volume(&mut self, now: Instant) {
        self.press(now);
        self.shut.aim(0.0);
        self.dirty = true;
    }

    // ---------- what they do ----------
    /// The shutter goes down: in this very picture, however short the touch is.
    fn press(&mut self, now: Instant) {
        self.shut.set(1.0);
        if self.page != Page::Live {
            fp::feel::haptic("tick");
            return self.back_to_live();
        }
        if self.count.take().is_some() {
            fp::feel::haptic("tick");
            return self.counts.aim(0.0);
        }
        if self.timer > 0 && !self.dark {
            fp::feel::haptic("tick");
            self.count = Some(now + Duration::from_secs(self.timer as u64));
            return self.counts.aim(1.0);
        }
        self.shoots();
    }
    fn shoots(&mut self) {
        if self.dark {
            (self.dark, self.dirty) = (false, true);
            return;
        }
        if self.taking || self.developing >= WAITING || self.blind > 0 {
            return;
        }
        fp::feel::haptic("press");
        self.taking = true;
        self.developing += 1;
        self.does.push(Do::Shoot(self.zoom.value));
    }
    fn touched(&mut self, key: Key, now: Instant) {
        match key {
            Key::Left if self.page == Page::Live => {
                if !self.names.is_empty() {
                    self.at = 0;
                    self.opens_photo();
                }
            }
            Key::Left => self.opens_all(),
            Key::Right if self.page == Page::Live => {
                if !self.taking && !self.dark && self.count.is_none() {
                    fp::feel::haptic("tick");
                    self.loses();
                    self.front = !self.front;
                    self.turned.aim(self.turned.target + 0.5);
                    self.zoom.set(1.0);
                    self.mark = None;
                    self.does.push(Do::Round);
                }
            }
            Key::Right => match &self.gone {
                Some(g) if !g.back => self.brings_back(),
                _ => self.throws(now),
            },
            Key::Timer => {
                fp::feel::haptic("tick");
                self.timer = match self.timer {
                    0 => 3,
                    3 => 10,
                    _ => 0,
                };
            }
            Key::Thirds => {
                fp::feel::haptic("tick");
                self.thirds = !self.thirds;
                self.thirds_in.aim(self.thirds as u8 as f32);
            }
            Key::Tile(i) => {
                self.at = i;
                self.keeps_near();
                self.goes_one(true);
            }
            _ => {}
        }
    }
    fn tray_goes(&mut self, open: bool) {
        if open { self.tray.opens() } else { self.tray.closes() }
    }
    /// A touch in the live picture: that place is wanted sharp and light.
    fn marks(&mut self, (x, y): (f32, f32), now: Instant) {
        if self.dark {
            (self.dark, self.dirty) = (false, true);
            return;
        }
        if self.tray.far() > 0.5 {
            return self.tray_goes(false);
        }
        if self.blind > 0 || !(at::TOP..at::FOOT).contains(&y) {
            return;
        }
        self.mark = Some(Mark { at: (x.clamp(4.0, at::W - 4.0), y), seen: comes(), sharp: false, light: 0, line: Motion::at(0.0), since: now });
        self.does.push(Do::Look(x / at::W, (y - at::TOP) / at::HIGH));
    }
    /// What the camera says of the place that was touched: 0 it looks, 1 sharp, 2 the picture is another one.
    pub fn looks(&mut self, state: u32) {
        let Some(m) = self.mark.as_mut() else { return };
        if state == 1 && !m.sharp {
            (m.sharp, m.since, self.dirty) = (true, frame::time(), true);
            fp::feel::haptic("tick");
        }
        if state == 2 && frame::time().saturating_duration_since(m.since) > Duration::from_millis(400) {
            m.seen.aim(0.0);
            self.dirty = true;
        }
    }
    /// The live picture so many times nearer, by a hand: that feels where it is once, twice and four times.
    fn nears(&mut self, to: f32) {
        let (was, to) = (self.zoom.value, to.clamp(1.0, at::NEAREST));
        if [1.0f32, 2.0, at::NEAREST].iter().any(|stop| (was - stop) * (to - stop) < 0.0 || to == *stop && was != *stop) {
            fp::feel::haptic("tick");
        }
        self.zoom.set(to);
        self.dirty = true;
    }

    // ---------- a picture ----------
    pub fn opens_photo(&mut self) {
        self.page = Page::Photo;
        (self.mark, self.more) = (None, None);
        self.tray.closes();
        self.roll.set(0.0);
        self.slide.set(0.0);
        self.pull = [Motion::at(0.0); 2];
        self.near.size.set(1.0);
        self.look.aim(1.0);
        self.fly.clear();
        self.loses();
        self.wishes(self.at, true);
    }
    pub fn back_to_live(&mut self) {
        self.forgets();
        self.page = Page::Live;
        self.near.size.aim(1.0);
        self.slide.aim(0.0);
        self.look.aim(0.0);
    }
    fn opens_all(&mut self) {
        self.forgets();
        self.page = Page::All;
        // It goes to its tile, and that is seen.
        let (step, high) = (at::TILE + TILE_GAP, at::roll_height(self.names.len()));
        self.scroll.resize(at::H, high - at::H);
        self.scroll.set(((self.at / ACROSS) as f32 * step - 2.0 * step).clamp(0.0, (high - at::H).max(0.0)));
        self.roll.aim(1.0);
    }
    /// From all of them into the one, or it stays with all.
    fn goes_one(&mut self, one: bool) {
        self.page = if one { Page::Photo } else { Page::All };
        self.near.size.set(1.0);
        self.slide.set(0.0);
        self.roll.aim(1.0 - one as u8 as f32);
    }
    /// On to another picture (0: this one stays), with the speed of the hand.
    fn steps(&mut self, step: i32, speed: f32) {
        if step != 0 {
            fp::feel::haptic("tick");
            self.at = (self.at as i32 + step) as usize;
            // (where it stands now, seen from the other one)
            self.slide.set(self.slide.value + step as f32 * NEXT);
            self.more = None;
            self.keeps_near();
        }
        self.slide.to(0.0, speed);
    }
    /// Which place of the picture lies under a point of the glass, 0..1.
    fn under(&self, x: f32, y: f32) -> (f32, f32) {
        let [l, t, w, h] = self.stands().at.map(|v| v / fp::SCALE);
        (((x - l) / w).clamp(0.0, 1.0), ((y - t) / h).clamp(0.0, 1.0))
    }
    /// Where the picture that is shown stands at rest.
    pub fn stands(&self) -> Place {
        self.names.get(self.at).and_then(|n| self.views.get(n)).map_or(at::picture(), |s| at::whole(s.size()))
    }
    fn shift(&mut self, dx: f32, dy: f32) {
        let [_, _, w, h] = self.stands().at.map(|v| v / fp::SCALE);
        let size = self.near.size.value.max(1.0);
        let hold = |v: f32| v.clamp(0.5 / size, 1.0 - 0.5 / size);
        self.near.at = (hold(self.near.at.0 - dx / (w * size)), hold(self.near.at.1 - dy / (h * size)));
    }
    /// Touched twice it comes nearer, about that place, or stands as a whole again.
    fn taps_photo(&mut self, to: (f32, f32), now: Instant, down: Instant) {
        if now - down > Duration::from_millis(350) {
            return;
        }
        let twice = self.taps.take().is_some_and(|(t, p)| now - t < Duration::from_millis(320) && (p.0 - to.0).hypot(p.1 - to.1) < 40.0);
        if !twice {
            self.taps = Some((now, to));
        } else if self.near.size.target > 1.0 {
            self.near.size.aim(1.0);
        } else {
            self.near.at = self.under(to.0, to.1);
            self.near.size.aim(2.5);
            self.reads_more();
        }
    }
    /// Larger than the glass it is read anew, as large as it is looked at.
    fn reads_more(&mut self) {
        let size = self.near.size.target.max(self.near.size.value);
        let Some(name) = self.names.get(self.at).cloned().filter(|_| size > 1.2) else { return };
        let all = size > 2.4 && self.pinched.is_none();
        let here = self.more.as_ref().is_some_and(|m| m.0 == name && (m.2 || !all));
        if !here && !self.asked.iter().any(|a| a.1 == name && (a.0 == 3 || a.0 == 2 && !all)) {
            self.asked.insert((2 + all as u8, name.clone()));
            let _ = self.ask.send(Wish::More(name, all));
        }
    }
    fn throws(&mut self, now: Instant) {
        let Some(name) = self.names.get(self.at).cloned() else { return };
        self.forgets();
        if let Err(e) = album::throw(&album::folder(), &name) {
            println!("camera: not thrown away: {e}");
            return self.says("It could not be deleted");
        }
        fp::feel::haptic("press");
        self.gone = Some(Gone { i: self.at, picture: self.views.get(&name).cloned(), from: self.stands(), way: comes(), until: Some(now + STAYS), back: false, name });
        self.names.remove(self.at);
        self.near.size.set(1.0);
        self.more = None;
        // The next one comes from where it was: the older from the right, and where there is none the newer from the left.
        if self.at < self.names.len() {
            self.slide.set(NEXT);
        } else {
            self.at = self.at.saturating_sub(1);
            self.slide.set(-NEXT);
        }
        self.slide.aim(0.0);
    }
    fn brings_back(&mut self) {
        let Some(g) = self.gone.as_mut() else { return };
        fp::feel::haptic("press");
        album::bring_back(&album::folder(), &g.name);
        let i = g.i.min(self.names.len());
        // What stands there makes room to the side it came from.
        let to_the_right = self.at >= i;
        self.names.insert(i, g.name.clone());
        if let Some(p) = &g.picture {
            self.views.insert(g.name.clone(), p.clone());
        }
        (g.back, g.until) = (true, None);
        g.way.aim(0.0);
        self.at = i;
        self.slide.set(if to_the_right { -NEXT } else { NEXT });
        self.slide.aim(0.0);
    }
    /// What was thrown away is gone for good.
    pub fn forgets(&mut self) {
        if let Some(g) = self.gone.take_if(|g| !g.back) {
            album::forget(&album::folder(), &g.name);
        }
    }

    // ---------- time ----------
    pub fn turned(&self) -> f32 {
        self.turned.value
    }
    /// Everything goes on to `now`; whether anything did.
    pub fn step(&mut self, now: Instant) -> bool {
        let mut moves = false;
        let mut go = |m: &mut Motion, by, fine: f32| {
            if m.moving() {
                m.advance(now, by, fine);
                moves = true;
            }
        };
        go(&mut self.veil, &at::VEIL, 0.004);
        go(&mut self.turned, &at::ROUND, 0.001);
        go(&mut self.zoom, &at::ZOOM, 0.002);
        go(&mut self.thirds_in, &at::SEEN, 0.004);
        go(&mut self.counts, &at::SEEN, 0.004);
        go(&mut self.shut, &at::SEEN, 0.004);
        go(&mut self.look, &at::BODY, 0.0006);
        go(&mut self.roll, &at::BODY, 0.0006);
        go(&mut self.near.size, &at::ZOOM, 0.001);
        go(&mut self.slide, &at::SLIDE, 0.05);
        self.pull.iter_mut().for_each(|p| go(p, &at::SLIDE, 0.05));
        self.fly.iter_mut().for_each(|f| go(&mut f.way, &at::BODY, 0.0006));
        if let Some(m) = &mut self.mark {
            go(&mut m.seen, &at::SEEN, 0.004);
            go(&mut m.line, &at::SEEN, 0.004);
        }
        if let Some(g) = &mut self.gone {
            go(&mut g.way, &at::BODY, 0.0006);
        }
        self.fly.retain(|f| f.way.moving());
        if self.page == Page::Live && !self.look.moving() {
            self.roll.set(0.0);
            self.pull = [Motion::at(0.0); 2];
        }
        if self.near.size.target <= 1.0 && !self.near.size.moving() && self.pinched.is_none() {
            self.more = None;
        }
        if self.tray.moving() && !matches!(self.finger, Some(Finger { grip: Grip::Tray(_), .. })) {
            moves |= self.tray.step(1.0 / 60.0);
        }
        if self.page == Page::All {
            self.scroll.resize(at::H, at::roll_height(self.names.len()) - at::H);
            moves |= self.scroll.step(now);
        }
        moves |= self.touch.step(now);

        // The mark goes a while after it was sharp, or where nothing gets sharp.
        let light = matches!(self.finger, Some(Finger { grip: Grip::Light(_), .. }));
        if let Some(m) = self.mark.as_mut().filter(|_| !light) {
            if m.seen.target > 0.0 && now.saturating_duration_since(m.since) > if m.sharp { MARKED } else { LOOKS_FOR } {
                m.seen.aim(0.0);
            }
        }
        if self.mark.as_ref().is_some_and(|m| m.seen.target == 0.0 && !m.seen.moving()) {
            (self.mark, moves) = (None, true);
        }
        if self.said.as_ref().is_some_and(|s| now.saturating_duration_since(s.1) > SAID) {
            (self.said, moves) = (None, true);
        }
        if self.gone.as_ref().is_some_and(|g| g.back && !g.way.moving()) {
            (self.gone, moves) = (None, true);
        }
        if self.gone.as_ref().is_some_and(|g| g.until.is_some_and(|t| now >= t)) {
            self.forgets();
            moves = true;
            if self.names.is_empty() && self.page != Page::Live {
                self.back_to_live();
            }
        }
        if let Some(end) = self.count {
            let left = self.left(now).unwrap_or(0);
            if self.ticks != left && self.ticks != 0 && left != 0 {
                fp::feel::haptic("tick");
                moves = true;
            }
            self.ticks = left;
            if now >= end {
                (self.count, moves) = (None, true);
                self.counts.aim(0.0);
                self.shut.set(1.0);
                self.shut.aim(0.0);
                self.shoots();
            }
        }
        moves
    }
    /// Seconds until the picture is taken.
    pub fn left(&self, now: Instant) -> Option<i32> {
        self.count.map(|end| end.saturating_duration_since(now).as_secs_f32().ceil() as i32)
    }
    /// Another picture is due without anybody doing anything.
    pub fn moving(&self) -> bool {
        self.dirty || self.on_its_way() || self.touch.alive().next().is_some()
    }
    /// Something ends by itself: it is looked at again after a while.
    pub fn waits(&self) -> bool {
        self.count.is_some() || self.mark.is_some() || self.said.is_some() || self.gone.is_some()
    }
    /// Something is on its way: nothing is decoded meanwhile.
    pub fn on_its_way(&self) -> bool {
        [&self.veil, &self.turned, &self.zoom, &self.look, &self.roll, &self.near.size, &self.slide, &self.pull[0], &self.pull[1], &self.shut, &self.thirds_in, &self.counts]
            .iter()
            .any(|m| m.moving())
            || !self.fly.is_empty()
            || self.tray.moving() && !matches!(self.finger, Some(Finger { grip: Grip::Tray(_), .. }))
            || self.page == Page::All && self.scroll.moving()
            || self.gone.as_ref().is_some_and(|g| g.way.moving())
            || self.mark.as_ref().is_some_and(|m| m.seen.moving() || m.line.moving())
    }
    /// A finger moves something.
    pub fn has_finger(&self) -> bool {
        self.pinched.is_some() || self.finger.as_ref().is_some_and(|f| matches!(f.grip, Grip::Slide | Grip::Pull | Grip::Shift | Grip::Back | Grip::Tray(_)))
    }
    /// How much of the live picture is seen behind what lies over it.
    pub fn shows_live(&self) -> f32 {
        let pulled = (self.pull[1].value.max(0.0).hypot(self.pull[0].value) / 300.0).clamp(0.0, 1.0);
        1.0 - (self.look.value * (1.0 - 0.6 * pulled)).clamp(0.0, 1.0)
    }
}

/// A live picture out of focus, and a little darker: as light as it was, and no shape in it.
pub fn soften(px: &[u32]) -> Vec<u32> {
    let mut small = stretch::halved(px, LIVE);
    for _ in 0..2 {
        small = stretch::halved(&small.0, small.1);
    }
    stretch::blurred(&mut small.0, small.1, 4);
    small.0.iter_mut().for_each(|p| *p = 0xff00_0000 | (*p & 0xff00ff) * 200 >> 8 & 0xff00ff | (*p & 0xff00) * 200 >> 8 & 0xff00);
    let mut out = vec![at::BLACK; LIVE.0 * LIVE.1];
    let (w, h) = small.1;
    violet::photo::Lay::default().lay(&small.0, small.1, [0.0, 0.0, w as f32, h as f32], [0, 0, LIVE.0 as i32, LIVE.1 as i32], 0..LIVE.1 as i32, |y, row| {
        out[y as usize * LIVE.0..][..LIVE.0].copy_from_slice(row);
    });
    out
}

#[cfg(test)]
mod tests;
