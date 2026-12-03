//! Playing a modeling recording back as a timelapse (brief 60 Parts 3
//! and 6): the Timelapse window plays the steps the recorder kept, at a
//! speed the person sets, scrubbed back and forth, without touching the
//! document.
//!
//! While it is open the viewport shows the recording, not the document:
//! the camera still moves (orbit, pan, zoom), every other input is passed
//! over, and Esc closes it. Time comes with the events (the app wakes the
//! session each frame while it plays), so a replay of a session recording
//! plays the same frames.

use prism_doc::Document;
use prism_doc::recorder::{Recording, Step};
use prism_doc::timeline::{CameraKey, Ease, SunKey, Timeline};
use prism_math::DVec3;
use prism_view::Camera;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::{Input, Key, Session};

/// Steps a second when the window opens.
pub const SPEED: f64 = 10.0;
/// The slowest and fastest speeds, steps a second.
pub const SPEEDS: (f64, f64) = (0.5, 1000.0);

/// How the camera moves while a timelapse plays (brief 60 Part 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraPath {
    /// Where the person puts it (orbit, pan and zoom as usual).
    #[default]
    Still,
    /// Once round the finished model over the whole playback.
    Turntable,
    /// Eases toward what each step changed, from the starting view's
    /// direction.
    Follow,
    /// Along the camera keys set on the timeline.
    Keyed,
}

/// A change from the Timelapse window (recorded as `Input::Timelapse`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TimelapseOp {
    /// Show the recording (from its first frame).
    Open,
    /// Back to the document.
    Close,
    Play,
    Pause,
    /// Go to a frame.
    Seek(usize),
    /// Steps a second.
    Speed(f64),
    /// Show work that was later undone (off: only the path that stayed).
    ShowUndone(bool),
    /// How the camera moves.
    Path(CameraPath),
    /// A camera key at the step shown, from the camera now.
    CameraKey,
    ClearCameraKeys,
    /// The sun from sunrise to sunset over the whole playback (on), or no
    /// sun keys (off).
    OneDay(bool),
    /// A sun key at the step shown: this hour of the day (keeps the day).
    SunKey(f64),
    /// Go to the frame nearest this time on the timeline (in steps).
    SeekTime(f64),
    /// Move keys (each by its track and time) along by `by` steps, together:
    /// rounded to a whole step, and held back so none leaves the recording.
    MoveKeys {
        keys: Vec<(TrackKind, f64)>,
        by: f64,
    },
    /// How these keys move on to the next.
    KeysEase {
        keys: Vec<(TrackKind, f64)>,
        ease: Ease,
    },
    DeleteKeys {
        keys: Vec<(TrackKind, f64)>,
    },
    /// Keep a copy of these keys (values and ease) to paste.
    CopyKeys {
        keys: Vec<(TrackKind, f64)>,
    },
    /// Put the copied keys back with the first at the playhead, the rest as
    /// far after it as they were (keys past the end are left out).
    PasteKeys,
    /// The graph editor: one value of a key (its channel, see
    /// [`channels`]) set to `value`.
    SetKeyValue {
        track: TrackKind,
        at: f64,
        channel: usize,
        value: f64,
    },
}

/// The values a track's keys carry, as the graph editor shows them: their
/// names, in channel order.
pub fn channels(track: TrackKind) -> &'static [&'static str] {
    match track {
        TrackKind::Camera => &[
            "Eye X", "Eye Y", "Eye Z", "Target X", "Target Y", "Target Z",
        ],
        TrackKind::Sun => &["Hour", "Day"],
    }
}

/// Channel `c` of a camera key (see [`channels`]).
pub fn camera_channel(k: &CameraKey, c: usize) -> f64 {
    let v = if c < 3 { k.eye } else { k.target };
    v[c % 3]
}

/// Channel `c` of a sun key (see [`channels`]).
pub fn sun_channel(k: &SunKey, c: usize) -> f64 {
    if c == 0 { k.hours } else { k.day }
}

/// Keys copied on the timeline: each with its time after the first, its
/// value and ease.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct KeyClip {
    camera: Vec<(f64, CameraKey, Ease)>,
    sun: Vec<(f64, SunKey, Ease)>,
}

