//! Developing in a process of its own. The threads of an application share one core
//! with its screen, but its other processes have the phone's other fast cores
//! (runtime/open/cores.rs `family`): so this program starts itself once more, as a
//! helper that reads raw frames from a pipe and writes pictures to another. Without
//! one, or if it fails, a picture is developed here, only more slowly.
use std::io::{self, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use violet::camera::Still;
use violet::photo::{self, Raw, Shot};

/// The argument that makes this program the helper.
pub const HELPER: &str = "develop";
const JOB: u32 = 0x4b52_4456; // "VDRK"
const JOB_WORDS: usize = 13;

pub struct Picture {
    pub jpeg: Vec<u8>,
    /// The same as large as the glass.
    pub view: Vec<u8>,
    pub kelvin: f32,
    /// The helper made it.
    pub helped: bool,
}

#[derive(Default)]
pub struct Darkroom(Option<Helper>);
struct Helper {
    child: Child,
    jobs: ChildStdin,
    pictures: BufReader<ChildStdout>,
}
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Darkroom {
    pub const fn new() -> Darkroom {
        Darkroom(None)
    }
    /// Start the helper, before this program has grown.
    pub fn open(&mut self) {
        if self.0.is_none() {
            match helper() {
                Ok(h) => self.0 = Some(h),
                Err(e) => println!("camera: developing here, no helper: {e}"),
            }
        }
    }
    /// `zoom`: how much of the frame is wanted.
    pub fn develop(&mut self, still: &Still, zoom: f32, turn: u8, when: &str) -> Result<Picture, String> {
        self.open();
        if let Some(h) = &mut self.0 {
            let made = ask(&mut h.jobs, still, zoom, turn, when).and_then(|_| answer(&mut h.pictures));
            match made {
                Ok((jpeg, view, kelvin)) if !jpeg.is_empty() => return Ok(Picture { jpeg, view, kelvin, helped: true }),
                Ok(_) => return Err("the frame is not whole".into()),
                Err(e) => {
                    println!("camera: the helper failed: {e}");
                    self.0 = None;
                }
            }
        }
        let raw = still.raw().ok_or("the frame is not whole")?;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4);
        let photo = photo::take(&raw, &shot(still, zoom), turn, when, threads);
        Ok(Picture { jpeg: photo.jpeg, view: photo.view, kelvin: photo.white.kelvin, helped: false })
    }
}
fn helper() -> io::Result<Helper> {
    let me = std::env::current_exe().or_else(|e| std::env::args().next().map(Into::into).ok_or(e))?;
    let mut child = Command::new(me).arg(HELPER).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (jobs, pictures) = (child.stdin.take(), child.stdout.take());
    let (Some(jobs), Some(pictures)) = (jobs, pictures) else { return Err(io::Error::other("no pipes")) };
    Ok(Helper { child, jobs, pictures: BufReader::with_capacity(1 << 16, pictures) })
}
fn shot(s: &Still, zoom: f32) -> Shot {
    Shot { sensor: s.info.sensor, exposure_us: s.exposure_us, gain: s.gain, front: s.front, zoom }
}

/// One job: its words, the time as text, the pixels.
fn ask(to: &mut impl Write, s: &Still, zoom: f32, turn: u8, when: &str) -> io::Result<()> {
    let i = &s.info;
    let words: [u32; JOB_WORDS] =
        [JOB, i.width, i.height, i.stride, i.format, i.sensor, s.exposure_us, s.gain, s.front as u32, turn as u32, when.len() as u32, s.data.len() as u32, zoom.to_bits()];
    to.write_all(&words.map(u32::to_le_bytes).concat())?;
    to.write_all(when.as_bytes())?;
    to.write_all(&s.data)?;
    to.flush()
}
/// Its answer: how long the picture is (0: the frame was not whole) and its view, the light's temperature, the two.
fn answer(from: &mut impl Read) -> io::Result<(Vec<u8>, Vec<u8>, f32)> {
    let mut head = [0u8; 12];
    from.read_exact(&mut head)?;
    let word = |i: usize| u32::from_le_bytes(head[4 * i..4 * i + 4].try_into().unwrap());
    if word(0) > 64 << 20 || word(1) > 16 << 20 {
        return Err(io::Error::other("not a picture"));
    }
    let (mut jpeg, mut view) = (vec![0u8; word(0) as usize], vec![0u8; word(1) as usize]);
    from.read_exact(&mut jpeg)?;
    from.read_exact(&mut view)?;
    Ok((jpeg, view, f32::from_bits(word(2))))
}

