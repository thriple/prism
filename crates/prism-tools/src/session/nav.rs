//! Preferences > Mouse and Navigation (brief 68 part 4): which button
//! orbits, pans and zooms, how fast, and what a two-finger scroll does.
//! The defaults are DECISIONS #4.

use prism_math::DVec2;
use prism_view::Camera;
use serde::{Deserialize, Serialize};

use super::{Button, Drag, Session};

/// A mouse button, with the key held, that moves the view while dragged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavButton {
    #[default]
    None,
    Middle,
    ShiftMiddle,
    CtrlMiddle,
    Right,
    ShiftRight,
    CtrlRight,
}

impl NavButton {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Middle,
        Self::ShiftMiddle,
        Self::CtrlMiddle,
        Self::Right,
        Self::ShiftRight,
        Self::CtrlRight,
    ];

    /// Its name; `mac` calls Ctrl Cmd, as the shortcuts do.
    pub fn name(self, mac: bool) -> &'static str {
        match self {
            Self::None => "None",
            Self::Middle => "Middle drag",
            Self::ShiftMiddle => "Shift + middle drag",
            Self::CtrlMiddle if mac => "Cmd + middle drag",
            Self::CtrlMiddle => "Ctrl + middle drag",
            Self::Right => "Right drag",
            Self::ShiftRight => "Shift + right drag",
            Self::CtrlRight if mac => "Cmd + right drag",
            Self::CtrlRight => "Ctrl + right drag",
        }
    }

    fn of(button: Button, shift: bool, ctrl: bool) -> Self {
        match (button, shift, ctrl) {
            (Button::Middle, true, _) => Self::ShiftMiddle,
            (Button::Middle, _, true) => Self::CtrlMiddle,
            (Button::Middle, ..) => Self::Middle,
            (Button::Right, true, _) => Self::ShiftRight,
            (Button::Right, _, true) => Self::CtrlRight,
            (Button::Right, ..) => Self::Right,
            (Button::Left, ..) => Self::None,
        }
    }
}

/// What a drag or a scroll does to the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavMove {
    Orbit,
    #[default]
    Pan,
    Zoom,
}

impl NavMove {
    pub const ALL: [Self; 3] = [Self::Orbit, Self::Pan, Self::Zoom];
    pub const NAMES: [&'static str; 3] = ["Orbit", "Pan", "Zoom"];
}

/// The navigation settings, for every document.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nav {
    pub orbit: NavButton,
    pub pan: NavButton,
    pub zoom: NavButton,
    /// Rolling the wheel away from you zooms out.
    pub invert_wheel: bool,
    /// Times the usual speed.
    pub zoom_speed: f64,
    pub orbit_speed: f64,
    /// A two-finger scroll on a trackpad.
    pub scroll: NavMove,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            orbit: NavButton::Middle,
            pan: NavButton::ShiftMiddle,
            zoom: NavButton::None,
            invert_wheel: false,
            zoom_speed: 1.0,
            orbit_speed: 1.0,
            scroll: NavMove::Pan,
        }
    }
}

impl Nav {
    /// Give `mv` the button `b`. If another move has it, the two swap, so a
    /// button never does two things.
    pub fn bind(&mut self, mv: NavMove, b: NavButton) {
        let old = *self.slot(mv);
        for other in NavMove::ALL {
            if other != mv && b != NavButton::None && *self.slot(other) == b {
                *self.slot(other) = old;
            }
        }
        *self.slot(mv) = b;
    }

    fn slot(&mut self, mv: NavMove) -> &mut NavButton {
        match mv {
            NavMove::Orbit => &mut self.orbit,
            NavMove::Pan => &mut self.pan,
            NavMove::Zoom => &mut self.zoom,
        }
    }

    pub fn button(&self, mv: NavMove) -> NavButton {
        let mut n = *self;
        *n.slot(mv)
    }

    /// What a press starts. A key that is bound to nothing with the button
    /// is ignored (Ctrl + middle orbits, by default).
    fn drag(&self, button: Button, shift: bool, ctrl: bool) -> Option<NavMove> {
        let on = |b: NavButton| {
            NavMove::ALL
                .into_iter()
                .find(|m| b != NavButton::None && self.button(*m) == b)
        };
        on(NavButton::of(button, shift, ctrl)).or_else(|| on(NavButton::of(button, false, false)))
    }
}