impl KeyClip {
    pub(super) fn is_empty(&self) -> bool {
        self.camera.is_empty() && self.sun.is_empty()
    }
}

/// How far `keys` can move together by `by` (rounded to a step) and stay
/// within `0..=length`.
pub fn keys_shift(keys: &[(TrackKind, f64)], by: f64, length: f64) -> f64 {
    let by = by.round();
    let lo = keys.iter().map(|k| k.1).fold(f64::INFINITY, f64::min);
    let hi = keys.iter().map(|k| k.1).fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !by.is_finite() {
        return 0.0;
    }
    by.clamp(-lo, (length - hi).max(-lo))
}

/// Move these keys of one track along by `by`, together (taken out first,
/// so none lands on another of the set; one that lands on a key not moved
/// replaces it).
fn shift_track<T: prism_doc::timeline::Animate>(
    track: &mut prism_doc::timeline::Track<T>,
    ats: &[f64],
    by: f64,
) {
    let taken: Vec<_> = track
        .keys()
        .iter()
        .filter(|k| ats.contains(&k.at))
        .cloned()
        .collect();
    for k in &taken {
        track.remove(k.at);
    }
    for k in taken {
        track.set(k.at + by, k.value, k.ease);
    }
}

/// The times of `keys` on `track`.
fn on(keys: &[(TrackKind, f64)], track: TrackKind) -> Vec<f64> {
    keys.iter().filter(|k| k.0 == track).map(|k| k.1).collect()
}

/// A track on the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Camera,
    Sun,
}

/// What the Timelapse window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimelapsePanel {
    /// Playing the recording back now (the viewport shows it).
    pub open: bool,
    pub playing: bool,
    /// The frame shown, of how many.
    pub frame: usize,
    pub frames: usize,
    pub speed: f64,
    pub show_undone: bool,
    /// The step shown, in words ("Push/Pull"), empty at the start.
    pub step: String,
    /// Steps recorded, over every segment.
    pub steps: usize,
    /// Recording now (the Record toggle).
    pub recording: bool,
    pub path: CameraPath,
    /// Camera keys and sun keys on the timeline.
    pub camera_keys: usize,
    pub sun_keys: usize,
    /// The sun's hour at the step shown, when it has keys.
    pub sun_hours: Option<f64>,
    /// The timeline (the bottom panel): its length and the playhead, in
    /// steps; each frame's time; each track's keys, with their ease.
    pub length: f64,
    pub time: f64,
    pub marks: Vec<f64>,
    pub camera: Vec<(f64, Ease)>,
    pub sun: Vec<(f64, Ease)>,
    /// Keys have been copied (Paste can put them back).
    pub can_paste: bool,
    /// The timeline itself (the graph editor draws its curves from it).
    pub timeline: Timeline,
}

/// The playback in progress.
#[derive(Clone, Debug)]
pub(super) struct Playback {
    /// The recording (shared with the frame being built beside the window).
    rec: Arc<Recording>,
    /// Its camera and sun keys (edited here, kept by the document).
    timeline: Timeline,
    /// Each frame: its segment and its state there.
    frames: Vec<(usize, usize)>,
    /// Where it is, in frames (fractional while playing).
    pos: f64,
    playing: bool,
    /// Play was just pressed: the next tick starts the clock and does not
    /// move on (the button's event carries the last event's time, stale
    /// while the pointer was over the panels).
    starting: bool,
    speed: f64,
    show_undone: bool,
    /// The frame drawn, and the document it was built from (to step on
    /// from without starting again).
    shown: Option<usize>,
    cursor: Option<(usize, usize, Document)>,
    /// The frame being built beside the window, by its job number (the
    /// cursor went with it).
    pending: Option<(u64, usize)>,
    path: CameraPath,
    /// The camera and view settings before it opened (put back on close),
    /// and the finished model's box (what the turntable and the follow
    /// frame).
    home: Camera,
    view_before: prism_view::ViewStyle,
    bounds: Option<(DVec3, DVec3)>,
    /// Where the follow camera is looking, and where it is heading.
    follow: Option<(DVec3, DVec3)>,
}

