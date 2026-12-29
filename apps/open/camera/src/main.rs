//! Camera: a live picture, a shutter, and the pictures kept on this phone. They are of the sensor's
//! full size (12.5 megapixels at the back of the Moto G Play 2024) and are developed here, from the raw frame (violet::photo).
//!
//! What it shows and what a finger does with it is view.rs; this is the loop, and the threads it hears from: the live
//! picture's, one for each picture that is being taken, and one that reads files.
mod album;
mod body;
mod darkroom;
mod draw;
mod place;
mod signs;
mod view;

use album::Pixels;
use place::LIVE;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use view::{Do, View, Wish};
use violet::photo::{self, Finder, Shot};
use violet::{camera, device, faceplate as fp, Screen};

/// What the page hears from its threads.
pub enum Heard {
    Touch(device::Event),
    /// A live picture is in `Feed::picture`; it is the front camera's.
    Frame(bool),
    /// What became of the place that was touched (`camera status`).
    Looks(u32),
    /// The camera did not start, or stopped.
    Dark(String),
    /// The frame of this picture is taken; what the glass showed then goes back.
    Held(String, Sender<Arc<Vec<u32>>>),
    Missed(String),
    /// The picture is developed and stored under this name, or why not.
    Kept(String, Result<(), String>),
    Tile(String, Option<Pixels>),
    /// And when it was taken.
    View(String, Option<Pixels>, String),
    More(String, bool, Option<Pixels>),
}

/// Quarter turns to the right that set a sensor's picture upright, the phone held upright
/// (the stock device tree's sensor-position-roll: 90 at the back, 270 at the front).
fn turn(front: bool) -> u8 {
    if front { 3 } else { 1 }
}

/// The live picture's thread and what it shares.
struct Feed {
    on: Arc<AtomicBool>,
    picture: Arc<Mutex<Vec<u32>>>,
    /// The page has not shown the last picture yet.
    waiting: Arc<AtomicBool>,
}
impl Feed {
    /// `zoom`: how near it is (the bits of an f32).
    fn start(tell: Sender<Heard>, zoom: Arc<AtomicU32>) -> Feed {
        let feed = Feed { on: Arc::new(AtomicBool::new(true)), picture: Arc::default(), waiting: Arc::default() };
        let (on, picture, waiting) = (feed.on.clone(), feed.picture.clone(), feed.waiting.clone());
        std::thread::spawn(move || {
            let begun = Instant::now();
            let mut camera = match camera::Camera::open() {
                Ok(c) => c,
                Err(e) => return drop(tell.send(Heard::Dark(e.to_string()))),
            };
            let mut finder = Finder::default();
            let mut spare = vec![0u32; LIVE.0 * LIVE.1];
            let (mut asked, mut shot, mut said) = (None::<Instant>, Shot::default(), None::<Duration>);
            let (mut frames, mut work) = (0u32, Duration::ZERO);
            while on.load(Ordering::Relaxed) {
                let frame = match camera.next() {
                    Ok(f) => f,
                    Err(e) => return drop(tell.send(Heard::Dark(e.to_string()))),
                };
                // A frame that changed while it was copied is not shown.
                if frame.info.state & camera::TORN != 0 || waiting.load(Ordering::Acquire) {
                    continue;
                }
                let other = shot.sensor != frame.info.sensor;
                if other || asked.is_none_or(|t| t.elapsed() > Duration::from_millis(120)) {
                    let (exposure_us, gain, front, looks) = camera::status();
                    if other {
                        // (what the light is one camera does not know of the other)
                        finder = Finder::default();
                    }
                    shot = Shot { sensor: frame.info.sensor, exposure_us: exposure_us.max(1), gain: gain.max(256), front, zoom: 1.0 };
                    asked = Some(Instant::now());
                    let _ = tell.send(Heard::Looks(looks));
                }
                let Some(raw) = frame.raw() else { continue };
                shot.zoom = f32::from_bits(zoom.load(Ordering::Relaxed));
                let t = Instant::now();
                finder.draw(&raw, &shot, turn(shot.front), &mut spare, LIVE.0, LIVE.1);
                (frames, work) = (frames + 1, work + t.elapsed());
                said.get_or_insert_with(|| begun.elapsed());
                std::mem::swap(&mut *picture.lock().unwrap(), &mut spare);
                spare.resize(LIVE.0 * LIVE.1, 0);
                waiting.store(true, Ordering::Release);
                if tell.send(Heard::Frame(shot.front)).is_err() {
                    return;
                }
            }
            // (what the handset's log is read for: how soon it saw, how even it ran, what a picture cost)
            println!(
                "camera: live {:.1} s, first after {:?}, {:.1} a second, {:.1} ms each",
                begun.elapsed().as_secs_f32(),
                said.unwrap_or_default(),
                frames as f32 / begun.elapsed().as_secs_f32().max(0.01),
                work.as_secs_f32() * 1000.0 / frames.max(1) as f32
            );
        });
        feed
    }
}
impl Drop for Feed {
    /// The camera goes off once the thread has seen this: at the next frame.
    fn drop(&mut self) {
        self.on.store(false, Ordering::Relaxed);
    }
}

