//! Badges: small round signs beside the cursor in the viewport. The glue
//! sign (brief 62 part A) is a magnet whose poles point at the cursor: the
//! next click glues the component to the face under it.

use std::sync::OnceLock;

use egui::{Color32, Painter, Pos2, Rect, vec2};

use crate::icon::Icon;
use crate::theme::{color, size};

/// The magnet, in the icon language of brief 61: a horseshoe in the tint
/// (faint fill, tinted outline) with ink poles, turned so the poles point
/// down and left, at the cursor.
pub const MAGNET: &str = concat!(
    r#"<path d="M5 13V10a7 7 0 0 1 14 0v3h-4v-3a3 3 0 0 0-6 0v3z" fill="t" fill-opacity="0.3" stroke="t" transform="rotate(45 12 12)"/>"#,
    r#"<rect x="5" y="13" width="4" height="4.5" fill="ink" fill-opacity="0.85" transform="rotate(45 12 12)"/>"#,
    r#"<rect x="15" y="13" width="4" height="4.5" fill="ink" fill-opacity="0.85" transform="rotate(45 12 12)"/>"#,
);

fn magnet() -> &'static Icon {
    static ICON: OnceLock<Icon> = OnceLock::new();
    ICON.get_or_init(|| Icon::parse(MAGNET).expect("the magnet icon parses"))
}

/// The magnet badge centred at `at`: a raised dark disc ringed in `tint`
/// (the accent), the magnet on it.
pub fn magnet_badge(p: &Painter, at: Pos2, tint: Color32) {
    let r = size::BADGE * 0.5;
    p.circle_filled(at + vec2(0.0, size::BADGE_DROP), r, color::SHADOW_DARK);
    p.circle_filled(at, r, color::SURFACE);
    p.circle_stroke(at, r, (size::BADGE_RING, tint));
    let s = size::BADGE_ICON;
    magnet().paint_toned(
        p,
        Rect::from_center_size(at, vec2(s, s)),
        color::INK_BRIGHT,
        tint,
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_magnet_has_a_tinted_horseshoe_and_ink_poles() {
        let m = super::magnet();
        assert!(m.tinted());
        assert_eq!(m.fills.len(), 3);
        assert_eq!(m.fills.iter().filter(|f| f.tint).count(), 1);
        // The poles point down and left: their middle is below and left
        // of the icon's centre.
        let poles: Vec<_> = m.fills.iter().filter(|f| !f.tint).collect();
        let n = poles.iter().map(|f| f.points.len()).sum::<usize>() as f32;
        let (x, y) = poles
            .iter()
            .flat_map(|f| f.points.iter())
            .fold((0.0, 0.0), |(x, y), p| (x + p.x / n, y + p.y / n));
        assert!(x < 12.0 && y > 12.0, "poles at ({x}, {y})");
    }
}
