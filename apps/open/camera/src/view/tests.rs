//! What a finger, a key and the camera do to the page: no picture is looked at here (that is `crate::tests::sheets`), only what follows from what.
use super::*;
use crate::place::ROW_Y;
use crate::tests::{scene, Glass};

const NAMES: [&str; 8] = ["IMG_9.jpg", "IMG_8.jpg", "IMG_7.jpg", "IMG_6.jpg", "IMG_5.jpg", "IMG_4.jpg", "IMG_3.jpg", "IMG_2.jpg"];
const SHUTTER: (f32, f32) = (at::W / 2.0, ROW_Y);
fn glass() -> (std::sync::MutexGuard<'static, ()>, Glass) {
    let worn = fp::look::hold_worn();
    (worn, Glass::new(&NAMES).sees(scene(true, LIVE.0, LIVE.1)))
}
/// In front of the last picture, at rest.
fn at_a_photo() -> (std::sync::MutexGuard<'static, ()>, Glass) {
    let (worn, mut g) = glass();
    g.tap(at::LEFT, ROW_Y);
    g.runs(60);
    assert_eq!((g.view.page, g.view.at, g.view.look.value), (Page::Photo, 0, 1.0));
    (worn, g)
}
fn shots(g: &Glass) -> usize {
    g.view.does.iter().filter(|d| matches!(d, Do::Shoot(_))).count()
}

#[test]
fn the_shutter_takes_as_the_finger_comes_down_and_once() {
    let (_worn, mut g) = glass();
    g.down(SHUTTER.0, SHUTTER.1);
    assert_eq!((shots(&g), g.view.shut.value), (1, 1.0), "in the picture of the touch");
    g.runs(30);
    g.up();
    // (its frame is not there yet: another touch takes nothing)
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!(shots(&g), 1);
    g.held("IMG_A.jpg");
    assert_eq!((g.view.names[0].as_str(), g.view.names.len(), g.view.fly.len()), ("IMG_A.jpg", 9, 1));
    g.runs(60);
    assert!(g.view.fly.is_empty() && g.view.page == Page::Live);
}

#[test]
fn it_is_found_without_looking() {
    let (_worn, mut g) = glass();
    for (x, y) in [(SHUTTER.0 - 76.0, ROW_Y), (SHUTTER.0 + 80.0, ROW_Y + 60.0), (SHUTTER.0, ROW_Y + 80.0), (SHUTTER.0, ROW_Y - 50.0)] {
        g.tap(x, y);
        g.held("IMG_A.jpg");
    }
    assert_eq!(g.view.names.len(), 12);
}

#[test]
fn no_more_than_four_pictures_wait_for_their_development() {
    let (_worn, mut g) = glass();
    for i in 0..WAITING {
        g.tap(SHUTTER.0, SHUTTER.1);
        g.held(&format!("IMG_A{i}.jpg"));
    }
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!((shots(&g), g.view.developing()), (0, WAITING));
    g.view.kept("IMG_A0.jpg", Ok(()));
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!(shots(&g), 1);
}

#[test]
fn a_frame_that_cannot_be_had_leaves_the_shutter_free() {
    let (_worn, mut g) = glass();
    g.tap(SHUTTER.0, SHUTTER.1);
    g.view.missed();
    assert_eq!((g.view.said(), g.view.developing(), g.view.names.len()), (Some("No picture"), 0, NAMES.len()));
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!(shots(&g), 2);
}

#[test]
fn a_camera_that_was_just_turned_on_takes_nothing_until_it_knows_the_light() {
    let _worn = fp::look::hold_worn();
    let mut g = Glass::new(&NAMES);
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!(shots(&g), 0);
    let mut g = g.sees(scene(true, LIVE.0, LIVE.1));
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!(shots(&g), 1);
}

#[test]
fn a_key_of_the_volume_is_the_shutter_too() {
    let (_worn, mut g) = glass();
    let at = g.at;
    g.view.volume(at);
    assert_eq!((shots(&g), g.view.shut.value, g.view.shut.target), (1, 1.0, 0.0));
}

