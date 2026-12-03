//! Prism's animation timeline (brief 60, DECISIONS #55): tracks of keys,
//! each track one value that changes over time, with smooth in-betweens.
//!
//! General on purpose ("we have to build the animation timeline sometime,
//! may as well be now"): the modeling timelapse is its first user, with
//! time measured in steps and tracks for the camera and the sun; other
//! things can have tracks later. Pure: a value at a time, nothing else.

use prism_math::DVec3;
use serde::{Deserialize, Serialize};

/// How a value moves from a key on to the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Ease {
    /// Evenly.
    Linear,
    /// Slow out of the key and into the next (the default).
    #[default]
    Smooth,
    /// Stays at this key's value until the next.
    Hold,
    /// Shaped by two handles (the graph editor), as a CSS cubic Bézier:
    /// the curve from (0, 0) to (1, 1) of how far along (y) at each part of
    /// the way (x), pulled toward `out` leaving this key and `inn` coming
    /// into the next. x is kept within 0 to 1 so time only goes forward; y
    /// may go past either end (an overshoot).
    Custom { out: (f64, f64), inn: (f64, f64) },
}

impl Ease {
    /// How far along (0 to 1) at `t` of the way from one key to the next.
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::Smooth => t * t * (3.0 - 2.0 * t),
            Ease::Hold => 0.0,
            Ease::Custom { out, inn } => bezier(out, inn, t),
        }
    }

    /// The handles that give this ease (Hold has none: it does not move).
    pub fn handles(self) -> Option<((f64, f64), (f64, f64))> {
        match self {
            Ease::Linear => Some(((1.0 / 3.0, 1.0 / 3.0), (2.0 / 3.0, 2.0 / 3.0))),
            // The same curve as Smooth's t²(3 - 2t).
            Ease::Smooth => Some(((1.0 / 3.0, 0.0), (2.0 / 3.0, 1.0))),
            Ease::Hold => None,
            Ease::Custom { out, inn } => Some((out, inn)),
        }
    }

    /// A custom ease from two handles, x kept within 0 to 1 and y within a
    /// reasonable overshoot.
    pub fn custom(out: (f64, f64), inn: (f64, f64)) -> Ease {
        let fix = |(x, y): (f64, f64)| {
            let x = if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.5
            };
            let y = if y.is_finite() {
                y.clamp(-2.0, 3.0)
            } else {
                0.5
            };
            (x, y)
        };
        Ease::Custom {
            out: fix(out),
            inn: fix(inn),
        }
    }
}

/// The cubic Bézier from (0, 0) through handles `a` and `b` to (1, 1): its
/// y where its x is `t` (x only grows, as the handles' x are within 0 to 1).
fn bezier(a: (f64, f64), b: (f64, f64), t: f64) -> f64 {
    let at = |p1: f64, p2: f64, s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s
    };
    // Bisection on x: x(s) is monotone for x handles within 0 to 1.
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if at(a.0, b.0, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(a.1, b.1, 0.5 * (lo + hi))
}

/// A value a track can carry: how it goes from `a` to `b`, with the keys
/// either side (`before`, `after`) for curves that pass smoothly through
/// their keys.
pub trait Animate: Clone {
    fn between(before: &Self, a: &Self, b: &Self, after: &Self, t: f64) -> Self;
}

impl Animate for f64 {
    fn between(_: &f64, a: &f64, b: &f64, _: &f64, t: f64) -> f64 {
        a + (b - a) * t
    }
}

/// A point that moves along a smooth curve through its keys (Catmull-Rom:
/// it passes through each key, heading from the one before to the one
/// after), so a camera path has no corners at its keys.
impl Animate for DVec3 {
    fn between(p0: &DVec3, p1: &DVec3, p2: &DVec3, p3: &DVec3, t: f64) -> DVec3 {
        let (t2, t3) = (t * t, t * t * t);
        0.5 * ((2.0 * *p1)
            + (*p2 - *p0) * t
            + (2.0 * *p0 - 5.0 * *p1 + 4.0 * *p2 - *p3) * t2
            + (3.0 * *p1 - *p0 - 3.0 * *p2 + *p3) * t3)
    }
}

/// A key: a value at a time, and how it moves on to the next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key<T> {
    pub at: f64,
    pub value: T,
    #[serde(default)]
    pub ease: Ease,
}

/// One value over time: its keys, in time order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track<T> {
    keys: Vec<Key<T>>,
}