impl Playback {
    fn new(
        rec: Arc<Recording>,
        show_undone: bool,
        speed: f64,
        home: Camera,
        view: prism_view::ViewStyle,
    ) -> Playback {
        let frames = frames_of(&rec, show_undone);
        Playback {
            timeline: rec.timeline.clone(),
            rec,
            frames,
            pos: 0.0,
            playing: false,
            starting: false,
            speed,
            show_undone,
            shown: None,
            cursor: None,
            pending: None,
            path: CameraPath::Still,
            home,
            view_before: view,
            bounds: None,
            follow: None,
        }
    }

    /// The timeline's time at the playback's place: the recording's own
    /// step number (counted over every segment), between two frames as far
    /// as it is between them. Keys stay at their steps whatever frames are
    /// shown.
    fn time(&self) -> f64 {
        let k = self.frame();
        let frac = (self.pos - k as f64).clamp(0.0, 1.0);
        let (a, b) = (
            self.step_of(k),
            self.step_of((k + 1).min(self.frames.len().saturating_sub(1))),
        );
        a + (b - a) * frac
    }

    /// Frame `k`'s time on the timeline: its step, counted over every
    /// segment.
    fn step_of(&self, k: usize) -> f64 {
        self.frames.get(k).map_or(0.0, |&(seg, state)| {
            let before: usize = self.rec.segments[..seg].iter().map(|s| s.steps.len()).sum();
            (before + state) as f64
        })
    }

    /// Every frame's time on the timeline.
    fn marks(&self) -> Vec<f64> {
        let mut before = vec![0usize; self.rec.segments.len()];
        for k in 1..before.len() {
            before[k] = before[k - 1] + self.rec.segments[k - 1].steps.len();
        }
        self.frames
            .iter()
            .map(|&(seg, state)| (before[seg] + state) as f64)
            .collect()
    }

    /// Where the camera goes now, by the path chosen (None: left alone).
    fn camera(&self, aspect: f64) -> Option<Camera> {
        let (lo, hi) = self.bounds?;
        let centre = lo.lerp(hi, 0.5);
        match self.path {
            CameraPath::Still => None,
            CameraPath::Turntable => {
                // Framed on the finished model from the starting view's
                // height, once round over the playback.
                let fit = self.home.extents(lo, hi, aspect);
                let turn = std::f64::consts::TAU * self.pos / self.frames.len().max(1) as f64;
                Some(
                    Camera {
                        eye: centre + (fit.eye - fit.target),
                        target: centre,
                    }
                    .orbit(centre, turn, 0.0),
                )
            }
            CameraPath::Follow => {
                let (at, _) = self.follow?;
                let fit = self.home.extents(lo, hi, aspect);
                // Half the distance that fits the whole model: close enough
                // to see the work, far enough to see where it is.
                let back = (fit.eye - fit.target) * 0.6;
                Some(Camera {
                    eye: at + back,
                    target: at,
                })
            }
            CameraPath::Keyed => self.timeline.camera.at(self.time()).map(|k| Camera {
                eye: k.eye,
                target: k.target,
            }),
        }
    }

    fn frame(&self) -> usize {
        (self.pos.floor().max(0.0) as usize).min(self.frames.len().saturating_sub(1))
    }

    /// The work of building frame `k`'s document, to run anywhere: stepped
    /// on from the one drawn before when that is further back in the same
    /// segment, else from the nearest kept copy. Takes the cursor along.
    fn frame_work(&mut self, k: usize) -> Option<impl FnOnce() -> Document + Send + 'static> {
        let &(seg, state) = self.frames.get(k)?;
        self.rec.segments.get(seg)?;
        let from = match self.cursor.take() {
            Some((cs, cstate, doc)) if cs == seg && cstate <= state => Some((cstate, doc)),
            _ => None,
        };
        let rec = Arc::clone(&self.rec);
        Some(move || {
            let segment = &rec.segments[seg];
            match from {
                Some((cstate, mut doc)) => {
                    for s in &segment.steps[cstate..state] {
                        segment.replay_step(&mut doc, s);
                    }
                    doc
                }
                None => Document::with_assembly(segment.at(state)),
            }
        })
    }

    /// What the frame shown was, in words.
    fn step_name(&self) -> String {
        let Some(&(seg, state)) = self.shown.and_then(|k| self.frames.get(k)) else {
            return String::new();
        };
        match state
            .checked_sub(1)
            .and_then(|i| self.rec.segments.get(seg)?.steps.get(i))
        {
            Some(Step::Run { command, .. }) => command.name().to_owned(),
            Some(Step::Jump { .. } | Step::Whole { .. }) => "Undo".to_owned(),
            None => String::new(),
        }
    }
}