#[test]
fn one_touch_shows_the_last_picture_and_the_shutter_is_the_way_back() {
    let (_worn, mut g) = at_a_photo();
    assert!(!g.view.wants_camera(), "it is not on while nobody sees it");
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!((g.view.page, shots(&g)), (Page::Live, 0), "it takes none on the way");
    assert!(g.view.wants_camera());
    g.runs(60);
    assert_eq!(g.view.look.value, 0.0);
}

#[test]
fn another_picture_than_the_last_leaves_the_last_one_in_the_corner() {
    let (_worn, mut g) = at_a_photo();
    g.swipes((300.0, 300.0), (120.0, 300.0), 10);
    g.runs(60);
    g.tap(SHUTTER.0, SHUTTER.1);
    // Nothing pops: once it is back, no picture differs much from the one before it in the corner's middle.
    let (x, y) = (fp::px(at::LEFT) as usize, fp::px(ROW_Y) as usize);
    let tone = |g: &Glass| g.cv.px[y * g.cv.w + x] >> 8 & 0xff;
    g.runs(14);
    let mut was = tone(&g);
    for _ in 0..60 {
        g.goes();
        let is = tone(&g);
        assert!(is.abs_diff(was) < 40, "from {was} to {is} in one picture, look {}", g.view.look.value);
        was = is;
    }
    assert_eq!(g.view.look.value, 0.0);
}

#[test]
fn with_no_picture_there_is_nothing_to_open() {
    let _worn = fp::look::hold_worn();
    let mut g = Glass::new(&[]).sees(scene(true, LIVE.0, LIVE.1));
    g.tap(at::LEFT, ROW_Y);
    assert_eq!(g.view.page, Page::Live);
}

#[test]
fn a_hand_goes_from_picture_to_picture_and_the_ends_give() {
    let (_worn, mut g) = at_a_photo();
    g.swipes((300.0, 300.0), (120.0, 300.0), 10);
    assert_eq!(g.view.at, 1);
    g.runs(60);
    assert_eq!(g.view.slide.value, 0.0);
    g.swipes((180.0, 300.0), (330.0, 300.0), 10);
    assert_eq!((g.view.at, g.view.page), (0, Page::Photo));
    g.runs(60);
    // The oldest one: nothing is behind it.
    for _ in 0..NAMES.len() + 2 {
        g.swipes((300.0, 300.0), (120.0, 300.0), 10);
        g.runs(60);
    }
    assert_eq!((g.view.at, g.view.slide.value), (NAMES.len() - 1, 0.0));
}

#[test]
fn a_short_pull_leaves_the_picture_and_a_long_one_puts_it_back_into_its_corner() {
    let (_worn, mut g) = at_a_photo();
    g.down(180.0, 200.0);
    for i in 1..=10 {
        g.goes();
        g.moves(180.0, 200.0 + 4.0 * i as f32);
    }
    assert!(g.view.wants_camera(), "the camera is on again before the finger lifts");
    g.runs(10); // (it rests)
    g.up();
    assert_eq!(g.view.page, Page::Photo);
    g.runs(60);
    assert_eq!(g.view.pull.map(|p| p.value), [0.0; 2]);
    g.swipes((180.0, 200.0), (180.0, 380.0), 12);
    assert_eq!(g.view.page, Page::Live);
}

#[test]
fn touched_twice_it_comes_nearer_and_then_a_hand_moves_it_instead_of_the_next_one() {
    let (_worn, mut g) = at_a_photo();
    let twice = |g: &mut Glass| {
        g.tap(120.0, 300.0);
        g.runs(4);
        g.tap(120.0, 300.0);
        g.runs(60);
    };
    twice(&mut g);
    assert_eq!(g.view.near.size.value, 2.5);
    let was = g.view.near.at;
    g.swipes((300.0, 300.0), (200.0, 300.0), 10);
    assert_eq!(g.view.at, 0);
    assert!(g.view.near.at.0 > was.0, "{:?} {:?}", g.view.near.at, was);
    twice(&mut g);
    assert_eq!(g.view.near.size.value, 1.0);
}

