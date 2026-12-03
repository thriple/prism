//! The owner's session 12 (2026-12-03): a boat hull (a component used
//! twice, one mirrored) thickened on the outside. Zooming and moving the
//! hull afterwards lagged for seconds: the Inspector's Volume row ran the
//! whole solid check (crossing tests of 25 freeform faces, about 6.7 s)
//! whenever the view changed. It now works out only the volume, once per
//! document change.

use prism_tools::session::{Recording, Session};

fn replay_to(n: usize) -> Session {
    let mut r: Recording =
        serde_json::from_str(include_str!("../data/owner-session-12.json")).expect("recording");
    r.events.truncate(n);
    Session::replay(&r)
}

#[test]
fn the_shelled_hulls_volume_shows_without_the_whole_check() {
    let s = replay_to(700);
    assert_eq!(s.document().undo_name(), Some("Shell / Thicken"));
    assert_eq!(s.selected_groups().len(), 1, "the hull is selected");
    let t = std::time::Instant::now();
    let ins = s.inspector();
    let volume = ins
        .sections
        .iter()
        .flat_map(|x| &x.fields)
        .find(|f| f.key == "volume")
        .expect("a volume row")
        .text
        .clone();
    // The whole check takes minutes in a debug build; the volume alone
    // well under a second, even there.
    assert!(t.elapsed().as_secs_f64() < 5.0, "took {:?}", t.elapsed());
    let def = s
        .document()
        .assembly()
        .defs()
        .find(|(_, d)| d.stack.is_some())
        .unwrap()
        .1;
    let v = prism_ops::validate::closed_volume(&def.model).expect("closed");
    assert!((v - 0.2997).abs() < 1e-3, "{v}");
    assert!(volume.starts_with("0.3"), "{volume}");
}

/// The owner asked where the shell's handles were. The thickness handle
/// needed a flat first face; the hull's is freeform, so none showed. It now
/// stands on the surface, along the face's normal there.
#[test]
fn a_shell_of_a_freeform_face_has_a_thickness_handle() {
    use prism_tools::session::Input;
    let mut s = replay_to(700);
    let hull = *s.selected_groups().iter().next().expect("the hull");
    s.open_group(hull);
    s.handle(&prism_tools::session::Event {
        t: 0.0,
        input: Input::Tool {
            id: "tool.shell".into(),
        },
    });
    let squares = |s: &Session| {
        s.overlay()
            .marks
            .iter()
            .filter(|m| m.shape == prism_view::overlay::Shape::Square)
            .count()
    };
    let none = squares(&s);
    s.select_feature(0);
    assert_eq!(s.selected_feature(), Some(0));
    assert_eq!(squares(&s), none + 1, "a handle appears");
    // Drag it out a little: one step, a thicker wall.
    let thickness = |s: &Session| match &s
        .document()
        .assembly()
        .defs()
        .find_map(|(_, d)| d.stack.clone())
        .unwrap()
        .features[0]
    {
        prism_doc::Feature::Shell { thickness, .. } => *thickness,
        _ => unreachable!(),
    };
    let t0 = thickness(&s);
    let at = s
        .overlay()
        .marks
        .iter()
        .rev()
        .find(|m| m.shape == prism_view::overlay::Shape::Square)
        .unwrap()
        .at;
    let view = s.view();
    let (from, _) = view.to_screen(at).unwrap();
    let send = |s: &mut Session, input: Input| {
        s.handle(&prism_tools::session::Event { t: 0.0, input });
    };
    // A point further out along the handle's line.
    let mid = s
        .overlay()
        .lines
        .iter()
        .rev()
        .find(|l| l.b == at)
        .map(|l| l.a)
        .expect("the handle's line");
    let log = s.document().log().count();
    send(
        &mut s,
        Input::Move {
            x: from.x,
            y: from.y,
        },
    );
    send(
        &mut s,
        Input::Press {
            button: prism_tools::session::Button::Left,
            x: from.x,
            y: from.y,
            shift: false,
            ctrl: false,
            alt: false,
        },
    );
    let out = at + (at - mid) * 0.5;
    let (to, _) = view.to_screen(out).unwrap();
    let t = std::time::Instant::now();
    send(&mut s, Input::Move { x: to.x, y: to.y });
    println!("drag move {:?}", t.elapsed());
    send(
        &mut s,
        Input::Release {
            button: prism_tools::session::Button::Left,
        },
    );
    assert_eq!(s.document().log().count(), log + 1, "one step");
    let t1 = thickness(&s);
    assert!(
        (t1.abs() - t0.abs() * 1.5).abs() < 0.01 * t0.abs(),
        "{t0} to {t1}"
    );
}

/// The owner asked for the shell's handles under the Select tool too. With
/// the hull selected (still closed), its handle shows; a press on it opens
/// the hull, selects the shell, and the drag is one step.
#[test]
fn the_select_tool_shows_a_selected_shells_handle() {
    use prism_tools::session::{Button, Event, Input};
    let mut s = replay_to(700);
    assert_eq!(s.tool(), "tool.select");
    let squares = |s: &Session| {
        s.overlay()
            .marks
            .iter()
            .filter(|m| m.shape == prism_view::overlay::Shape::Square)
            .map(|m| m.at)
            .collect::<Vec<_>>()
    };
    let marks = squares(&s);
    assert!(!marks.is_empty(), "a handle shows with Select");
    let thickness = |s: &Session| match &s
        .document()
        .assembly()
        .defs()
        .find_map(|(_, d)| d.stack.clone())
        .unwrap()
        .features[0]
    {
        prism_doc::Feature::Shell { thickness, .. } => *thickness,
        _ => unreachable!(),
    };
    let t0 = thickness(&s);
    let at = *marks.last().unwrap();
    let mid = s
        .overlay()
        .lines
        .iter()
        .rev()
        .find(|l| l.b == at)
        .map(|l| l.a)
        .expect("the handle's line");
    let view = s.view();
    let (from, _) = view.to_screen(at).unwrap();
    let (to, _) = view.to_screen(at + (at - mid) * 0.5).unwrap();
    let send = |s: &mut Session, input: Input| s.handle(&Event { t: 0.0, input });
    let log = s.document().log().count();
    send(
        &mut s,
        Input::Move {
            x: from.x,
            y: from.y,
        },
    );
    send(
        &mut s,
        Input::Press {
            button: Button::Left,
            x: from.x,
            y: from.y,
            shift: false,
            ctrl: false,
            alt: false,
        },
    );
    assert_eq!(s.selected_feature(), Some(0), "the shell is selected");
    send(&mut s, Input::Move { x: to.x, y: to.y });
    send(
        &mut s,
        Input::Release {
            button: Button::Left,
        },
    );
    assert_eq!(s.document().log().count(), log + 1, "one step");
    let t1 = thickness(&s);
    assert!(
        (t1.abs() - t0.abs() * 1.5).abs() < 0.01 * t0.abs(),
        "{t0} to {t1}"
    );
}