/// A right press that moves less than this many pixels is a click.
const CLICK_PX: f64 = 4.0;
/// A trackpad's scroll, in points, for one notch of zoom.
const SCROLL_PER_NOTCH: f64 = 40.0;
/// Scrolls this close together (seconds) turn about the same point.
const SCROLL_GAP: f64 = 0.25;

/// A right press that may still be a click: where, and the view it had.
#[derive(Clone, Copy, Debug)]
pub(super) struct RightPress {
    at: DVec2,
    camera: Camera,
    moved: bool,
}

impl Session {
    /// Start the view move bound to this press. False if there is none.
    pub(super) fn nav_press(&mut self, button: Button, s: DVec2, shift: bool, ctrl: bool) -> bool {
        let Some(mv) = self.nav.drag(button, shift, ctrl) else {
            return false;
        };
        self.settle();
        let q = self.surface(&self.view(), s);
        if button == Button::Middle && self.middle_clicks.press(self.time, s) == 2 {
            self.camera = self.camera.recentre(q);
            self.dirty = true;
            self.drag = None;
            return true;
        }
        if button == Button::Right {
            self.right_press = Some(RightPress {
                at: s,
                camera: self.camera,
                moved: false,
            });
        }
        self.drag = Some(match mv {
            NavMove::Orbit => Drag::Orbit { pivot: q },
            NavMove::Pan => Drag::Pan { grab: q },
            NavMove::Zoom => Drag::Zoom { toward: q },
        });
        true
    }

    /// Note how far a right press has been dragged.
    pub(super) fn nav_moved(&mut self, s: DVec2) {
        if let Some(r) = &mut self.right_press {
            r.moved |= s.distance(r.at) >= CLICK_PX;
        }
    }

    /// The right button let go: where it clicked, if it did not drag. The
    /// little the view moved is taken back.
    pub(super) fn nav_right_click(&mut self) -> Option<DVec2> {
        let r = self.right_press.take()?;
        self.drag = None;
        if r.moved {
            return None;
        }
        self.camera = r.camera;
        self.dirty = true;
        Some(r.at)
    }

    /// Wheel notches as the settings have them.
    pub(super) fn nav_notches(&self, notches: f64) -> f64 {
        let way = if self.nav.invert_wheel { -1.0 } else { 1.0 };
        notches * way * self.nav.zoom_speed
    }

    /// A two-finger scroll of `d` points at `s`.
    pub(super) fn nav_scroll(&mut self, s: DVec2, d: DVec2) {
        self.settle();
        let view = self.view();
        // Orbit about one point for the whole gesture.
        let q = match self.scroll_at {
            Some((t, q)) if self.time - t < SCROLL_GAP && self.nav.scroll == NavMove::Orbit => q,
            _ => self.surface(&view, s),
        };
        self.scroll_at = Some((self.time, q));
        self.camera = match self.nav.scroll {
            NavMove::Pan => self.camera.pan(&view, q, d),
            NavMove::Orbit => {
                let d = d * self.nav.orbit_speed;
                self.camera.orbit_drag(q, d.x, d.y)
            }
            NavMove::Zoom => self.camera.wheel_lens(
                q,
                d.y / SCROLL_PER_NOTCH * self.nav.zoom_speed,
                self.min_distance(),
                self.lens,
            ),
        };
        self.dirty = true;
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_does_one_thing() {
        let mut n = Nav::default();
        n.bind(NavMove::Pan, NavButton::Middle);
        assert_eq!(
            (n.pan, n.orbit),
            (NavButton::Middle, NavButton::ShiftMiddle)
        );
        n.bind(NavMove::Zoom, NavButton::Right);
        assert_eq!(n.zoom, NavButton::Right);
        n.bind(NavMove::Zoom, NavButton::None);
        n.bind(NavMove::Orbit, NavButton::None);
        assert_eq!((n.zoom, n.orbit), (NavButton::None, NavButton::None));
    }

    #[test]
    fn an_unbound_key_with_a_bound_button_is_ignored() {
        let n = Nav::default();
        let drag = |b, s, c| n.drag(b, s, c);
        assert_eq!(drag(Button::Middle, false, false), Some(NavMove::Orbit));
        assert_eq!(drag(Button::Middle, true, false), Some(NavMove::Pan));
        assert_eq!(drag(Button::Middle, false, true), Some(NavMove::Orbit));
        assert_eq!(drag(Button::Right, false, false), None);
    }
}
