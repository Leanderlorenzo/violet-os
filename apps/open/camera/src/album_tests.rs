use super::*;
use violet::photo::{self, Raw, Shot};

thread_local! {
    /// The folder of the pictures in this test, in place of the phone's.
    pub static HERE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn photo(turn: u8, when: &str) -> Vec<u8> {
    // Bright at the sensor's left, dark at its right.
    let (w, h) = (640usize, 480usize);
    let data: Vec<u8> = (0..w * h).map(|i| 16 + (120 - 100 * (i % w) / w) as u8).collect();
    let raw = Raw::new(w as u32, h as u32, w as u32, 1, &data).unwrap();
    photo::take(&raw, &Shot { sensor: 0x38ee, exposure_us: 16_666, gain: 512, front: false, zoom: 1.0 }, turn, when, 2).jpeg
}
fn place(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-camera-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_picture_is_kept_and_says_how_it_was_taken() {
    let dir = place("kept");
    assert!(list(&dir).is_empty());
    let jpeg = photo(1, "2026:12:24 21:39:05");
    let mut soon = vec![];
    for when in ["2026:12:24 21:39:05", "2026:12:24 21:39:05", "2026:12:25 08:00:00"] {
        // (each has its name before it has its file)
        soon.push(name(&dir, when, &soon));
    }
    let [first, second, later] = [0, 1, 2].map(|i| soon[i].clone());
    for n in &soon {
        keep(&dir, n, &jpeg).unwrap();
    }
    assert_eq!(first, "IMG_20261224_213905.jpg");
    assert_eq!(list(&dir), [later.clone(), second, first.clone()], "newest first, none written over");
    assert_eq!(name(&dir, "2026:12:24 21:39:05", &[]), "IMG_20261224_213905_0002.jpg");
    assert_eq!(fs::read(dir.join(&first)).unwrap(), jpeg);
    let f = facts(&dir.join(&first));
    assert_eq!((f.width, f.height, f.turn, f.when.as_str(), f.exposure_us, f.iso), (640, 480, 1, "2026:12:24 21:39:05", 16_666, 200));
    // Its thumbnail, turned a quarter to the right: what was at the left is at the top.
    let t = decode(&f.thumb[..], 0, f.turn).unwrap();
    assert!(t.width < t.height);
    assert!(t.px[t.width / 2] & 0xff > t.px[(t.height - 1) * t.width + t.width / 2] & 0xff);
    throw(&dir, &later).unwrap();
    assert_eq!(list(&dir).len(), 2);
    bring_back(&dir, &later);
    assert_eq!(list(&dir)[0], later);
    throw(&dir, &later).unwrap();
    forget(&dir, &later);
    bring_back(&dir, &later);
    assert_eq!(list(&dir).len(), 2, "gone for good");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_picture_is_kept_however_the_application_ends() {
    let dir = place("safe");
    let (seen, picture, view) = (photo(0, "2026:12:29 08:00:00"), photo(1, "2026:12:29 08:00:00"), photo(1, ""));
    let n = name(&dir, "2026:12:29 08:00:00", &[]);
    // It is taken, and the application ends before it is developed, in the middle of writing.
    keep(&views(&dir), &n, &seen).unwrap();
    assert_eq!(list(&dir), [n.clone()], "it is a picture already");
    fs::write(dir.join(format!("{PART}{n}")), &picture[..1000]).unwrap();
    assert_eq!(settle(&dir), 1);
    assert_eq!(fs::read(dir.join(&n)).unwrap(), seen, "as it was seen");
    assert!(!dir.join(format!("{PART}{n}")).exists());
    assert_eq!(settle(&dir), 0);
    // Developed as it should be, both are.
    developed(&dir, &n, &picture, &view).unwrap();
    assert_eq!((fs::read(dir.join(&n)).unwrap(), fs::read(views(&dir).join(&n)).unwrap()), (picture.clone(), view.clone()));
    // Thrown away while it is still being developed: it stays away, comes back whole, or is not wanted any more.
    let m = name(&dir, "2026:12:29 09:00:00", &[]);
    keep(&views(&dir), &m, &seen).unwrap();
    throw(&dir, &m).unwrap();
    developed(&dir, &m, &picture, &view).unwrap();
    assert_eq!(list(&dir), [n.clone()]);
    bring_back(&dir, &m);
    assert_eq!(fs::read(dir.join(&m)).unwrap(), picture);
    throw(&dir, &m).unwrap();
    forget(&dir, &m);
    developed(&dir, &m, &picture, &view).unwrap();
    assert_eq!(list(&dir), [n.clone()]);
    // What was thrown away when the application ended is gone.
    throw(&dir, &n).unwrap();
    settle(&dir);
    bring_back(&dir, &n);
    assert!(list(&dir).is_empty());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_whole_picture_and_a_smaller_one_are_the_same_picture() {
    let jpeg = photo(3, "");
    let (whole, small) = (decode(&jpeg[..], 0, 3).unwrap(), decode(&jpeg[..], 160, 3).unwrap());
    assert_eq!((whole.width, whole.height, small.width, small.height), (480, 640, 120, 160));
    for (x, y) in [(10, 10), (100, 150), (60, 80)] {
        let (a, b) = (whole.px[y * 4 * 480 + x * 4] >> 8 & 0xff, small.px[y * 120 + x] >> 8 & 0xff);
        assert!(a.abs_diff(b) <= 4, "{a} and {b}");
    }
}

#[test]
fn a_file_cut_short_or_scrambled_is_no_picture_and_no_panic() {
    let jpeg = photo(1, "2026:12:24 21:39:05");
    for n in (0..700).step_by(7).chain([jpeg.len() / 2]) {
        let _ = exif(&jpeg[..n]);
        let _ = decode(&jpeg[..n], 0, 1);
    }
    let mut seed = 3u32;
    for _ in 0..2000 {
        let mut head = jpeg[..1200].to_vec();
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let n = head.len() as u32;
            head[(seed >> 8) as usize % n as usize] = seed as u8;
        }
        let _ = exif(&head);
    }
}