/// Every segment's frames, one after another.
fn frames_of(rec: &Recording, undone: bool) -> Vec<(usize, usize)> {
    rec.segments
        .iter()
        .enumerate()
        .flat_map(|(k, s)| s.frames(undone).into_iter().map(move |f| (k, f)))
        .collect()
}

impl Session {
    /// A change from the Timelapse window, recorded like any input.
    pub fn timelapse_input(&mut self, op: TimelapseOp) {
        let t = self.time;
        self.handle(&super::Event {
            t,
            input: Input::Timelapse { op },
        });
    }

    /// What the Timelapse window shows.
    pub fn timelapse_panel(&self) -> TimelapsePanel {
        let steps = self.modeling_steps();
        let recording = self.modeling_recording_on();
        match &self.playback {
            Some(p) => TimelapsePanel {
                open: true,
                playing: p.playing,
                frame: p.frame(),
                frames: p.frames.len(),
                speed: p.speed,
                show_undone: p.show_undone,
                step: p.step_name(),
                steps,
                recording,
                path: p.path,
                camera_keys: p.timeline.camera.keys().len(),
                sun_keys: p.timeline.sun.keys().len(),
                sun_hours: p.timeline.sun.at(p.time()).map(|k| k.hours),
                length: p.rec.len() as f64,
                time: p.time(),
                marks: p.marks(),
                camera: p
                    .timeline
                    .camera
                    .keys()
                    .iter()
                    .map(|k| (k.at, k.ease))
                    .collect(),
                sun: p
                    .timeline
                    .sun
                    .keys()
                    .iter()
                    .map(|k| (k.at, k.ease))
                    .collect(),
                can_paste: !self.key_clip.is_empty(),
                timeline: p.timeline.clone(),
            },
            None => TimelapsePanel {
                speed: SPEED,
                steps,
                recording,
                ..TimelapsePanel::default()
            },
        }
    }

    /// Whether the recording is being played back (the viewport shows it).
    pub fn timelapse_open(&self) -> bool {
        self.playback.is_some()
    }

