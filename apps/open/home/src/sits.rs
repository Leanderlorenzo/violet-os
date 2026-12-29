//! Room at Home's foot for Violet, who stands there as the phone comes (look.rs `violet_stands`; 594 and 1066 of the canvas). The phone's top edge draws her there, over
//! Home, as a drop with her ring in it, and has the finger that comes down on her (apps/open/topedge/src/thumb.rs). (With `below` nothing sits there, and Home needs no room for it: a finger from the glass's lower edge pulls her up. When that may be
//! is said in the same way.) What is at the foot of Home only Home knows: a search, the trash while tiles are
//! moved, the first run's key. So it says when there is room, and she goes into the glass when there is none.
use violet::faceplate as fp;

/// Whether somebody has her there: at the thumb, or in a button they have chosen.
pub fn there() -> bool {
    fp::look().settings.violet_stands()
}
/// So much more room is under the last tiles then: at the end they stand over her (the drop is 48 high and 14 over the foot; 28 are there anyway, and 8 between them).
pub fn room() -> f32 {
    if there() { 42.0 } else { 0.0 }
}

/// What the edge has been told.
#[derive(Default)]
pub struct Sits(Option<bool>);
impl Sits {
    /// Once for every change. (Also as long as nobody has her: whoever installs her sees her as soon as they are Home.)
    pub fn says(&mut self, free: bool) {
        if self.0.replace(free) != Some(free) {
            crate::beside::says(move || _ = violet::sys(if free { "top foot 1" } else { "top foot 0" }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// She stands there as the phone comes, and Home has room for her under its last tiles; where nothing of her sits there is none, but for whoever has chosen what her button is.
    #[test]
    fn there_is_room_for_her_wherever_she_stands() {
        let _look = fp::look::hold_worn();
        let wears = |all: &[(&str, &str)]| { fp::look::wear(fp::look::settings_from(&[fp::look::PHONE_BASE, all].concat())); room() };
        for (all, room) in [(vec![], 42.0), (vec![("violet", "thumb")], 42.0), (vec![("button", "round")], 42.0), (vec![("violet", "below")], 0.0), (vec![("agentKey", "capsule")], 0.0), (vec![("violet", "below"), ("button", "lit")], 42.0)] {
            assert_eq!(wears(&all), room, "{all:?}");
        }
        fp::look::wear(fp::look::Settings::default());
        assert_eq!(super::room(), 0.0, "nor in the look the phone had before Studio");
    }

    #[test]
    fn it_is_said_once_for_every_change() {
        let mut s = Sits::default();
        let mut said = 0;
        for free in [true, true, false, false, false, true] {
            said += usize::from(s.0 != Some(free));
            s.says(free);
            assert_eq!(s.0, Some(free));
        }
        assert_eq!(said, 3);
    }
}
