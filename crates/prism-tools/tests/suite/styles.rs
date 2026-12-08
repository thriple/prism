//! Saved styles in the session (View & Materials Polish part 1).

use prism_doc::Document;
use prism_tools::Session;

#[test]
fn the_session_keeps_picks_updates_and_deletes_styles() {
    let mut s = Session::new(Document::new());
    let mut v = s.view_style().clone();
    v.xray = true;
    s.set_view_style(v);
    assert!(s.style_changed(), "X-ray on Default is a change");
    s.save_style_as_new();
    assert_eq!(s.view_style().name, "Style 1");
    assert!(!s.style_changed());

    // Picking another style shows it; picking ours brings ours back.
    assert!(s.pick_style("Technical"));
    assert!(!s.view_style().xray && !s.style_changed());
    assert!(s.pick_style("Style 1"));
    assert!(s.view_style().xray);
    assert!(!s.pick_style("Nope"));

    // A change, updated into the style.
    let mut v = s.view_style().clone();
    v.line_width = 3.5;
    s.set_view_style(v);
    assert!(s.style_changed());
    s.update_style();
    assert!(!s.style_changed());
    assert_eq!(s.styles().get("Style 1").unwrap().line_width, 3.5);

    // Renamed: the view follows. Deleted: the look stays, named Default.
    s.rename_style("Style 1", "Night");
    assert_eq!(s.view_style().name, "Night");
    s.delete_style("Night");
    assert_eq!(s.view_style().name, "Default");
    assert!(s.view_style().xray && s.style_changed());

    // Built-in Default, updated and then reset.
    s.update_style();
    assert!(s.styles().overridden("Default"));
    s.reset_style();
    assert!(!s.view_style().xray && !s.styles().overridden("Default"));
}
