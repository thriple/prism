//! Previews built beside the window (brief 59 Part B).
//!
//! A tool asks for a preview as a job: a copy of the model and the tool's
//! values, with a sequence number. The session never runs a thread
//! itself. In tests, replays and the web build, a job runs at once, inside
//! the call that asked for it, as previews always did. The native app
//! turns that off ([`Session::set_background_previews`]) and runs each job
//! it takes ([`Session::take_preview_job`]) on a thread of its own, handing
//! the result back ([`Session::preview_done`]); meanwhile the cursor, snap
//! marker and measurement box keep following the pointer, and the screen
//! shows the last finished preview.
//!
//! One job runs and one waits: a newer request replaces the waiting one,
//! and a result is shown only if it is newer than the one on screen and
//! than anything the tool did since (a step ended, a preview cleared).

use prism_doc::Command;
use prism_topo::Model;
use prism_view::Scene;

use super::Session;

/// A preview to build: run it anywhere, and hand its result back.
pub struct PreviewJob {
    seq: u64,
    build: Box<dyn FnOnce() -> (Landed, Option<Scene>) + Send>,
}

/// What a job made, by the kind of tool that asked.
pub(super) enum Landed {
    /// A model to show (Push/Pull, Offset, Move...), or none.
    Model(Option<Model>),
    /// The Fillet tool's preview, with its texts.
    Round(Box<super::round::Outcome>),
    /// A round made after Enter, now kept (brief 58 step 4).
    RoundMade,
    /// A timelapse frame's document (frame number, document).
    Frame(usize, Box<prism_doc::Document>),
}

impl PreviewJob {
    /// Build the preview (slow: run it off the frame).
    pub fn run(self) -> PreviewResult {
        let (landed, scene) = (self.build)();
        PreviewResult {
            seq: self.seq,
            landed,
            scene,
        }
    }

    /// Its number: later requests have higher ones.
    pub fn seq(&self) -> u64 {
        self.seq
    }
}

impl std::fmt::Debug for PreviewJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewJob")
            .field("seq", &self.seq)
            .finish()
    }
}

/// A built preview, to hand back to the session that asked for it.
pub struct PreviewResult {
    seq: u64,
    landed: Landed,
    scene: Option<Scene>,
}

impl std::fmt::Debug for PreviewResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewResult")
            .field("seq", &self.seq)
            .finish()
    }
}

impl PreviewResult {
    pub fn seq(&self) -> u64 {
        self.seq
    }
}

/// The session's side of the previews.
#[derive(Debug, Default)]
pub(super) struct Previews {
    /// Jobs are handed to the app instead of run at once.
    background: bool,
    /// The last number handed out.
    seq: u64,
    /// No result at or below this is shown: the tool moved on since.
    floor: u64,
    /// The number of the preview on screen.
    shown: u64,
    /// The request waiting for the app to take it.
    waiting: Option<PreviewJob>,
    /// What each request would commit as, by number, with the document's
    /// revision it was made from (kept until its result comes back).
    asked: std::collections::BTreeMap<u64, (Command, u64)>,
    /// The preview on screen as a model, with the command it is the result
    /// of and the revision it was made from: letting go of that same
    /// command takes it instead of building it again.
    built: Option<(Command, u64, Model)>,
}

impl Previews {
    /// The number the next job will have.
    pub(super) fn next_seq(&self) -> u64 {
        self.seq + 1
    }
}

impl Session {
    /// Run preview jobs beside the window (the native app) instead of at
    /// once (tests, replays, the web build).
    pub fn set_background_previews(&mut self, on: bool) {
        self.previews.background = on;
    }

    /// The preview job waiting to run, if any (the app runs it on its
    /// worker and hands the result to [`Session::preview_done`]).
    pub fn take_preview_job(&mut self) -> Option<PreviewJob> {
        self.previews.waiting.take()
    }

    /// Whether a preview is waiting to be taken.
    pub fn preview_job_waiting(&self) -> bool {
        self.previews.waiting.is_some()
    }

    /// A finished preview: shown if it is newer than the one on screen and
    /// the tool has not moved on since it was asked for. Returns whether
    /// it was shown.
    pub fn preview_done(&mut self, result: PreviewResult) -> bool {
        // A timelapse frame is the playback's own: no tool preview's
        // numbers apply to it.
        if let Landed::Frame(k, doc) = result.landed {
            self.frame_landed(result.seq, k, *doc);
            return true;
        }
        // A round made after Enter is the tool's own: it is made now.
        if let Landed::RoundMade = result.landed {
            return self.round_made(result.seq);
        }
        let p = &self.previews;
        if result.seq <= p.floor || result.seq <= p.shown {
            self.previews.asked.remove(&result.seq);
            return false;
        }
        self.previews.shown = result.seq;
        // Requests older than this one will never be shown.
        let asked = self.previews.asked.remove(&result.seq);
        self.previews.asked.retain(|k, _| *k > result.seq);
        match result.landed {
            Landed::Model(model) => {
                self.previews.built = asked.zip(model).map(|((c, rev), m)| (c, rev, m));
                let scene = result.scene.map(|s| self.compose(s));
                self.show_preview_scene(scene);
            }
            Landed::Round(outcome) => {
                self.previews.built = None;
                self.round_landed(*outcome, result.scene);
            }
            Landed::Frame(..) | Landed::RoundMade => {}
        }
        true
    }