#[test]
fn from_all_of_them_a_touch_opens_that_one() {
    let (_worn, mut g) = at_a_photo();
    g.tap(at::LEFT, ROW_Y);
    g.runs(60);
    assert_eq!((g.view.page, g.view.roll.value), (Page::All, 1.0));
    // The second in the second line.
    g.tap(180.0, at::TOP + at::TILE + TILE_GAP + 40.0);
    assert_eq!((g.view.page, g.view.at), (Page::Photo, 4));
    g.runs(60);
    assert_eq!(g.view.roll.value, 0.0);
}

#[test]
fn a_touch_makes_a_place_sharp_and_a_pull_there_makes_it_lighter() {
    let (_worn, mut g) = glass();
    g.tap(90.0, at::TOP + at::HIGH / 4.0);
    assert_eq!(g.view.does.pop(), Some(Do::Look(0.25, 0.25)));
    g.runs(20);
    g.view.looks(1);
    assert!(g.view.mark.as_ref().is_some_and(|m| m.sharp));
    g.swipes((200.0, 300.0), (200.0, 252.0 - gesture::SLOP), 24);
    // (what a hand needs to be told from a touch is not counted)
    let light = g.view.mark.as_ref().map_or(0, |m| m.light);
    assert!((7..=9).contains(&light), "a stop is 48 points: {light}");
    assert_eq!(g.view.does.last(), Some(&Do::Lighter(light)));
    assert!(g.view.tray.far() < 0.01, "and what stands under the picture stays closed");
    g.runs(240);
    assert!(g.view.mark.is_none(), "it goes by itself");
}

#[test]
fn a_place_that_does_not_get_sharp_is_let_go_of() {
    let (_worn, mut g) = glass();
    g.tap(180.0, 300.0);
    g.runs(150);
    assert!(g.view.mark.is_some());
    g.runs(90);
    assert!(g.view.mark.is_none());
}

#[test]
fn a_pull_up_opens_what_stands_under_the_picture_and_a_touch_in_it_closes_that_only() {
    let (_worn, mut g) = glass();
    g.swipes((180.0, 400.0), (180.0, 300.0), 10);
    g.runs(60);
    assert!(g.view.tray.far() > 0.99);
    g.tap(120.0, at::GAP_Y);
    g.tap(240.0, at::GAP_Y);
    assert_eq!((g.view.timer, g.view.thirds), (3, true));
    g.view.does.clear();
    g.tap(180.0, 200.0);
    g.runs(60);
    assert!(g.view.tray.far() < 0.01 && g.view.does.is_empty() && g.view.mark.is_none());
}

#[test]
fn it_counts_and_takes_and_a_second_touch_ends_the_counting() {
    let (_worn, mut g) = glass();
    g.view.timer = 3;
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!((shots(&g), g.view.left(g.at)), (0, Some(3)));
    g.runs(60);
    g.tap(SHUTTER.0, SHUTTER.1);
    g.runs(200);
    assert_eq!((shots(&g), g.view.count), (0, None));
    g.tap(SHUTTER.0, SHUTTER.1);
    g.runs(175);
    assert_eq!(shots(&g), 0);
    g.runs(10);
    assert_eq!(shots(&g), 1);
}

#[test]
fn nearer_by_a_touch_and_by_a_hand_within_what_the_lens_can_do() {
    let (_worn, mut g) = glass();
    g.tap(180.0, at::NEAR_Y);
    g.runs(60);
    assert_eq!(g.view.zoom.value, 2.0);
    g.swipes((180.0, at::NEAR_Y), (355.0, at::NEAR_Y), 20);
    assert_eq!(g.view.zoom.value, at::NEAREST);
    g.tap(SHUTTER.0, SHUTTER.1);
    assert_eq!(g.view.does.last(), Some(&Do::Shoot(at::NEAREST)));
    g.held("IMG_A.jpg");
    g.tap(180.0, at::NEAR_Y);
    g.runs(60);
    assert_eq!(g.view.zoom.value, 1.0);
}

