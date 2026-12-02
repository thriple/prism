//! Timings for brief 59's Part 0: how long one pointer move takes in the
//! cases the owner finds slow. Run by hand, in release:
//! `cargo test --release -p prism-tools --test suite slow_cases -- --ignored --nocapture`.
//! Set `PRISM_SLOW_FILE` to a .prism file (the owner's tread) to time it too.

use prism_doc::Document;
use prism_math::{DVec2, DVec3};
use prism_tools::session::PUSH;
use prism_tools::{Button, Event, Input, Session};
use prism_view::{Camera, Scene};
use std::time::Instant;

struct Timed {
    s: Session,
    t: f64,
    w: f64,
    h: f64,
}

impl Timed {
    fn new(doc: Document, camera: Option<Camera>) -> Self {
        let mut s = Session::new(Document::new());
        s.ease = false;
        let mut d = Timed {
            s,
            t: 0.0,
            w: 1400.0,
            h: 900.0,
        };
        d.send(Input::Resize { w: d.w, h: d.h });
        d.s.open_document(doc, camera);
        d
    }

    /// Milliseconds the session took for one input.
    fn send(&mut self, input: Input) -> f64 {
        self.t += 0.02;
        let t0 = Instant::now();
        self.s.handle(&Event { t: self.t, input });
        t0.elapsed().as_secs_f64() * 1e3
    }

    fn mv(&mut self, p: DVec2) -> f64 {
        self.send(Input::Move { x: p.x, y: p.y })
    }

    fn press(&mut self, b: Button, p: DVec2) -> f64 {
        self.send(Input::Press {
            button: b,
            x: p.x,
            y: p.y,
            shift: false,
            ctrl: false,
            alt: false,
        })
    }

    fn release(&mut self, b: Button) -> f64 {
        self.send(Input::Release { button: b })
    }

    fn centre(&self) -> DVec2 {
        DVec2::new(self.w / 2.0, self.h / 2.0)
    }

    /// An orbit drag of `n` moves: the time of each move.
    fn orbit(&mut self, n: usize) -> Vec<f64> {
        let c = self.centre();
        self.mv(c);
        self.press(Button::Middle, c);
        let v = (1..=n)
            .map(|k| self.mv(c + DVec2::new(k as f64 * 4.0, k as f64)))
            .collect();
        self.release(Button::Middle);
        v
    }

    /// Push/Pull from the face under `at`, dragged `n` moves upward: the
    /// press, each move, and the finishing click.
    fn push(&mut self, at: DVec2, n: usize) -> (f64, Vec<f64>, f64) {
        self.send(Input::Tool { id: PUSH.into() });
        self.mv(at);
        let a = self.press(Button::Left, at) + self.release(Button::Left);
        let v = (1..=n)
            .map(|k| self.mv(at - DVec2::new(0.0, k as f64 * 3.0)))
            .collect();
        let end = at - DVec2::new(0.0, n as f64 * 3.0);
        self.t += 0.5;
        let b = self.press(Button::Left, end) + self.release(Button::Left);
        (a, v, b)
    }

    /// A screen point over one of the model's flat faces, near the middle.
    fn over_a_face(&self) -> Option<DVec2> {
        let view = self.s.view();
        let c = self.centre();
        let m = self.s.work_model();
        for r in 0..40 {
            for k in 0..16 {
                let a = k as f64 / 16.0 * std::f64::consts::TAU;
                let p = c + DVec2::new(a.cos(), a.sin()) * (r as f64 * 10.0);
                let (o, d) = view.ray(p);
                if let Some((f, _)) = self.s.scene().ray_face(o, d)
                    && m.face(f).is_some_and(|f| !f.surface.is_curved())
                {
                    return Some(p);
                }
            }
        }
        None
    }
}

