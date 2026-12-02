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

use prism_topo::Model;
use prism_view::Scene;

use super::Session;

/// A preview to build: run it anywhere, and hand its result back.
pub struct PreviewJob {
    seq: u64,
    build: Box<dyn FnOnce() -> Option<Scene> + Send>,
}

impl PreviewJob {
    /// Build the preview (slow: run it off the frame).
    pub fn run(self) -> PreviewResult {
        PreviewResult {
            seq: self.seq,
            scene: (self.build)(),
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
#[derive(Debug)]
pub struct PreviewResult {
    seq: u64,
    scene: Option<Scene>,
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
        let p = &self.previews;
        if result.seq <= p.floor || result.seq <= p.shown {
            return false;
        }
        self.previews.shown = result.seq;
        let scene = result.scene.map(|s| self.compose(s));
        self.show_preview_scene(scene);
        true
    }

    /// Ask for the preview `make` builds from its own copy of the model
    /// (a tool's step in progress). Run at once unless previews run beside
    /// the window.
    pub(super) fn request_preview(
        &mut self,
        make: impl FnOnce() -> Option<Model> + Send + 'static,
    ) {
        let guides = self.view.guides;
        self.previews.seq += 1;
        let job = PreviewJob {
            seq: self.previews.seq,
            build: Box::new(move || make().map(|m| Scene::build_with(&m, guides))),
        };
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
    }
}
