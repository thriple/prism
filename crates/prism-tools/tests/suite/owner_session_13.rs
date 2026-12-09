//! The owner's session 13 (2026-12-09): a boat hull's bottom filled from
//! three sides, a curved transom and two long sides meeting at the bow.
//! Three sides were always split at a centre point into three patches,
//! which bent the bottom into a Y. A three-sided ring with one corner much
//! sharper than the others is now one patch from the base to that tip: the
//! transom's curve fades out toward the bow.

use prism_tools::session::{Recording, Session};

fn replayed() -> Session {
    let r: Recording =
        serde_json::from_str(include_str!("../data/owner-session-13.json")).expect("recording");
    Session::replay(&r)
}

#[test]
fn a_three_sided_fill_with_a_tip_is_one_patch_to_the_tip() {
    let s = replayed();
    assert_eq!(s.document().undo_name(), Some("Loft"));
    let m = s.model();
    let fills: Vec<_> = m
        .faces()
        .filter(|(_, f)| f.surface.is_curved())
        .map(|(_, f)| f)
        .collect();
    assert_eq!(fills.len(), 1, "one patch, not three in a Y");
    assert_eq!(fills[0].outer.len(), 3, "a three-sided face");
    assert!(prism_ops::check::problems(m).is_empty());
    let prism_geom::Surface::Nurbs(p) = &fills[0].surface else {
        panic!("a freeform face")
    };
    // How far each row across bows out from the straight line between
    // its ends: the most at the transom, less and less toward the bow.
    let sf = &p.surface;
    let [(u0, u1), (v0, v1)] = sf.domain();
    let bow = |v: f64| {
        let v = v0 + (v1 - v0) * v;
        let (a, b) = (sf.eval(u0, v), sf.eval(u1, v));
        (1..10)
            .map(|k| {
                let q = sf.eval(u0 + (u1 - u0) * k as f64 / 10.0, v);
                let t = (q - a).dot(b - a) / (b - a).length_squared();
                q.distance(a.lerp(b, t))
            })
            .fold(0.0, f64::max)
    };
    let rows: Vec<f64> = [0.0, 0.25, 0.5, 0.75, 0.95].map(bow).to_vec();
    assert!(rows[0] > 0.05, "{rows:?}");
    assert!(rows.windows(2).all(|w| w[1] < w[0]), "{rows:?}");
    // It draws cleanly at the tip.
    let scene = s.display_scene();
    assert!(
        scene
            .mesh
            .normals
            .iter()
            .all(|n| n.is_finite() && n.length() > 0.5)
    );
}
