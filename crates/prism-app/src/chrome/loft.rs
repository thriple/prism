//! The Loft window (brief 34): the Loft tool's threshold, its sides, Next
//! Side and Loft, and the presets, in the side column while the tool is
//! active.

use egui::{RichText, Ui};
use prism_ops::sides::{End, EndKind, Steer, Style};
use prism_tools::session::LoftOp;
use prism_ui::theme::{color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider, SoftToggle};

use super::panels::{PanelData, PanelOp, Panels, after_card};

pub(super) fn card(ui: &mut Ui, p: &mut Panels, data: &PanelData, ops: &mut Vec<PanelOp>) {
    let Some(r) = data.loft.as_ref().filter(|_| p.loft) else {
        return;
    };
    let subtitle = r.makes.clone().unwrap_or_else(|| "Pick sides".to_owned());
    let resp =
        SideCard::new("Loft")
            .subtitle(&subtitle)
            .show(ui, p.folded.contains("Loft"), |ui| {
                // The kit's slider shows its value only while held: say it.
                muted(ui, &format!("Sharpest turn in a side: {:.0}°", r.turn_deg));
                let mut turn = r.turn_deg as f32;
                if ui
                    .add(
                        SoftSlider::new(&mut turn, 1.0..=90.0, "Sharpest turn in a side")
                            .step(1.0)
                            .suffix("°"),
                    )
                    .changed()
                {
                    ops.push(PanelOp::Loft(LoftOp::Turn(f64::from(turn))));
                }
                ui.add_space(size::MENU_PAD);
                for (i, n) in r.sides.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let edges = if *n == 1 { "edge" } else { "edges" };
                        ui.label(format!("Side {}: {n} {edges}", i + 1));
                        if ui
                            .add(SoftButton::new("Remove").small())
                            .on_hover_text("Take this side out")
                            .clicked()
                        {
                            ops.push(PanelOp::Loft(LoftOp::Remove(i)));
                        }
                    });
                }
                if r.current > 0 {
                    let edges = if r.current == 1 { "edge" } else { "edges" };
                    muted(
                        ui,
                        &format!(
                            "Side {}: {} {edges} (picking)",
                            r.sides.len() + 1,
                            r.current
                        ),
                    );
                }
                ui.add_space(size::MENU_PAD);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(r.can_next, SoftButton::new("Next Side").small())
                        .on_hover_text("Finish this side (Enter)")
                        .clicked()
                    {
                        ops.push(PanelOp::Loft(LoftOp::NextSide));
                    }
                    if ui
                        .add_enabled(r.can_make, SoftButton::new("Loft").small())
                        .on_hover_text("Make the surface (Enter)")
                        .clicked()
                    {
                        ops.push(PanelOp::Loft(LoftOp::Make));
                    }
                });
                ui.add_space(size::MENU_PAD);
                let applies = |tip: &'static str| {
                    if r.style_applies {
                        tip
                    } else {
                        "Only shapes a loft through three or more sections"
                    }
                };
                muted(ui, "Style");
                ui.horizontal_wrapped(|ui| {
                    for style in Style::ALL {
                        let tip = applies(style.tip());
                        if ui
                            .add_enabled(
                                r.style_applies,
                                SoftButton::new(style.label())
                                    .small()
                                    .selected(r.style == style),
                            )
                            .on_hover_text(tip)
                            .on_disabled_hover_text(tip)
                            .clicked()
                        {
                            ops.push(PanelOp::Loft(LoftOp::Style(style)));
                        }
                    }
                });
                let tensioned = r.style_applies && r.style.tensioned();
                muted(ui, &format!("Tension: {}", r.tension));
                let mut tension = f32::from(r.tension);
                let tip = if tensioned {
                    "More pulls the loft tight between sections, less lets it bulge"
                } else if r.style_applies {
                    "Only shapes the smooth styles: Normal, Tight and Uniform"
                } else {
                    applies("")
                };
                if ui
                    .add_enabled(
                        tensioned,
                        SoftSlider::new(&mut tension, 0.0..=100.0, "Tension").step(1.0),
                    )
                    .on_hover_text(tip)
                    .on_disabled_hover_text(tip)
                    .changed()
                {
                    ops.push(PanelOp::Loft(LoftOp::Tension(tension.round() as u8)));
                }
                for (end, name) in [(0, "Start"), (1, "Finish")] {
                    let e = r.ends[end];
                    let tip = if r.ends_apply {
                        "Tangent leaves along the face the section bounds (square to the section if none); Curvature bends with it too"
                    } else {
                        "Only shapes a loft through sections: two of them, or more in a smooth style"
                    };
                    muted(ui, &format!("{name} end"));
                    ui.horizontal(|ui| {
                        for kind in EndKind::ALL {
                            if ui
                                .add_enabled(
                                    r.ends_apply,
                                    SoftButton::new(kind.label())
                                        .small()
                                        .selected(e.kind == kind),
                                )
                                .on_hover_text(tip)
                                .on_disabled_hover_text(tip)
                                .clicked()
                            {
                                ops.push(PanelOp::Loft(LoftOp::End { end, kind }));
                            }
                        }
                    });
                    if e.kind != EndKind::Free {
                        let mut w = f32::from(e.weight) / 10.0;
                        muted(ui, &format!("{name} weight: {w:.1}"));
                        if ui
                            .add_enabled(
                                r.ends_apply,
                                SoftSlider::new(&mut w, 0.1..=3.0, format!("{name} weight"))
                                    .step(0.1),
                            )
                            .on_hover_text("How far the loft carries the end's direction (or drag the arrow's tip)")
                            .changed()
                        {
                            ops.push(PanelOp::Loft(LoftOp::EndWeight {
                                end,
                                weight: (w * 10.0).round() as u8,
                            }));
                        }
                    }
                }
                // A fill's sides, held to the faces beside them.
                let e = r.fill_sides;
                let tip = if r.fill_sides_apply {
                    "Tangent carries the faces beside the fill's sides smoothly into it; Curvature bends with them too. A side with no face stays free"
                } else {
                    "Only shapes a fill (a ring of sides)"
                };
                muted(ui, "Fill sides");
                ui.horizontal(|ui| {
                    for kind in EndKind::ALL {
                        if ui
                            .add_enabled(
                                r.fill_sides_apply,
                                SoftButton::new(kind.label())
                                    .small()
                                    .selected(e.kind == kind),
                            )
                            .on_hover_text(tip)
                            .on_disabled_hover_text(tip)
                            .clicked()
                        {
                            ops.push(PanelOp::Loft(LoftOp::Sides(End { kind, ..e })));
                        }
                    }
                });
                if e.kind != EndKind::Free {
                    let mut w = f32::from(e.weight) / 10.0;
                    muted(ui, &format!("Sides weight: {w:.1}"));
                    if ui
                        .add_enabled(
                            r.fill_sides_apply,
                            SoftSlider::new(&mut w, 0.1..=3.0, "Sides weight").step(0.1),
                        )
                        .on_hover_text("How far the fill carries the faces' direction in (or drag an arrow's tip)")
                        .changed()
                    {
                        ops.push(PanelOp::Loft(LoftOp::Sides(End {
                            weight: (w * 10.0).round() as u8,
                            ..e
                        })));
                    }
                }
                if r.pulls > 0 {
                    ui.horizontal(|ui| {
                        let spots = if r.pulls == 1 { "spot" } else { "spots" };
                        muted(ui, &format!("Pulled at {} {spots}", r.pulls));
                        if ui
                            .add(SoftButton::new("Clear").small())
                            .on_hover_text("Take the pulls out of the last loft")
                            .clicked()
                        {
                            ops.push(PanelOp::Loft(LoftOp::ClearPulls));
                        }
                    });
                }
                muted(ui, "Steer with the last curve picked");
                ui.horizontal(|ui| {
                    for steer in Steer::ALL {
                        if ui
                            .add(SoftButton::new(steer.label()).small().selected(r.steer == steer))
                            .on_hover_text(steer.tip())
                            .clicked()
                        {
                            ops.push(PanelOp::Loft(LoftOp::Steer(steer)));
                        }
                    }
                });
                ui.add_space(size::MENU_PAD);
                let mut caps = r.caps;
                if ui
                    .add(SoftToggle::new(&mut caps, "Caps: close the ends"))
                    .on_hover_text("Close the open flat ends of a loft through closed sections with faces, making a solid")
                    .changed()
                {
                    ops.push(PanelOp::Loft(LoftOp::Caps(caps)));
                }
                let mut closed = r.closed;
                if ui
                    .add_enabled(
                        r.style_applies,
                        SoftToggle::new(&mut closed, "Closed: back to the first section"),
                    )
                    .on_hover_text("Run on from the last section back to the first, smooth all round (three sections or more)")
                    .changed()
                {
                    ops.push(PanelOp::Loft(LoftOp::Closed(closed)));
                }
                let mut ghosts = r.ghosts;
                if ui
                    .add(SoftToggle::new(&mut ghosts, "Show other styles as ghosts"))
                    .changed()
                {
                    ops.push(PanelOp::Loft(LoftOp::Ghosts(ghosts)));
                }
                muted(ui, &format!("Rows: {}", r.rows));
                let mut rows = r.rows as f32;
                if ui
                    .add(SoftSlider::new(&mut rows, 1.0..=8.0, "Rows").step(1.0))
                    .changed()
                {
                    ops.push(PanelOp::Loft(LoftOp::Rows(rows.round() as usize)));
                }
                ui.add_space(size::MENU_PAD);
                if let Some(tip) = &r.tip {
                    ui.label(RichText::new(tip).color(color::INK));
                }
                if r.changes_last {
                    muted(ui, "A preset changes the last loft.");
                }
                for line in r.how.split(" · ") {
                    let mut c = line.chars();
                    let line: String = c
                        .next()
                        .map(|f| f.to_uppercase().chain(c).collect())
                        .unwrap_or_default();
                    muted(ui, &line);
                }
            });
    if after_card(ui, &mut p.folded, "Loft", resp) {
        p.loft = false;
    }
}

fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}