    pub(super) fn timelapse_set(&mut self, op: TimelapseOp) {
        match op {
            TimelapseOp::Open => {
                let Some(rec) = self.doc.recording().filter(|r| !r.is_empty()).cloned() else {
                    return;
                };
                // The recording is seen whole, from outside every group.
                self.cancel();
                if !self.ctx.is_empty() {
                    self.ctx.clear();
                    self.build_scene();
                }
                let mut p = Playback::new(
                    Arc::new(rec),
                    false,
                    SPEED,
                    self.camera(),
                    self.view.clone(),
                );
                // The finished model (the document as it is) frames the
                // turntable and the follow camera.
                p.bounds = self.scene.bounds;
                self.playback = Some(p);
                self.show_frame();
            }
            TimelapseOp::Close => {
                if let Some(p) = self.playback.take() {
                    // The camera and the sun as they were.
                    if p.path != CameraPath::Still {
                        self.camera = p.home;
                        self.motion = None;
                    }
                    self.view = p.view_before;
                    self.style = self.view.apply(&prism_view::style::Style::default());
                    self.playback_scene = None;
                    self.version += 1;
                    self.highlight_dirty = true;
                }
            }
            TimelapseOp::Play => {
                if let Some(p) = &mut self.playback {
                    // At the end, play again from the start.
                    if p.frame() + 1 >= p.frames.len() {
                        p.pos = 0.0;
                    }
                    p.playing = true;
                    p.starting = true;
                }
                self.show_frame();
            }
            TimelapseOp::Pause => {
                if let Some(p) = &mut self.playback {
                    p.playing = false;
                    p.pos = p.pos.floor();
                }
            }
            TimelapseOp::Seek(k) => {
                if let Some(p) = &mut self.playback {
                    p.pos = k.min(p.frames.len().saturating_sub(1)) as f64;
                }
                self.show_frame();
            }
            TimelapseOp::Speed(v) => {
                if let Some(p) = &mut self.playback
                    && v.is_finite()
                {
                    p.speed = v.clamp(SPEEDS.0, SPEEDS.1);
                }
            }
            TimelapseOp::ShowUndone(on) => {
                if let Some(p) = &mut self.playback {
                    // Stay at the same place in the recording, as near as
                    // the new list of frames has it.
                    let at = p.frames.get(p.frame()).copied();
                    let mut q = Playback::new(
                        Arc::clone(&p.rec),
                        on,
                        p.speed,
                        p.home,
                        p.view_before.clone(),
                    );
                    q.timeline = p.timeline.clone();
                    q.path = p.path;
                    q.bounds = p.bounds;
                    *p = q;
                    if let Some(at) = at {
                        p.pos = p.frames.iter().position(|f| *f >= at).unwrap_or(0) as f64;
                    }
                }
                self.show_frame();
            }
            TimelapseOp::Path(path) => {
                if let Some(p) = &mut self.playback {
                    p.path = path;
                    p.follow = None;
                    if path == CameraPath::Still {
                        self.camera = p.home;
                        self.motion = None;
                    }
                }
                self.timelapse_view();
            }
            TimelapseOp::CameraKey => {
                let cam = self.camera();
                if let Some(p) = &mut self.playback {
                    let at = p.time();
                    p.timeline.camera.set(
                        at,
                        CameraKey {
                            eye: cam.eye,
                            target: cam.target,
                        },
                        Ease::Smooth,
                    );
                }
                self.keep_timeline();
            }
            TimelapseOp::ClearCameraKeys => {
                if let Some(p) = &mut self.playback {
                    p.timeline.camera = Default::default();
                }
                self.keep_timeline();
            }
            TimelapseOp::OneDay(on) => {
                if let Some(p) = &mut self.playback {
                    if on {
                        let end = p.rec.len() as f64;
                        // Midsummer in the north, sunrise to sunset.
                        p.timeline.one_day(172.0, 6.0, 19.0, end);
                    } else {
                        p.timeline.sun = Default::default();
                    }
                }
                self.keep_timeline();
                self.timelapse_view();
            }
            TimelapseOp::SunKey(hours) => {
                if let Some(p) = &mut self.playback
                    && hours.is_finite()
                {
                    let at = p.time();
                    let day = p.timeline.sun.at(at).map_or(172.0, |k| k.day);
                    let hours = hours.clamp(0.0, 24.0);
                    p.timeline.sun.set(at, SunKey { day, hours }, Ease::Linear);
                }
                self.keep_timeline();
                self.timelapse_view();
            }
            TimelapseOp::SeekTime(t) => {
                if let Some(p) = &mut self.playback
                    && t.is_finite()
                {
                    // The nearest frame (the first of two as near).
                    let marks = p.marks();
                    let k = marks.partition_point(|m| *m < t);
                    let k = match (k.checked_sub(1), marks.get(k)) {
                        (Some(j), Some(m)) if t - marks[j] <= m - t => j,
                        (Some(j), None) => j,
                        _ => k,
                    };
                    p.pos = k as f64;
                }
                self.show_frame();
            }
            TimelapseOp::MoveKeys { keys, by } => {
                if let Some(p) = &mut self.playback {
                    let by = keys_shift(&keys, by, p.rec.len() as f64);
                    if by != 0.0 {
                        shift_track(&mut p.timeline.camera, &on(&keys, TrackKind::Camera), by);
                        shift_track(&mut p.timeline.sun, &on(&keys, TrackKind::Sun), by);
                    }
                }
                self.keep_timeline();
            }
            TimelapseOp::KeysEase { keys, ease } => {
                if let Some(p) = &mut self.playback {
                    for (track, at) in keys {
                        match track {
                            TrackKind::Camera => p.timeline.camera.set_ease(at, ease),
                            TrackKind::Sun => p.timeline.sun.set_ease(at, ease),
                        };
                    }
                }
                self.keep_timeline();
            }
            TimelapseOp::DeleteKeys { keys } => {
                if let Some(p) = &mut self.playback {
                    for (track, at) in keys {
                        match track {
                            TrackKind::Camera => p.timeline.camera.remove(at),
                            TrackKind::Sun => p.timeline.sun.remove(at),
                        };
                    }
                }
                self.keep_timeline();
            }
            TimelapseOp::CopyKeys { keys } => {
                if let Some(p) = &self.playback
                    && !keys.is_empty()
                {
                    let first = keys.iter().map(|k| k.1).fold(f64::INFINITY, f64::min);
                    let cam = on(&keys, TrackKind::Camera);
                    let sun = on(&keys, TrackKind::Sun);
                    self.key_clip = KeyClip {
                        camera: p
                            .timeline
                            .camera
                            .keys()
                            .iter()
                            .filter(|k| cam.contains(&k.at))
                            .map(|k| (k.at - first, k.value, k.ease))
                            .collect(),
                        sun: p
                            .timeline
                            .sun
                            .keys()
                            .iter()
                            .filter(|k| sun.contains(&k.at))
                            .map(|k| (k.at - first, k.value, k.ease))
                            .collect(),
                    };
                }
            }
            TimelapseOp::SetKeyValue {
                track,
                at,
                channel,
                value,
            } => {
                if let Some(p) = &mut self.playback
                    && value.is_finite()
                {
                    match track {
                        TrackKind::Camera => {
                            if let Some(k) = p.timeline.camera.keys().iter().find(|k| k.at == at) {
                                let (mut v, e) = (k.value, k.ease);
                                let w = if channel < 3 {
                                    &mut v.eye
                                } else {
                                    &mut v.target
                                };
                                if channel < 6 {
                                    w[channel % 3] = value;
                                    p.timeline.camera.set(at, v, e);
                                }
                            }
                        }
                        TrackKind::Sun => {
                            if let Some(k) = p.timeline.sun.keys().iter().find(|k| k.at == at) {
                                let (mut v, e) = (k.value, k.ease);
                                match channel {
                                    0 => v.hours = value.clamp(0.0, 24.0),
                                    1 => v.day = value.round().clamp(1.0, 365.0),
                                    _ => {}
                                }
                                p.timeline.sun.set(at, v, e);
                            }
                        }
                    }
                }
                self.keep_timeline();
            }
            TimelapseOp::PasteKeys => {
                if let Some(p) = &mut self.playback {
                    let at = p.time().round();
                    let end = p.rec.len() as f64;
                    for (off, v, e) in &self.key_clip.camera {
                        if at + off <= end {
                            p.timeline.camera.set(at + off, *v, *e);
                        }
                    }
                    for (off, v, e) in &self.key_clip.sun {
                        if at + off <= end {
                            p.timeline.sun.set(at + off, *v, *e);
                        }
                    }
                }
                self.keep_timeline();
            }
        }
        // The camera and the sun follow wherever it now is.
        self.timelapse_view();
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// The playback's timeline edited: the document's recording keeps it
    /// (saved with it).
    fn keep_timeline(&mut self) {
        if let Some(p) = &self.playback {
            self.doc.set_timeline(p.timeline.clone());
        }
    }

    /// The camera and the sun for where the playback is.
    fn timelapse_view(&mut self) {
        let aspect = self.view().aspect();
        let Some(p) = &self.playback else { return };
        if let Some(cam) = p.camera(aspect) {
            self.camera = cam;
            self.motion = None;
            self.dirty = true;
        }
        // The sun from its keys while it plays; the view's own otherwise.
        let mut v = p.view_before.clone();
        if let Some(k) = p.timeline.sun.at(p.time()) {
            let (month, day) = month_day(k.day);
            v.sun = true;
            v.shadows = true;
            v.month = month;
            v.day = day;
            v.hours = k.hours;
        }
        if v != self.view {
            self.view = v;
            self.style = self.view.apply(&prism_view::style::Style::default());
            self.version += 1;
            self.dirty = true;
        }
    }

    /// Time passed while playing: move on, and draw the frame reached.
    pub(super) fn timelapse_time(&mut self, dt: f64) {
        let Some(p) = &mut self.playback else { return };
        if !p.playing {
            return;
        }
        if std::mem::take(&mut p.starting) {
            return;
        }
        p.pos += dt * p.speed;
        // The follow camera eases toward where the work is.
        if let Some((at, goal)) = &mut p.follow {
            *at = at.lerp(*goal, 1.0 - (-dt * 3.0).exp());
        }
        let last = p.frames.len().saturating_sub(1) as f64;
        if p.pos >= last {
            p.pos = last;
            p.playing = false;
        }
        self.show_frame();
        self.timelapse_view();
    }

    /// Build the frame the playback is at, if it is not drawn already and
    /// no frame is being built (when that one lands, it looks again).
    fn show_frame(&mut self) {
        let Some(p) = &mut self.playback else { return };
        let k = p.frame();
        if p.shown == Some(k) || p.pending.is_some() {
            return;
        }
        let Some(work) = p.frame_work(k) else { return };
        // The job's number, known before it is sent (it may land at once).
        p.pending = Some((self.previews.next_seq(), k));
        self.request_frame(k, work);
    }

    /// A frame's document built (job `seq`, frame `k`): draw it, and go on
    /// to wherever the playback has got to since.
    pub(super) fn frame_landed(&mut self, seq: u64, k: usize, doc: Document) {
        let Some(p) = &mut self.playback else { return };
        // Only the frame asked for last (one from before Show Undone or a
        // closed playback is dropped).
        if p.pending.map(|(s, _)| s) != Some(seq) {
            return;
        }
        p.pending = None;
        let Some(&(seg, state)) = p.frames.get(k) else {
            return;
        };
        p.shown = Some(k);
        let asm = doc.assembly().clone();
        p.cursor = Some((seg, state, doc));
        let scene = self.scene_of(&asm);
        // Where this step worked: the faces it made (the follow camera's
        // goal).
        let before: std::collections::BTreeSet<_> = self
            .playback_scene
            .as_ref()
            .map(|s| s.faces.iter().map(|f| f.id).collect())
            .unwrap_or_default();
        let made = scene.faces.iter().filter(|f| !before.contains(&f.id)).fold(
            None,
            |b: Option<(DVec3, DVec3)>, f| {
                Some(b.map_or((f.lo, f.hi), |(lo, hi)| (lo.min(f.lo), hi.max(f.hi))))
            },
        );
        if let (Some(p), Some((lo, hi))) = (&mut self.playback, made) {
            let goal = lo.lerp(hi, 0.5);
            p.follow = Some((p.follow.map_or(goal, |(at, _)| at), goal));
        }
        self.playback_scene = Some(scene);
        self.version += 1;
        self.highlight_dirty = true;
        self.overlay_dirty = true;
        self.dirty = true;
        // Played or scrubbed on while it was built.
        self.show_frame();
    }

    /// Whether a frame is being built beside the window.
    pub fn timelapse_building(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.pending.is_some())
    }