#[test]
fn the_other_camera_begins_as_a_whole_and_a_late_picture_of_the_first_is_not_shown() {
    let (_worn, mut g) = glass();
    g.tap(180.0, at::NEAR_Y);
    g.runs(60);
    g.tap(at::RIGHT, ROW_Y);
    assert_eq!((g.view.does.pop(), g.view.front, g.view.zoom.value), (Some(Do::Round), true, 1.0));
    assert!(!g.view.soft.is_empty(), "it stands there out of focus, never black");
    g.view.fresh = false;
    g.view.sees(false);
    assert!(!g.view.fresh);
}

#[test]
fn leaving_ends_the_counting_and_the_touch() {
    let (_worn, mut g) = glass();
    g.view.timer = 10;
    g.tap(SHUTTER.0, SHUTTER.1);
    g.down(100.0, 300.0);
    g.view.leave();
    assert_eq!((g.view.count, g.view.has_finger(), g.view.veil.value), (None, false, 1.0));
    g.runs(700);
    assert_eq!(shots(&g), 0);
}

#[test]
fn a_camera_that_did_not_start_is_asked_again_by_a_touch() {
    let (_worn, mut g) = glass();
    g.view.went_dark();
    assert!(!g.view.wants_camera());
    g.tap(SHUTTER.0, SHUTTER.1);
    assert!(g.view.wants_camera() && shots(&g) == 0);
}

/// A folder with these pictures in it, for this test alone.
struct Folder(std::path::PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("violet-camera-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(album::views(&dir)).unwrap();
        for n in NAMES {
            std::fs::write(dir.join(n), n).unwrap();
        }
        album::tests::HERE.set(Some(dir.clone()));
        Folder(dir)
    }
    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        album::tests::HERE.set(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn what_is_thrown_away_can_be_had_back_for_seven_seconds() {
    let folder = Folder::new("back");
    let (_worn, mut g) = at_a_photo();
    g.tap(at::RIGHT, ROW_Y);
    assert_eq!((g.view.names[0].as_str(), g.view.names.len(), folder.has(NAMES[0])), (NAMES[1], 7, false));
    g.runs(360);
    g.tap(at::RIGHT, ROW_Y);
    assert_eq!((g.view.names[0].as_str(), g.view.at, folder.has(NAMES[0])), (NAMES[0], 0, true));
    g.runs(60);
    assert!(g.view.gone.is_none());
    // Now for good.
    g.tap(at::RIGHT, ROW_Y);
    g.runs(430);
    assert!(g.view.gone.is_none() && !folder.has(NAMES[0]) && !folder.0.join("gone").join(NAMES[0]).exists());
}

#[test]
fn the_last_picture_that_goes_leads_back_to_the_camera() {
    let folder = Folder::new("last");
    let _worn = fp::look::hold_worn();
    let mut g = Glass::new(&NAMES[..1]).sees(scene(true, LIVE.0, LIVE.1));
    g.tap(at::LEFT, ROW_Y);
    g.runs(60);
    g.tap(at::RIGHT, ROW_Y);
    g.runs(60);
    assert_eq!((g.view.page, g.view.names.len()), (Page::Photo, 0), "it can still be had back");
    g.runs(400);
    assert_eq!((g.view.page, folder.has(NAMES[0])), (Page::Live, false));
}

#[test]
fn a_picture_that_cannot_be_thrown_away_stays_and_says_so() {
    let folder = Folder::new("stays");
    // (a file stands where the pictures go that were thrown away)
    std::fs::write(folder.0.join("gone"), "").unwrap();
    let (_worn, mut g) = at_a_photo();
    g.tap(at::RIGHT, ROW_Y);
    assert_eq!((g.view.names.len(), g.view.said()), (NAMES.len(), Some("It could not be deleted")));
    assert!(folder.has(NAMES[0]) && g.view.gone.is_none());
}
