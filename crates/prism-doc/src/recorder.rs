//! The modeling recorder (brief 60, DECISIONS #55): every change to the
//! document while it records, as the commands that made it, with a whole
//! copy of the document every so often, so thousands of steps cost a few
//! megabytes and any step can be shown again exactly.
//!
//! It records only what the document's own history sees: commands that
//! changed it, undo and redo. The camera, groups opened, menus, selection
//! and lighting never reach the document, so they are never recorded.
//! Commands that change nothing drawn (names, tags, hiding, section and
//! construction planes, dimensions, locks...) are kept, so a replay is
//! exact, but marked silent, so playback passes over them.
//!
//! Recording is a Start/Stop toggle, never on by default. Each Start
//! begins a segment that starts from a whole copy of the document as it
//! is then, so edits made while it was stopped never make it wrong.
//!
//! Pure: times come from the events the session hands the document.

use serde::{Deserialize, Serialize};

use crate::{Assembly, Command, Document};

/// A whole copy of the document is kept after this many steps.
pub const KEY_EVERY: usize = 200;

/// One change, in the order it happened. The document after `k` steps is
/// "state `k`"; state 0 is the document at Start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// A command that changed the document.
    Run {
        command: Box<Command>,
        /// It changes nothing drawn: playback passes over it.
        silent: bool,
        /// When, in the session's time (seconds), for playback at the
        /// pace the work was done.
        t: f64,
    },
    /// Undo or redo: the document went back (or forward again) to an
    /// earlier state.
    Jump { to: usize, t: f64 },
    /// Undo past where recording started: the document as it became.
    Whole { asm: Box<Assembly>, t: f64 },
}

impl Step {
    pub fn time(&self) -> f64 {
        match self {
            Step::Run { t, .. } | Step::Jump { t, .. } | Step::Whole { t, .. } => *t,
        }
    }

    /// Whether playback passes over it (a silent command).
    pub fn silent(&self) -> bool {
        matches!(self, Step::Run { silent: true, .. })
    }

    /// Whether it is an undo or redo.
    pub fn is_jump(&self) -> bool {
        matches!(self, Step::Jump { .. } | Step::Whole { .. })
    }
}

/// A run of steps from one Start to its Stop, from a copy of the document
/// as it was at Start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// The document when recording started (state 0).
    pub start: Assembly,
    pub steps: Vec<Step>,
    /// A copy of the document at state `k`, every [`KEY_EVERY`] steps:
    /// playback starts from the nearest, and checks its replay against
    /// them.
    pub keys: Vec<(usize, Assembly)>,
}

impl Segment {
    pub fn new(start: Assembly) -> Segment {
        Segment {
            start,
            steps: Vec::new(),
            keys: Vec::new(),
        }
    }

    /// The document at state `n` (after the first `n` steps): from the
    /// nearest copy at or before it, replayed forward.
    pub fn at(&self, n: usize) -> Assembly {
        let n = n.min(self.steps.len());
        let (from, asm) = self
            .keys
            .iter()
            .rev()
            .find(|(k, _)| *k <= n)
            .map_or((0, &self.start), |(k, a)| (*k, a));
        let mut doc = Document::with_assembly(asm.clone());
        for s in &self.steps[from..n] {
            self.replay_step(&mut doc, s);
        }
        doc.asm
    }

    /// Do one recorded step to `doc` (holding the state before it).
    pub fn replay_step(&self, doc: &mut Document, s: &Step) {
        match s {
            Step::Run { command, .. } => {
                doc.run((**command).clone());
            }
            Step::Jump { to, .. } => {
                // As an undo does: ids already handed out are not given
                // again, so the steps after it make the same ids.
                let mut asm = self.at(*to);
                asm.keep_counters_from(doc.assembly());
                *doc = Document::with_assembly(asm);
            }
            Step::Whole { asm, .. } => *doc = Document::with_assembly((**asm).clone()),
        }
    }

    /// Whether replaying every step from the start gives each kept copy
    /// exactly (a recording made by another version of Prism may not).
    /// Returns the states where it does not.
    pub fn check(&self) -> Vec<usize> {
        // The states undo and redo go back to, kept as they are reached
        // (an assembly shares its unchanged parts, so this is cheap).
        let targets: std::collections::BTreeSet<usize> = self
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Jump { to, .. } => Some(*to),
                _ => None,
            })
            .collect();
        let mut kept: std::collections::BTreeMap<usize, Assembly> = Default::default();
        let mut doc = Document::with_assembly(self.start.clone());
        if targets.contains(&0) {
            kept.insert(0, self.start.clone());
        }
        let mut bad = Vec::new();
        let mut keys = self.keys.iter().peekable();
        for (i, s) in self.steps.iter().enumerate() {
            match s {
                Step::Jump { to, .. } if kept.contains_key(to) => {
                    let mut asm = kept[to].clone();
                    asm.keep_counters_from(doc.assembly());
                    doc = Document::with_assembly(asm);
                }
                _ => self.replay_step(&mut doc, s),
            }
            if targets.contains(&(i + 1)) {
                kept.insert(i + 1, doc.assembly().clone());
            }
            while let Some((k, asm)) = keys.peek() {
                if *k != i + 1 {
                    break;
                }
                if doc.assembly() != asm {
                    bad.push(*k);
                }
                keys.next();
            }
        }
        bad
    }
}