fn stats(name: &str, v: &[f64]) {
    if v.is_empty() {
        println!("{name}: nothing timed");
        return;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    println!(
        "{name}: median {:.1} ms, slowest {:.1} ms, over {} moves",
        s[s.len() / 2],
        s[s.len() - 1],
        s.len()
    );
}

fn report(name: &str, doc: Document, camera: Option<Camera>) {
    let t0 = Instant::now();
    let mut d = Timed::new(doc, camera);
    let open = t0.elapsed().as_secs_f64() * 1e3;
    let scene = d.s.scene();
    println!(
        "\n== {name}: {} faces, {} edges drawn; opened in {open:.0} ms, {} triangles, {} edge points",
        scene.faces.len(),
        scene.edges.len(),
        scene.mesh.indices.len() / 3,
        scene.edges.iter().map(|e| e.mid.len() + 2).sum::<usize>()
    );
    stats("orbit", &d.orbit(30));
    match d.over_a_face() {
        Some(p) => {
            let (a, v, b) = d.push(p, 20);
            println!("push/pull: start {a:.1} ms, finish {b:.1} ms");
            stats("push/pull drag", &v);
        }
        None => println!("push/pull: no flat face in sight"),
    }
}

#[test]
#[ignore = "prints timings"]
fn slow_cases() {
    if let Ok(path) = std::env::var("PRISM_SLOW_FILE") {
        let bytes = std::fs::read(&path).expect("the file");
        let c = prism_file::read(&bytes).expect("a .prism file");
        let cam = c.settings.camera.map(|c| Camera {
            eye: DVec3::from_array(c.eye),
            target: DVec3::from_array(c.target),
        });
        report("the file", Document::with_assembly(c.assembly), cam);
    }
    report("large scene (50)", prism_tools::scenes::large(50), None);
    report("circles", circles(20), None);
    fillet_drag();
}

/// A grid of `n` × `n` cylinders, each a circle pulled up.
fn circles(n: i32) -> Document {
    let mut m = prism_topo::Model::new();
    for i in 0..n {
        for j in 0..n {
            let c = DVec3::new(f64::from(i) * 3.0, f64::from(j) * 3.0, 0.0);
            let added = prism_ops::sticky::add_circle(&mut m, c, DVec3::Z, 1.0);
            prism_ops::push_pull(&mut m, added.faces[0], 1.0, false);
        }
    }
    Document::with_model(m)
}

/// The owner's session 22: dragging a round, each recorded move timed.
fn fillet_drag() {
    let r: prism_tools::Recording =
        serde_json::from_str(include_str!("../data/owner-session-22-chamfer.json"))
            .expect("recording");
    let mut head = r.clone();
    head.events.truncate(202);
    let mut s = Session::replay(&head);
    let mut v = Vec::new();
    for e in &r.events[202..606] {
        let t0 = Instant::now();
        s.handle(e);
        if matches!(e.input, Input::Move { .. }) {
            v.push(t0.elapsed().as_secs_f64() * 1e3);
        }
    }
    println!("\n== owner session 22 (rounding a ceiling edge)");
    stats("fillet drag", &v);
}

/// Where one Push/Pull preview's time goes, on each scene: the refusal
/// check, how far it may go, the pull itself, and the scene drawn.
#[test]
#[ignore = "prints timings"]
fn push_pull_breakdown() {
    type Make = fn() -> prism_doc::Document;
    let scenes: [(&str, Make); 2] = [
        ("large scene (50)", || prism_tools::scenes::large(50)),
        ("circles", || circles(20)),
    ];
    for (name, make) in scenes {
        // PRISM_BREAKDOWN=circles (or "large") times one scene only, for a
        // profiler.
        if std::env::var("PRISM_BREAKDOWN").is_ok_and(|only| !name.starts_with(&only)) {
            continue;
        }
        let m = make().model().clone();
        let (top, _) = m
            .faces()
            .filter(|(_, f)| !f.surface.is_curved())
            .max_by(|a, b| {
                let z = |f: &prism_topo::Face| f.plane().map_or(f64::MIN, |p| p.origin.z);
                z(a.1).total_cmp(&z(b.1))
            })
            .expect("a face");
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let _ = prism_doc::Command::PushPull {
            face: top,
            distance: 0.3,
            new_loop: false,
        }
        .refusal(&m);
        let refusal = ms(t);
        let t = Instant::now();
        let _ = prism_ops::reach::limit(&m, top, 0.3);
        let reach = ms(t);
        let t = Instant::now();
        let mut c = m.clone();
        let clone = ms(t);
        let t = Instant::now();
        prism_ops::push_pull(&mut c, top, 0.3, false);
        let pull = ms(t);
        let t = Instant::now();
        let _ = Scene::build(&c);
        let scene = ms(t);
        println!(
            "{name}: refusal {refusal:.0} ms, reach {reach:.0} ms, clone {clone:.0} ms, \
             pull {pull:.0} ms, scene {scene:.0} ms"
        );
    }
}

/// Brief 59 Part C: the 400 cylinders' scene drawn at the fixed fineness
/// and at what a far and a middle view need.
#[test]
#[ignore = "timing, run by hand"]
fn scene_detail_breakdown() {
    let m = circles(20).model().clone();
    for n in [128, 64, 32, 16, 8] {
        let t = Instant::now();
        let s = prism_geom::with_per_turn(n, || Scene::build(&m));
        let ms = t.elapsed().as_secs_f64() * 1e3;
        println!(
            "{n} per turn: scene {ms:.0} ms, {} triangles",
            s.mesh.indices.len() / 3
        );
    }
}
