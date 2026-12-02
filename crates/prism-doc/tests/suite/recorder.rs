//! The modeling recorder (brief 60 Part 1): a recording replays to the
//! document exactly, at every step, undo and redo included.

use prism_doc::recorder::{KEY_EVERY, Step, is_silent};
use prism_doc::{Command, Document};
use prism_topo::FaceId;

fn rect(k: usize) -> Command {
    let x = k as f64 * 3.0;
    Command::Rect {
        x0: x,
        y0: 0.0,
        x1: x + 1.0,
        y1: 1.0,
        z: 0.0,
    }
}

fn newest_face(d: &Document) -> FaceId {
    d.model().faces().map(|(id, _)| id).max().expect("a face")
}

#[test]
fn nothing_is_recorded_until_start() {
    let mut d = Document::new();
    d.run(rect(0));
    assert!(d.recording().is_none());
    assert!(!d.is_recording());
}

#[test]
fn a_recording_replays_to_the_document_at_every_step() {
    let mut d = Document::new();
    d.run(rect(0)); // before Start
    d.start_recording();
    d.set_time(1.0);
    let mut seen = vec![d.assembly().clone()];
    let mut note = |d: &Document| seen.push(d.assembly().clone());
    d.run(rect(1));
    note(&d);
    let f = newest_face(&d);
    d.run(Command::PushPull {
        face: f,
        distance: 1.0,
        new_loop: false,
    });
    note(&d);
    assert!(d.undo());
    note(&d);
    assert!(d.redo());
    note(&d);
    assert!(d.undo());
    note(&d);
    // A new step after an undo: the undone one cannot come back.
    d.run(rect(2));
    note(&d);
    // Undo back past Start: the document as it was before recording.
    assert!(d.undo());
    note(&d);
    assert!(d.undo());
    note(&d);
    assert!(d.undo());
    note(&d);
    assert!(d.redo());
    note(&d);
    d.run(rect(3));
    note(&d);
    d.stop_recording();
    let rec = d.recording().expect("recorded");
    assert_eq!(rec.segments.len(), 1);
    let seg = &rec.segments[0];
    assert_eq!(seg.steps.len(), seen.len() - 1);
    assert!(
        seg.steps.iter().any(|s| matches!(s, Step::Whole { .. })),
        "an undo past Start keeps the whole document"
    );
    for (n, asm) in seen.iter().enumerate() {
        assert_eq!(&seg.at(n), asm, "state {n}");
    }
    assert!(seg.check().is_empty());
    // Steps made after Stop are not recorded.
    d.run(rect(9));
    assert_eq!(d.recording().unwrap().len(), seen.len() - 1);
}

#[test]
fn a_copy_is_kept_every_so_often_and_replay_checks_against_it() {
    let mut d = Document::new();
    d.start_recording();
    let n = KEY_EVERY + 40;
    for k in 0..n {
        d.run(rect(k));
        if k % 61 == 5 {
            d.undo();
            d.redo();
        }
    }
    let rec = d.recording().expect("recorded");
    let seg = &rec.segments[0];
    assert_eq!(seg.keys.len(), seg.steps.len() / KEY_EVERY);
    assert!(seg.check().is_empty(), "{:?}", seg.check());
    assert_eq!(&seg.at(seg.steps.len()), d.assembly());
    // Starting from a copy gives the same as replaying from the start.
    let mid = KEY_EVERY + 17;
    let mut from_start = Document::with_assembly(seg.start.clone());
    for s in &seg.steps[..mid] {
        seg.replay_step(&mut from_start, s);
    }
    assert_eq!(&seg.at(mid), from_start.assembly());
}

#[test]
fn start_again_adds_a_segment_and_an_empty_one_is_dropped() {
    let mut d = Document::new();
    d.start_recording();
    d.stop_recording();
    assert!(d.recording().unwrap().segments.is_empty(), "nothing done");
    d.start_recording();
    d.run(rect(0));
    d.stop_recording();
    d.run(rect(1)); // while stopped
    d.start_recording();
    d.run(rect(2));
    d.stop_recording();
    let rec = d.recording().unwrap();
    assert_eq!(rec.segments.len(), 2);
    // The second starts from the document with the unrecorded step in it.
    assert_eq!(rec.segments[1].at(1), *d.assembly());
}

#[test]
fn steps_that_change_nothing_drawn_are_silent() {
    assert!(!is_silent(&rect(0)));
    assert!(is_silent(&Command::SetPrecision { dist: 1e-5 }));
}

#[test]
fn recording_does_not_change_what_a_document_equals() {
    let mut a = Document::new();
    let mut b = Document::new();
    a.start_recording();
    a.run(rect(0));
    b.run(rect(0));
    assert_eq!(a, b);
}

#[test]
fn playback_leaves_out_undone_work_unless_asked() {
    let mut d = Document::new();
    d.start_recording();
    d.run(rect(0)); // state 1
    d.run(rect(1)); // state 2, undone below
    d.undo(); // state 3 = 1
    d.run(rect(2)); // state 4
    assert!(d.run(Command::SetPrecision { dist: 1e-4 })); // state 5, silent
    d.run(rect(3)); // state 6
    d.stop_recording();
    let seg = &d.recording().unwrap().segments[0];
    assert_eq!(seg.frames(true), vec![0, 1, 2, 3, 4, 6]);
    assert_eq!(seg.frames(false), vec![0, 1, 4, 6]);
    // The last frame is the document as it ended.
    let last = *seg.frames(false).last().unwrap();
    assert_eq!(&seg.at(last), d.assembly());
}