    /// Job `seq` was lost (it panicked): a round waiting on it is not
    /// made, and the tool says so.
    pub fn preview_lost(&mut self, seq: u64) {
        self.round_lost(seq);
    }

    /// The model the preview on screen built for `c`, if it was made from
    /// the document as it is now, at the top level: committing `c` can take
    /// it instead of building it again.
    pub(super) fn take_built(&mut self, c: &Command) -> Option<Model> {
        let fresh = self.ctx.is_empty()
            && self.work.is_none()
            && self
                .previews
                .built
                .as_ref()
                .is_some_and(|(k, rev, _)| k == c && *rev == self.doc.revision());
        if !fresh {
            return None;
        }
        self.previews.built.take().map(|(_, _, m)| m)
    }

    /// Ask for the preview `make` builds from its own copy of the model
    /// (a tool's step in progress). Run at once unless previews run beside
    /// the window.
    /// `commits_as` is the command letting go would run, when the preview
    /// is exactly that command run on the document's model.
    pub(super) fn request_preview(
        &mut self,
        commits_as: Option<Command>,
        make: impl FnOnce() -> Option<Model> + Send + 'static,
    ) {
        let guides = self.view.guides;
        let detail = self.own_detail();
        self.previews.seq += 1;
        if let Some(c) = commits_as {
            let rev = self.doc.revision();
            self.previews.asked.insert(self.previews.seq, (c, rev));
        }
        let job = PreviewJob {
            seq: self.previews.seq,
            build: Box::new(move || {
                let m = make();
                let scene = m
                    .as_ref()
                    .map(|m| prism_geom::with_per_turn(detail, || Scene::build_with(m, guides)));
                (Landed::Model(m), scene)
            }),
        };
        self.send_job(job);
    }

    /// Ask for the Fillet tool's preview, which `make` works out (the
    /// rounded model and what to say about it).
    pub(super) fn request_round(
        &mut self,
        make: impl FnOnce() -> super::round::Outcome + Send + 'static,
    ) {
        let guides = self.view.guides;
        let detail = self.own_detail();
        self.previews.seq += 1;
        let job = PreviewJob {
            seq: self.previews.seq,
            build: Box::new(move || {
                let o = make();
                let scene = o
                    .shown()
                    .map(|m| prism_geom::with_per_turn(detail, || Scene::build_with(m, guides)));
                (Landed::Round(Box::new(o)), scene)
            }),
        };
        self.send_job(job);
    }

    /// Ask for a round to be made and kept (`make`), so making it after
    /// does not hold the window. Returns the job's number.
    pub(super) fn request_round_made(&mut self, make: impl FnOnce() + Send + 'static) -> u64 {
        self.previews.seq += 1;
        let seq = self.previews.seq;
        let job = PreviewJob {
            seq,
            build: Box::new(move || {
                make();
                (Landed::RoundMade, None)
            }),
        };
        self.send_job(job);
        seq
    }

    /// Whether preview jobs run beside the window.
    pub(super) fn background_previews(&self) -> bool {
        self.previews.background
    }

    /// Ask for timelapse frame `k`'s document, which `work` builds (the
    /// steps replayed beside the window, so a slow one, a big Fillet, does
    /// not stall the window).
    pub(super) fn request_frame(
        &mut self,
        k: usize,
        work: impl FnOnce() -> prism_doc::Document + Send + 'static,
    ) {
        self.previews.seq += 1;
        let seq = self.previews.seq;
        let job = PreviewJob {
            seq,
            build: Box::new(move || (Landed::Frame(k, Box::new(work())), None)),
        };
        self.send_job(job);
    }

    fn send_job(&mut self, job: PreviewJob) {
        if self.previews.background {
            // Replaces any request still waiting.
            self.previews.waiting = Some(job);
        } else {
            let result = job.run();
            self.preview_done(result);
        }
    }

    /// Drop every request and result so far: the tool set its preview
    /// another way (or cleared it).
    pub(super) fn forget_preview_jobs(&mut self) {
        self.previews.waiting = None;
        self.previews.floor = self.previews.seq;
        self.previews.asked.clear();
        self.previews.built = None;
    }
}
