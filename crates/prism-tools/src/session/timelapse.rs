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

use prism_doc::recorder::{Recording, Step};
use prism_doc::{Assembly, Document};
use serde::{Deserialize, Serialize};

use super::{Input, Key, Session};

/// Steps a second when the window opens.
pub const SPEED: f64 = 10.0;
/// The slowest and fastest speeds, steps a second.
pub const SPEEDS: (f64, f64) = (0.5, 1000.0);

/// A change from the Timelapse window (recorded as `Input::Timelapse`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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
}

/// The playback in progress.
#[derive(Clone, Debug)]
pub(super) struct Playback {
    rec: Recording,
    /// Each frame: its segment and its state there.
    frames: Vec<(usize, usize)>,
    /// Where it is, in frames (fractional while playing).
    pos: f64,
    playing: bool,
    speed: f64,
    show_undone: bool,
    /// The frame drawn, and the document it was built from (to step on
    /// from without starting again).
    shown: Option<usize>,
    cursor: Option<(usize, usize, Document)>,
}

impl Playback {
    fn new(rec: Recording, show_undone: bool, speed: f64) -> Playback {
        let frames = frames_of(&rec, show_undone);
        Playback {
            rec,
            frames,
            pos: 0.0,
            playing: false,
            speed,
            show_undone,
            shown: None,
            cursor: None,
        }
    }

    fn frame(&self) -> usize {
        (self.pos.floor().max(0.0) as usize).min(self.frames.len().saturating_sub(1))
    }

    /// The document at frame `k`: stepped on from the one drawn before
    /// when it is further along the same segment, else from the nearest
    /// kept copy.
    fn model_at(&mut self, k: usize) -> Option<Assembly> {
        let &(seg, state) = self.frames.get(k)?;
        let segment = self.rec.segments.get(seg)?;
        match &mut self.cursor {
            Some((cs, cstate, doc)) if *cs == seg && *cstate <= state => {
                for s in &segment.steps[*cstate..state] {
                    segment.replay_step(doc, s);
                }
                *cstate = state;
            }
            _ => {
                let doc = Document::with_assembly(segment.at(state));
                self.cursor = Some((seg, state, doc));
            }
        }
        self.cursor.as_ref().map(|(_, _, d)| d.assembly().clone())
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
                self.playback = Some(Playback::new(rec, false, SPEED));
                self.show_frame();
            }
            TimelapseOp::Close => {
                if self.playback.take().is_some() {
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
                    *p = Playback::new(p.rec.clone(), on, p.speed);
                    if let Some(at) = at {
                        p.pos = p.frames.iter().position(|f| *f >= at).unwrap_or(0) as f64;
                    }
                }
                self.show_frame();
            }
        }
        self.overlay_dirty = true;
        self.dirty = true;
    }

    /// Time passed while playing: move on, and draw the frame reached.
    pub(super) fn timelapse_time(&mut self, dt: f64) {
        let Some(p) = &mut self.playback else { return };
        if !p.playing {
            return;
        }
        p.pos += dt * p.speed;
        let last = p.frames.len().saturating_sub(1) as f64;
        if p.pos >= last {
            p.pos = last;
            p.playing = false;
        }
        self.show_frame();
    }

    /// Draw the frame the playback is at, if it is not drawn already.
    fn show_frame(&mut self) {
        let Some(p) = &mut self.playback else { return };
        let k = p.frame();
        if p.shown == Some(k) {
            return;
        }
        let Some(asm) = p.model_at(k) else { return };
        p.shown = Some(k);
        let scene = self.scene_of(&asm);
        self.playback_scene = Some(scene);
        self.version += 1;
        self.highlight_dirty = true;
        self.dirty = true;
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