/// The helper: jobs from `from` until it ends, pictures to `to`.
pub fn work(mut from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut head = [0u8; JOB_WORDS * 4];
    loop {
        match from.read_exact(&mut head) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            other => other?,
        }
        let w: [u32; JOB_WORDS] = std::array::from_fn(|i| u32::from_le_bytes(head[4 * i..4 * i + 4].try_into().unwrap()));
        let [job, width, height, stride, format, sensor, exposure_us, gain, front, turn, when, bytes, zoom] = w;
        if job != JOB || when > 64 || bytes > 128 << 20 {
            return Err(io::Error::other("not a job"));
        }
        let mut text = vec![0u8; when as usize];
        from.read_exact(&mut text)?;
        let mut data = vec![0u8; bytes as usize];
        from.read_exact(&mut data)?;
        let photo = Raw::new(width, height, stride, format, &data)
            .map(|raw| photo::take(&raw, &Shot { sensor, exposure_us, gain, front: front != 0, zoom: f32::from_bits(zoom) }, turn as u8, &String::from_utf8_lossy(&text), 1));
        let (jpeg, view, kelvin) = photo.map_or((Vec::new(), Vec::new(), 0.0), |p| (p.jpeg, p.view, p.white.kelvin));
        to.write_all(&[jpeg.len() as u32, view.len() as u32, kelvin.to_bits()].map(u32::to_le_bytes).concat())?;
        to.write_all(&jpeg)?;
        to.write_all(&view)?;
        to.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use violet::camera::Info;

    fn still(height: u32) -> Still {
        let (w, h) = (320u32, 240u32);
        let info = Info { width: w, height, stride: w, format: 1, sensor: 0x38ee, ..Default::default() };
        let data = (0..w * h).map(|i| (30 + i % 97) as u8).collect();
        Still { info, exposure_us: 10_000, gain: 512, front: false, data }
    }

    #[test]
    fn the_helper_makes_the_picture_this_program_would() {
        let mut jobs = Vec::new();
        let when = "2026:12:24 21:39:05";
        // A good frame, one shorter than it says, and another good one: each is answered.
        for s in [still(240), still(4000), still(240)] {
            ask(&mut jobs, &s, 1.0, 1, when).unwrap();
        }
        let mut pictures = Vec::new();
        work(&jobs[..], &mut pictures).unwrap();
        let mut from = &pictures[..];
        let s = still(240);
        let here = photo::take(&s.raw().unwrap(), &shot(&s, 1.0), 1, when, 2);
        let first = answer(&mut from).unwrap();
        assert!(first.0 == here.jpeg && first.1 == here.view && first.2 == here.white.kelvin);
        assert!(answer(&mut from).unwrap().0.is_empty());
        assert!(answer(&mut from).unwrap().0 == here.jpeg);
        assert!(from.is_empty());
    }

    #[test]
    fn words_that_are_no_job_end_the_helper() {
        assert!(work(&[7u8; 200][..], Vec::new()).is_err());
        assert!(work(&[][..], Vec::new()).is_ok());
        let mut cut = Vec::new();
        ask(&mut cut, &still(240), 2.0, 0, "").unwrap();
        assert!(work(&cut[..5000], Vec::new()).is_err() || cut.len() < 5000);
    }
}
