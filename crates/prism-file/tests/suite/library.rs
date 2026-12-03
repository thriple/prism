//! The components library (brief 62 part C).

use prism_file::library::{self, component_file, file_name};
use prism_math::DAffine3;

/// The window component of the golden case, and its file bytes.
fn window_file() -> (prism_doc::Assembly, prism_doc::DefId, Vec<u8>) {
    let (d, w) = super::golden::glued_window();
    let asm = d.assembly().clone();
    let def = asm.context_def(&[w]).unwrap();
    let bytes = component_file(&asm, def, &Default::default(), "test").unwrap();
    (asm, def, bytes)
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_library_folder_lists_its_components_and_a_broken_file_says_why() {
    let dir = std::env::temp_dir().join(format!("prism-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (_, _, bytes) = window_file();
    std::fs::write(dir.join("Windows.prism"), &bytes).unwrap();
    std::fs::write(dir.join("Broken.prism"), b"not a prism file").unwrap();
    std::fs::write(dir.join("notes.txt"), b"ignored").unwrap();
    let files = library::scan(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Broken", "Windows"]);
    let why = files[0].components.as_ref().unwrap_err();
    assert!(why.contains("not a Prism file"), "{why}");
    let comps = files[1].components.as_ref().unwrap();
    assert_eq!(comps.len(), 1);
    assert_eq!(comps[0].name, "Window");
    assert!(comps[0].model.faces().next().is_some());
}

#[test]
fn save_as_component_round_trips_with_its_glue() {
    let (asm, def, bytes) = window_file();
    let comps = library::list(&bytes).unwrap();
    assert_eq!(comps.len(), 1);
    let clip = &comps[0].clip;
    let (d2, _) = clip.top_components()[0].clone();
    let (a, b) = (asm.def(def).unwrap(), clip.def(d2).unwrap());
    assert_eq!(a.model, b.model);
    assert_eq!(a.glue, b.glue);
    assert!(a.glue.is_some());
    // Only the component: no wall, no opening.
    assert!(clip.root().model.faces().next().is_none());
    assert!(asm.component_clip(prism_doc::ROOT).is_none());
}

#[test]
fn placing_a_library_component_twice_reuses_the_copy() {
    let (_, _, bytes) = window_file();
    let clip = library::list(&bytes).unwrap().remove(0).clip;
    let mut here = prism_doc::Assembly::default();
    let at = |x: f64| DAffine3::from_translation(prism_math::DVec3::new(x, 0.0, 0.0));
    assert!(here.paste(prism_doc::ROOT, &clip, &at(0.0)));
    assert!(here.paste(prism_doc::ROOT, &clip, &at(5.0)));
    let comps: Vec<_> = here.defs().filter(|(_, d)| d.is_component()).collect();
    assert_eq!(comps.len(), 1, "one definition, two instances");
    assert_eq!(here.root().instances.len(), 2);
    assert!(comps[0].1.glue.is_some(), "the glue setting comes along");
}

#[test]
fn component_names_become_safe_file_names() {
    assert_eq!(file_name("Window"), "Window.prism");
    assert_eq!(file_name("a/b:c?"), "a_b_c_.prism");
    assert_eq!(file_name("  .. "), "Component.prism");
}