    /// Whether playback lets this input through: the camera, time, the
    /// window, Esc (which closes it) and resizing; nothing that edits.
    pub(super) fn timelapse_allows(&self, input: &Input) -> bool {
        match input {
            Input::Time
            | Input::Resize { .. }
            | Input::Wheel { .. }
            | Input::Scroll { .. }
            | Input::Pinch { .. }
            | Input::Timelapse { .. }
            | Input::Move { .. }
            | Input::Held { .. }
            | Input::ShiftDown
            | Input::ShiftUp => true,
            Input::Press { button, .. } | Input::Release { button } => {
                *button == super::Button::Middle
            }
            Input::Key { key } => *key == Key::Escape,
            Input::Action { id } => id.starts_with("cam.") || id == "rec.model",
            _ => false,
        }
    }

    /// While playing, wake every frame.
    pub(super) fn timelapse_wake(&self) -> Option<f64> {
        self.playback
            .as_ref()
            .filter(|p| p.playing)
            .map(|_| self.time)
    }
}

/// The month and day of day `doy` of a year that is not a leap year.
fn month_day(doy: f64) -> (u32, u32) {
    const LENGTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut left = (doy.round().clamp(1.0, 365.0)) as u32;
    for (m, len) in LENGTHS.iter().enumerate() {
        if left <= *len {
            return (m as u32 + 1, left);
        }
        left -= len;
    }
    (12, 31)
}