/// One picture is developed at a time.
static DARKROOM: Mutex<darkroom::Darkroom> = Mutex::new(darkroom::Darkroom::new());

/// Take a picture, keep what was seen of it at once, develop it, and keep that.
fn shoot(tell: Sender<Heard>, name: String, when: String, zoom: f32) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let (held, sensor) = camera::held();
        let still = match camera::still() {
            Ok(s) => s,
            Err(e) => return drop(tell.send(Heard::Missed(e.to_string()))),
        };
        let taken = started.elapsed();
        let (give, seen) = channel();
        let _ = tell.send(Heard::Held(name.clone(), give));
        let kept = (|| {
            let folder = album::folder();
            let full = |e: std::io::Error| if e.raw_os_error() == Some(28) || e.raw_os_error() == Some(122) { "No room left".to_string() } else { format!("Not kept: {e}") };
            // (the front camera sees the other way round)
            let held = if still.front { (4 - held) % 4 } else { held };
            let shot = Shot { sensor: still.info.sensor, exposure_us: still.exposure_us, gain: still.gain, front: still.front, zoom };
            let px = seen.recv().map_err(|_| "Not kept".to_string())?;
            album::keep(&album::views(&folder), &name, &photo::quick(&px, LIVE.0, &shot, held, &when)).map_err(full)?;
            drop(px);
            let safe = started.elapsed();
            let picture = DARKROOM.lock().unwrap_or_else(|e| e.into_inner()).develop(&still, zoom, (turn(still.front) + held) % 4, &when)?;
            let made = started.elapsed();
            album::developed(&folder, &name, &picture.jpeg, &picture.view).map_err(full)?;
            println!(
                "camera: {name} {}x{} near {zoom:.1}, {} bytes, shutter {} us, gain {}/256, light {:.0} K, turned {held} ({}); taken in {taken:?}, safe after {safe:?}, developed after {made:?}{}, stored after {:?}",
                still.info.width,
                still.info.height,
                picture.jpeg.len(),
                still.exposure_us,
                still.gain,
                picture.kelvin,
                sensor.trim(),
                if picture.helped { "" } else { " here" },
                started.elapsed()
            );
            Ok::<(), String>(())
        })();
        let _ = tell.send(Heard::Kept(name, kept));
    });
}