impl<T> Default for Track<T> {
    fn default() -> Self {
        Track { keys: Vec::new() }
    }
}

impl<T: Animate> Track<T> {
    pub fn keys(&self) -> &[Key<T>] {
        &self.keys
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Put a key at `at` (replacing one already there).
    pub fn set(&mut self, at: f64, value: T, ease: Ease) {
        let key = Key { at, value, ease };
        match self.keys.binary_search_by(|k| k.at.total_cmp(&at)) {
            Ok(i) => self.keys[i] = key,
            Err(i) => self.keys.insert(i, key),
        }
    }

    /// Take away the key at `at`, if there is one. Returns whether there was.
    pub fn remove(&mut self, at: f64) -> bool {
        match self.keys.binary_search_by(|k| k.at.total_cmp(&at)) {
            Ok(i) => {
                self.keys.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// Move the key at `from` to `to` (keeping its value and ease).
    pub fn shift(&mut self, from: f64, to: f64) -> bool {
        let Ok(i) = self.keys.binary_search_by(|k| k.at.total_cmp(&from)) else {
            return false;
        };
        let k = self.keys.remove(i);
        self.set(to, k.value, k.ease);
        true
    }

    /// Change how the key at `at` moves on to the next. Returns whether
    /// there was a key there.
    pub fn set_ease(&mut self, at: f64, ease: Ease) -> bool {
        match self.keys.binary_search_by(|k| k.at.total_cmp(&at)) {
            Ok(i) => {
                self.keys[i].ease = ease;
                true
            }
            Err(_) => false,
        }
    }

    /// The value at time `at`: the first key's before it, the last's after
    /// it, and between two keys as the first key's ease says. None for a
    /// track with no keys.
    pub fn at(&self, at: f64) -> Option<T> {
        let first = self.keys.first()?;
        if at <= first.at || self.keys.len() == 1 {
            return Some(first.value.clone());
        }
        let last = self.keys.last()?;
        if at >= last.at {
            return Some(last.value.clone());
        }
        // The last key at or before `at`.
        let i = self.keys.partition_point(|k| k.at <= at) - 1;
        let (a, b) = (&self.keys[i], &self.keys[i + 1]);
        let span = b.at - a.at;
        let t = if span > 0.0 { (at - a.at) / span } else { 1.0 };
        let t = a.ease.apply(t);
        let before = &self.keys[i.saturating_sub(1)].value;
        let after = &self.keys[(i + 2).min(self.keys.len() - 1)].value;
        Some(T::between(before, &a.value, &b.value, after, t))
    }
}

/// Where the camera is: its eye and what it looks at.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraKey {
    pub eye: DVec3,
    pub target: DVec3,
}

impl Animate for CameraKey {
    fn between(b: &Self, p: &Self, q: &Self, a: &Self, t: f64) -> Self {
        CameraKey {
            eye: DVec3::between(&b.eye, &p.eye, &q.eye, &a.eye, t),
            target: DVec3::between(&b.target, &p.target, &q.target, &a.target, t),
        }
    }
}

/// When the sun is: a day of the year (1 to 365, fractions allowed) and
/// the local time in hours.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SunKey {
    pub day: f64,
    pub hours: f64,
}

impl Animate for SunKey {
    fn between(_: &Self, a: &Self, b: &Self, _: &Self, t: f64) -> Self {
        SunKey {
            day: a.day + (b.day - a.day) * t,
            hours: a.hours + (b.hours - a.hours) * t,
        }
    }
}

/// Every track of an animation. Time is a plain number: steps for the
/// modeling timelapse.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    #[serde(default)]
    pub camera: Track<CameraKey>,
    #[serde(default)]
    pub sun: Track<SunKey>,
}

impl Timeline {
    /// "One day": the sun from `rise` to `set` hours on `day`, from time 0
    /// to `end` (a timelapse in which a day passes while the model is
    /// built).
    pub fn one_day(&mut self, day: f64, rise: f64, set: f64, end: f64) {
        self.sun = Track::default();
        self.sun.set(0.0, SunKey { day, hours: rise }, Ease::Linear);
        self.sun.set(end, SunKey { day, hours: set }, Ease::Linear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_holds_its_ends_and_moves_between_its_keys() {
        let mut t: Track<f64> = Track::default();
        assert_eq!(t.at(3.0), None);
        t.set(10.0, 1.0, Ease::Linear);
        assert_eq!(t.at(0.0), Some(1.0));
        t.set(20.0, 3.0, Ease::Linear);
        assert_eq!(t.at(0.0), Some(1.0), "before the first key");
        assert_eq!(t.at(99.0), Some(3.0), "after the last");
        assert_eq!(t.at(15.0), Some(2.0));
        // Custom handles: Linear's and Smooth's own handles give the same
        // curve as they do.
        for e in [Ease::Linear, Ease::Smooth] {
            let (a, b) = e.handles().unwrap();
            let c = Ease::custom(a, b);
            for k in 0..=10 {
                let x = k as f64 / 10.0;
                assert!((c.apply(x) - e.apply(x)).abs() < 1e-6, "{e:?} at {x}");
            }
        }
        // An overshoot goes past the next key's value and comes back.
        let over = Ease::custom((0.3, 1.6), (0.7, 1.0));
        assert!(over.apply(0.6) > 1.0 && (over.apply(1.0) - 1.0).abs() < 1e-9);
        // Handles out of bounds are brought in: time never goes back.
        assert_eq!(
            Ease::custom((-1.0, 0.0), (5.0, 9.0)),
            Ease::Custom {
                out: (0.0, 0.0),
                inn: (1.0, 3.0)
            }
        );
        // Hold: the first value until the next key.
        assert!(t.set_ease(10.0, Ease::Hold));
        assert_eq!(t.at(19.0), Some(1.0));
        assert!(!t.set_ease(11.0, Ease::Linear), "no key there");
        // Smooth: the same ends, slower near them.
        t.set(10.0, 1.0, Ease::Smooth);
        assert_eq!(t.at(15.0), Some(2.0));
        assert!(t.at(11.0).unwrap() < 1.2);
        // Hold: the key's value until the next.
        t.set(10.0, 1.0, Ease::Hold);
        assert_eq!(t.at(19.9), Some(1.0));
        assert_eq!(t.at(20.0), Some(3.0));
    }

    #[test]
    fn keys_stay_in_order_and_can_be_moved_and_taken_away() {
        let mut t: Track<f64> = Track::default();
        t.set(5.0, 0.0, Ease::Linear);
        t.set(1.0, 1.0, Ease::Linear);
        t.set(3.0, 2.0, Ease::Linear);
        let at: Vec<f64> = t.keys().iter().map(|k| k.at).collect();
        assert_eq!(at, vec![1.0, 3.0, 5.0]);
        t.set(3.0, 9.0, Ease::Linear);
        assert_eq!(t.keys().len(), 3, "a key at the same time replaces it");
        assert!(t.shift(3.0, 7.0));
        assert_eq!(t.keys().last().unwrap().value, 9.0);
        assert!(t.remove(7.0));
        assert!(!t.remove(7.0));
    }

    #[test]
    fn a_camera_path_passes_through_its_keys_without_corners() {
        let mut t: Track<CameraKey> = Track::default();
        let key = |x: f64, y: f64| CameraKey {
            eye: DVec3::new(x, y, 5.0),
            target: DVec3::ZERO,
        };
        t.set(0.0, key(10.0, 0.0), Ease::Linear);
        t.set(1.0, key(0.0, 10.0), Ease::Linear);
        t.set(2.0, key(-10.0, 0.0), Ease::Linear);
        for (at, k) in [
            (0.0, key(10.0, 0.0)),
            (1.0, key(0.0, 10.0)),
            (2.0, key(-10.0, 0.0)),
        ] {
            assert!(t.at(at).unwrap().eye.distance(k.eye) < 1e-12);
        }
        // Through the middle key the path heads from the first to the last
        // (no corner): just before and after it lie on one line.
        let (a, m, b) = (
            t.at(0.999).unwrap().eye,
            t.at(1.0).unwrap().eye,
            t.at(1.001).unwrap().eye,
        );
        let turn = (m - a).normalize().dot((b - m).normalize());
        assert!(turn > 0.9999, "{turn}");
    }

    #[test]
    fn one_day_runs_the_sun_from_rise_to_set() {
        let mut tl = Timeline::default();
        tl.one_day(172.0, 6.0, 19.0, 100.0);
        assert_eq!(tl.sun.at(0.0).unwrap().hours, 6.0);
        assert_eq!(tl.sun.at(50.0).unwrap().hours, 12.5);
        assert_eq!(tl.sun.at(100.0).unwrap().hours, 19.0);
        // Saved and read back.
        let json = serde_json::to_string(&tl).unwrap();
        assert_eq!(serde_json::from_str::<Timeline>(&json).unwrap(), tl);
    }
}