impl Segment {
    /// The states playback shows, in order: state 0, then each step's,
    /// passing over silent steps. With `undone` off, only the path that
    /// stayed: work later undone (and the undo itself) is left out, so the
    /// model is seen being built the way it ended up.
    pub fn frames(&self, undone: bool) -> Vec<usize> {
        let n = self.steps.len();
        if undone {
            return std::iter::once(0)
                .chain((1..=n).filter(|k| !self.steps[k - 1].silent()))
                .collect();
        }
        // Each state's own: a jump's is the state it went back to.
        let mut own: Vec<usize> = (0..=n).collect();
        for (i, s) in self.steps.iter().enumerate() {
            if let Step::Jump { to, .. } = s {
                own[i + 1] = own[*to];
            }
        }
        // The path to the last state: back through the step that made each
        // state (to the start, or to an undo past it, which begins anew).
        let mut path = Vec::new();
        let mut k = own[n];
        loop {
            path.push(k);
            if k == 0 {
                break;
            }
            match &self.steps[k - 1] {
                Step::Run { .. } => k = own[k - 1],
                // A whole document: where this path begins.
                Step::Whole { .. } | Step::Jump { .. } => break,
            }
        }
        path.reverse();
        let first = path.first().copied();
        path.retain(|k| Some(*k) == first || !self.steps[k - 1].silent());
        path
    }
}

/// Every segment recorded for a document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    pub segments: Vec<Segment>,
    /// How it plays back: the camera path and the sun, keyed by step.
    #[serde(default)]
    pub timeline: crate::timeline::Timeline,
}