/// Read pictures one after another, the newest wish first, and none while something moves on the glass: its core is the same.
fn library(tell: Sender<Heard>, busy: Arc<AtomicBool>) -> Sender<Wish> {
    let (ask, asked) = channel::<Wish>();
    std::thread::spawn(move || {
        let mut wishes: Vec<Wish> = Vec::new();
        loop {
            if wishes.is_empty() {
                let Ok(w) = asked.recv() else { return };
                wishes.push(w);
            }
            while busy.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(8));
            }
            wishes.extend(asked.try_iter());
            let Some(wish) = wishes.pop() else { continue };
            let folder = album::folder();
            // (its view; one of an older system has none, and is read itself)
            let file = |name: &str| Some(album::views(&folder).join(name)).filter(|p| p.exists()).unwrap_or_else(|| folder.join(name));
            let open = |path: &std::path::Path| std::fs::File::open(path).ok().map(|f| std::io::BufReader::with_capacity(1 << 18, f));
            let answer = match wish {
                Wish::Tile(name) => {
                    let f = album::facts(&file(&name));
                    let small = album::decode(&f.thumb[..], 0, f.turn);
                    Heard::Tile(name, small)
                }
                Wish::View(name) => {
                    let path = file(&name);
                    let f = album::facts(&path);
                    let px = open(&path).and_then(|r| album::decode(r, 960, f.turn));
                    Heard::View(name, px, f.when)
                }
                Wish::More(name, all) => {
                    let path = folder.join(&name);
                    let turn = album::facts(&path).turn;
                    let px = open(&path).and_then(|r| album::decode(r, if all { 0 } else { 1900 }, turn));
                    Heard::More(name, all, px)
                }
            };
            if tell.send(answer).is_err() {
                return;
            }
        }
    });
    ask
}

