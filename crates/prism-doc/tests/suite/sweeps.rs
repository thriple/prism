//! The Sweep command's shape in files (brief 66 part 5).

use prism_doc::Command;
use prism_ops::sweep::Shape;

#[test]
fn a_sweep_without_a_shape_reads_as_the_plain_sweep_and_a_shape_is_kept() {
    // An older file: no shape.
    let c: Command = serde_json::from_str(r#"{"Sweep":{"edges":[]}}"#).unwrap();
    assert!(matches!(c, Command::Sweep { shape, .. } if shape.is_plain()));
    // A plain sweep writes no shape, so older versions read it.
    let text = serde_json::to_string(&c).unwrap();
    assert!(!text.contains("shape"), "{text}");
    let shaped = Command::Sweep {
        edges: Default::default(),
        shape: Shape {
            twist: 1.5,
            scale: 0.25,
            upright: true,
            caps: true,
        },
        faces: Default::default(),
    };
    let back: Command = serde_json::from_str(&serde_json::to_string(&shaped).unwrap()).unwrap();
    assert_eq!(format!("{back:?}"), format!("{shaped:?}"));
}