impl Recording {
    /// How many steps, over every segment.
    pub fn len(&self) -> usize {
        self.segments.iter().map(|s| s.steps.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The recorder a document carries while it records (none otherwise).
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    /// Everything recorded so far (on disk from Part 2, in memory here).
    pub recording: Recording,
    /// Recording now (between Start and Stop).
    on: bool,
    /// The session's time of the event being handled.
    now: f64,
    /// The state the document is in after each step of its undo history
    /// (`[d]` at history depth `d`), None where it was before recording
    /// started; and the same for its redo history.
    done: Vec<Option<usize>>,
    undone: Vec<Option<usize>>,
}

impl Recorder {
    pub fn is_on(&self) -> bool {
        self.on
    }
}

/// Whether `c` changes nothing drawn: names, tags, hiding, section and
/// construction planes, guides, dimensions, joints, locks, precision,
/// axes, grouping, and materials or images added but not yet used.
pub fn is_silent(c: &Command) -> bool {
    use Command as C;
    match c {
        C::In { command, .. } => is_silent(command),
        C::Rename { .. }
        | C::RenameTag { .. }
        | C::SetHidden { .. }
        | C::NameInstance { .. }
        | C::AddTag { .. }
        | C::SetTagVisible { .. }
        | C::SetTag { .. }
        | C::TagOn { .. }
        | C::SetTags { .. }
        | C::AddSection { .. }
        | C::MoveSection { .. }
        | C::FlipSection { .. }
        | C::SetSectionActive { .. }
        | C::RenameSection { .. }
        | C::DeleteSection { .. }
        | C::AddWorkPlane { .. }
        | C::MoveWorkPlane { .. }
        | C::SetWorkPlaneActive { .. }
        | C::RenameWorkPlane { .. }
        | C::DeleteWorkPlane { .. }
        | C::AddLight { .. }
        | C::EditLight { .. }
        | C::DeleteLight { .. }
        | C::SetEnvironment { .. }
        | C::SetRender { .. }
        | C::AddGuide { .. }
        | C::AddDimension { .. }
        | C::MoveDimension { .. }
        | C::DeleteDimension { .. }
        | C::AnchorDimension { .. }
        | C::AddJoint { .. }
        | C::SetJointBound { .. }
        | C::SetJointStopped { .. }
        | C::DeleteJoint { .. }
        | C::SetFit { .. }
        | C::SetFaceFit { .. }
        | C::SetProfile { .. }
        | C::SetLocked { .. }
        | C::SetPrecision { .. }
        | C::ChangeAxes { .. }
        | C::ChangeModelAxes { .. }
        | C::ResizeModel { .. }
        | C::MakeGroup { .. }
        | C::MakeComponent { .. }
        | C::MakeUnique { .. }
        | C::Explode { .. }
        | C::AddMaterial { .. }
        | C::RemoveMaterial { .. }
        | C::PurgeMaterials
        | C::AddImage { .. } => true,
        _ => false,
    }
}

impl Document {
    /// Start recording (the Record toggle): a new segment from the
    /// document as it is now. Already recording: nothing changes.
    pub fn start_recording(&mut self) {
        let (depth, redo) = (self.done.len(), self.undone.len());
        let r = self.recorder.0.get_or_insert_with(Recorder::default);
        if r.on {
            return;
        }
        r.on = true;
        r.done = vec![None; depth];
        r.done.push(Some(0));
        r.undone = vec![None; redo];
        r.recording.segments.push(Segment::new(self.asm.clone()));
    }

    /// Stop recording. What was recorded is kept (to save, or play).
    pub fn stop_recording(&mut self) {
        if let Some(r) = &mut self.recorder.0 {
            r.on = false;
            // A segment with no steps says nothing.
            if r.recording
                .segments
                .last()
                .is_some_and(|s| s.steps.is_empty())
            {
                r.recording.segments.pop();
            }
        }
    }

    /// Whether it is recording now.
    pub fn is_recording(&self) -> bool {
        self.recorder.0.as_ref().is_some_and(Recorder::is_on)
    }

    /// What has been recorded (nothing if it never recorded).
    pub fn recording(&self) -> Option<&Recording> {
        self.recorder.0.as_ref().map(|r| &r.recording)
    }

    /// Take a recording read from its file (not recording: Start adds a
    /// new segment to it).
    pub fn set_recording(&mut self, recording: Recording) {
        self.recorder.0 = Some(Recorder {
            recording,
            ..Recorder::default()
        });
    }

    /// How the recording plays back (its camera path and sun keys), kept
    /// with it and saved with it.
    pub fn set_timeline(&mut self, timeline: crate::timeline::Timeline) {
        if let Some(r) = &mut self.recorder.0 {
            r.recording.timeline = timeline;
        }
    }

    /// The session's time for the next steps recorded.
    pub fn set_time(&mut self, t: f64) {
        if let Some(r) = &mut self.recorder.0 {
            r.now = t;
        }
    }

    /// A command changed the document (from `run`): record it.
    pub(crate) fn record_run(&mut self, command: &Command) {
        let asm = &self.asm;
        let Some(Recorder {
            recording,
            on: true,
            now,
            done,
            undone,
        }) = self.recorder.0.as_mut()
        else {
            return;
        };
        let Some(seg) = recording.segments.last_mut() else {
            return;
        };
        seg.steps.push(Step::Run {
            command: Box::new(command.clone()),
            silent: is_silent(command),
            t: *now,
        });
        let n = seg.steps.len();
        // The new step is on top of the history; nothing can be redone.
        done.push(Some(n));
        undone.clear();
        if n % KEY_EVERY == 0 {
            seg.keys.push((n, asm.clone()));
        }
    }

    /// The document was undone (`back`) or redone: record where it went.
    pub(crate) fn record_jump(&mut self, back: bool) {
        let asm = &self.asm;
        let Some(Recorder {
            recording,
            on: true,
            now,
            done,
            undone,
        }) = self.recorder.0.as_mut()
        else {
            return;
        };
        let Some(seg) = recording.segments.last_mut() else {
            return;
        };
        let to = if back {
            let top = done.pop().flatten();
            undone.push(top);
            done.last().copied().flatten()
        } else {
            let top = undone.pop().flatten();
            done.push(top);
            top
        };
        let t = *now;
        seg.steps.push(match to {
            Some(to) => Step::Jump { to, t },
            None => Step::Whole {
                asm: Box::new(asm.clone()),
                t,
            },
        });
        // The state reached is this step's own, from now on.
        let n = seg.steps.len();
        if to.is_none()
            && let Some(top) = done.last_mut()
        {
            *top = Some(n);
        }
        if n % KEY_EVERY == 0 {
            seg.keys.push((n, asm.clone()));
        }
    }
}

/// The recorder's slot in a document: not saved with it and not compared
/// (two documents with the same geometry are equal however they were
/// recorded).
#[derive(Clone, Debug, Default)]
pub(crate) struct Slot(pub(crate) Option<Recorder>);

impl PartialEq for Slot {
    fn eq(&self, _: &Slot) -> bool {
        true
    }
}