/// The local time as EXIF writes it.
fn now() -> String {
    let city = violet::sys("get time.city").parse::<usize>().unwrap_or(0).min(violet::CITIES.len() - 1);
    violet::time::local(violet::time::zone(city), violet::time::now_utc())
        .map(|t| format!("{:04}:{:02}:{:02} {:02}:{:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second))
        .unwrap_or_default()
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(darkroom::HELPER) {
        let _ = darkroom::work(std::io::stdin().lock(), std::io::stdout().lock());
        return;
    }
    let mut screen = Screen::open().expect("display");
    let input = violet::events().expect("input");
    let (tell, heard) = channel();
    let touches = tell.clone();
    std::thread::spawn(move || {
        for e in input {
            if touches.send(Heard::Touch(e)).is_err() {
                return;
            }
        }
    });
    let (busy, zoom) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(1.0f32.to_bits())));
    let ask = library(tell.clone(), busy.clone());
    let mut cv = screen.canvas();
    let mut view = View::new(album::list(&album::folder()), ask);
    (view.front, view.today) = (camera::status().2, now().get(..10).unwrap_or_default().into());
    let mut feed: Option<Feed> = None;
    let (mut front, mut fingers, mut awake) = (true, false, false);
    println!("camera: ready, {} pictures", view.names.len());
    // The helper that develops, and what an earlier start left, in the background: the live picture comes first.
    let begins = tell.clone();
    std::thread::spawn(move || {
        DARKROOM.lock().unwrap_or_else(|e| e.into_inner()).open();
        let saved = album::settle(&album::folder());
        if saved > 0 {
            println!("camera: {saved} pictures were not developed, and are kept as they were seen");
        }
        drop(begins);
    });
    loop {
        // The camera is on while the live picture is on the glass, and only then.
        let wanted = front && view.wants_camera();
        if wanted && feed.is_none() {
            fingers = fingers || violet::enable_multitouch();
            feed = Some(Feed::start(tell.clone(), zoom.clone()));
        } else if !wanted && feed.is_some() {
            feed = None;
        }
        if front {
            if let Some(area) = view.frame(&mut cv, violet::frame::time()) {
                screen.show(&cv, area);
            }
        }
        zoom.store(view.zoom.value.to_bits(), Ordering::Relaxed);
        busy.store(front && (view.on_its_way() || view.has_finger()), Ordering::Relaxed);
        for what in std::mem::take(&mut view.does) {
            match what {
                Do::Shoot(near) => {
                    let when = now();
                    let name = album::name(&album::folder(), &when, &view.names);
                    shoot(tell.clone(), name, when, near);
                }
                Do::Round => camera::flip(),
                Do::Look(x, y) => {
                    // (where that is in the frame as the sensor lies)
                    let z = view.zoom.value;
                    let (u, v) = (0.5 + (x - 0.5) / z, 0.5 + (y - 0.5) / z);
                    let u = if view.front { 1.0 - u } else { u };
                    let (sx, sy) = if turn(view.front) == 1 { (v, 1.0 - u) } else { (1.0 - v, u) };
                    camera::look(sx, sy);
                }
                Do::Lighter(eighths) => camera::lighter(eighths),
            }
        }
        // While a picture is being made the phone stays awake for it, whoever is in front.
        if awake != (view.developing() > 0) {
            awake = !awake;
            violet::sys(if awake { "wakelock 1" } else { "wakelock 0" });
        }
        let first = if front && view.moving() {
            match heard.recv_timeout(violet::frame::due()) {
                Err(RecvTimeoutError::Timeout) => continue,
                other => other.ok(),
            }
        } else if front && view.waits() {
            match heard.recv_timeout(Duration::from_millis(60)) {
                Err(RecvTimeoutError::Timeout) => continue,
                other => other.ok(),
            }
        } else {
            heard.recv().ok()
        };
        let Some(first) = first else { return };
        let mut next = Some(first);
        while let Some(h) = next {
            next = heard.try_recv().ok();
            match h {
                Heard::Frame(of_front) => {
                    if let Some(f) = &feed {
                        std::mem::swap(&mut view.live, &mut *f.picture.lock().unwrap());
                        view.sees(of_front);
                        f.waiting.store(false, Ordering::Release);
                    }
                }
                Heard::Looks(state) => view.looks(state),
                // Of a camera turned off since: nothing went wrong.
                Heard::Dark(_) if feed.is_none() => {}
                Heard::Dark(why) => {
                    println!("camera: {why}");
                    view.went_dark();
                    feed = None;
                }
                Heard::Held(name, give) => drop(give.send(view.held(name))),
                Heard::Missed(why) => {
                    println!("camera: no picture: {why}");
                    view.missed();
                }
                Heard::Kept(name, kept) => {
                    if let Err(why) = &kept {
                        println!("camera: {name}: {why}");
                    }
                    view.kept(&name, kept);
                }
                Heard::Tile(name, px) => view.tile(name, px),
                Heard::View(name, px, when) => view.view(name, px, when),
                Heard::More(name, all, px) => view.more(name, all, px),
                Heard::Touch(e) if e.kind == device::LIFECYCLE => {
                    if e.value == device::FOCUS_LOST {
                        front = false;
                        view.leave();
                    }
                    if e.focus_gained() {
                        front = true;
                        view.today = now().get(..10).unwrap_or_default().into();
                        view.arrive(album::list(&album::folder()));
                    }
                    if e.low_memory() {
                        view.shed();
                    }
                }
                Heard::Touch(_) if !front => {}
                Heard::Touch(e) => {
                    let (x, y, at) = (e.x as f32 / fp::SCALE, e.y as f32 / fp::SCALE, Instant::now());
                    let stamp = fp::scroll::stamp(e.t_us, at);
                    match e.kind {
                        device::TOUCH_DOWN => view.down(x, y, stamp, at),
                        device::TOUCH_MOVE => view.moved(x, y, stamp),
                        device::TOUCH_UP => view.up(stamp, at),
                        device::MT_DOWN | device::MT_MOVE | device::MT_UP => view.fingers(e.kind, e.code, e.x as f32, e.y as f32),
                        // (while the camera is on the volume's keys are the shutter: runtime/open/topedge.rs)
                        device::KEY_DOWN if e.code == 1 || e.code == 2 => view.volume(at),
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
