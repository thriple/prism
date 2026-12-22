//! Window > Materials (Basic Materials 1c, brief 28): the document's
//! materials as swatches (used ones first), the built-in colours, New,
//! Duplicate, Delete and Purge Unused, and the chosen material's name,
//! colour, opacity, roughness, metalness and texture (Basic Materials 2c:
//! load an image, its size, remove it), and its glass, glow, clear coat and
//! bump for the Render View (brief 69 part 2). Clicking a swatch picks the Paint
//! Bucket with it. A PNG or JPEG dropped on the window becomes a new
//! textured material ([`image_loaded`]).

use egui::{RichText, Ui};
use prism_doc::material::{PALETTE, Principled, linear_to_srgb, srgb_to_linear};
use prism_tools::session::{Brush, MaterialOp, MaterialRow};
use prism_ui::theme::{self, color, size};
use prism_ui::widgets::{SideCard, SoftButton, SoftSlider, field, image_swatch, swatch};

use super::panels::{ImageTo, PanelData, PanelOp, Panels, after_card};

/// An image picked or dropped: onto a material, or as a new
/// material, which is picked for the Paint Bucket and shown in the open
/// Materials window. Says in the status bar if the image cannot be read.
pub fn image_loaded(
    chrome: &mut super::Chrome,
    s: &mut prism_tools::Session,
    to: ImageTo,
    o: crate::doc_files::Opened,
) {
    let done = match to {
        ImageTo::Sky => {
            match s.load_sky(o.bytes) {
                Ok(()) => s.mark_all_dirty(),
                Err(why) => chrome.status_note(format!("{}: {why}", o.name)),
            }
            return;
        }
        ImageTo::Bump(id) => s.load_bump(id, o.bytes).map(|()| None),
        ImageTo::Texture(id) => s.load_image(Some(id), &o.name, o.bytes),
        ImageTo::New => s.load_image(None, &o.name, o.bytes),
    };
    match done {
        Ok(tool) => {
            if let Some(tool) = tool {
                chrome.active_tool = tool;
            }
            chrome.panels.materials = true;
            chrome.panels.folded.remove("Materials");
            chrome.panels.texture_text = None;
            s.mark_all_dirty();
        }
        Err(why) => chrome.status_note(format!("{}: {why}", o.name)),
    }
}

pub(super) fn card(
    ui: &mut Ui,
    p: &mut Panels,
    data: &PanelData,
    pictures: &std::collections::BTreeMap<prism_doc::ImageId, egui::TextureId>,
    ops: &mut Vec<PanelOp>,
) {
    if !p.materials {
        return;
    }
    let pick = |ops: &mut Vec<PanelOp>, b: Brush| ops.push(PanelOp::Material(MaterialOp::Pick(b)));
    let r = SideCard::new("Materials")
        .subtitle(match data.materials.len() {
            0 => "Pick a colour to paint with".to_owned(),
            1 => "1 material in the model".to_owned(),
            n => format!("{n} materials in the model"),
        })
        .show(ui, p.folded.contains("Materials"), |ui| {
            caption(ui, "In Model");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing =
                    egui::vec2(size::ITEM_GAP * 2.0, size::ITEM_GAP * 2.0);
                let def = swatch(
                    ui,
                    theme::srgba(data.default_colour),
                    data.brush == Brush::Default,
                )
                .on_hover_text("Default");
                if def.clicked() {
                    pick(ops, Brush::Default);
                }
                for m in &data.materials {
                    let chosen = data.brush == Brush::Material(m.id);
                    // A textured material shows its image (part 5).
                    let resp = match m.image.as_ref().and_then(|i| pictures.get(i)) {
                        Some(t) => image_swatch(ui, *t, chosen),
                        None => swatch(ui, theme::srgba(m.srgba), chosen),
                    }
                    .on_hover_text(if m.used {
                        m.name.clone()
                    } else {
                        format!("{} (not used)", m.name)
                    });
                    if resp.clicked() {
                        pick(ops, Brush::Material(m.id));
                    }
                }
            });
            ui.add_space(size::MENU_PAD);
            caption(ui, "Colours");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing =
                    egui::vec2(size::ITEM_GAP * 2.0, size::ITEM_GAP * 2.0);
                for (i, (name, c)) in PALETTE.iter().enumerate() {
                    let resp = swatch(
                        ui,
                        theme::srgba([c[0], c[1], c[2], 255]),
                        data.brush == Brush::Palette(i),
                    )
                    .on_hover_text(*name);
                    if resp.clicked() {
                        pick(ops, Brush::Palette(i));
                    }
                }
            });
            ui.add_space(size::MENU_PAD);
            let chosen = match data.brush {
                Brush::Material(id) => data.materials.iter().find(|m| m.id == id),
                _ => None,
            };
            ui.horizontal_wrapped(|ui| {
                if ui.add(SoftButton::new("New").small()).clicked() {
                    ops.push(PanelOp::Material(MaterialOp::New));
                }
                if ui
                    .add(SoftButton::new("New from Image…").small())
                    .on_hover_text("A PNG or JPEG; you can also drop one on the window")
                    .clicked()
                {
                    ops.push(PanelOp::LoadImage(ImageTo::New));
                }
                if let Some(m) = chosen {
                    if ui.add(SoftButton::new("Duplicate").small()).clicked() {
                        ops.push(PanelOp::Material(MaterialOp::Duplicate(m.id)));
                    }
                    if ui
                        .add(SoftButton::new("Delete").small())
                        .on_hover_text("Faces using it go back to Default")
                        .clicked()
                    {
                        ops.push(PanelOp::Material(MaterialOp::Delete(m.id)));
                    }
                }
                let (mats, images) = data.purge;
                if mats + images > 0
                    && ui
                        .add(SoftButton::new(format!("Purge Unused ({})", mats + images)).small())
                        .on_hover_text(purge_text(mats, images))
                        .clicked()
                {
                    ops.push(PanelOp::Material(MaterialOp::Purge));
                }
            });
            if let Some(m) = chosen {
                edit(ui, p, m, ops);
            } else {
                p.material_name = None;
            }
        });
    if after_card(ui, &mut p.folded, "Materials", r) {
        p.materials = false;
    }
}

/// What Purge Unused removes, in words.
fn purge_text(mats: usize, images: usize) -> String {
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    match (mats, images) {
        (m, 0) => n(m, "material", "materials"),
        (0, i) => n(i, "image", "images"),
        (m, i) => format!(
            "{} and {}",
            n(m, "material", "materials"),
            n(i, "image", "images")
        ),
    }
}

/// The chosen material's name, colour, roughness and metalness.
fn edit(ui: &mut Ui, p: &mut Panels, m: &MaterialRow, ops: &mut Vec<PanelOp>) {
    ui.add_space(size::MENU_PAD);
    caption(ui, "Edit");
    let base = |m: &MaterialRow| m.material.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label("Name");
        let text = match &mut p.material_name {
            Some((id, t)) if *id == m.id => t,
            _ => {
                p.material_name = Some((m.id, m.name.clone()));
                &mut p.material_name.as_mut().expect("set").1
            }
        };
        let resp = field(ui, text, "Name", 160.0);
        if resp.lost_focus() && !text.trim().is_empty() && text.trim() != m.name {
            let mut x = base(m);
            x.name = text.trim().to_owned();
            ops.push(PanelOp::Material(MaterialOp::Edit(m.id, x)));
        }
    });
    // A texture replaces the colour.
    if m.texture.is_none() {
        ui.horizontal_wrapped(|ui| {
            ui.label("Colour");
            let mut rgb = [m.srgba[0], m.srgba[1], m.srgba[2]];
            if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                let mut x = base(m);
                let lin = prism_doc::Material::colour("", rgb).surface().base;
                let s = x.surface_mut();
                s.base = [lin[0], lin[1], lin[2], s.base[3]];
                ops.push(PanelOp::Material(MaterialOp::Edit(m.id, x)));
            }
            ui.label(
                RichText::new(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]))
                    .font(theme::mono())
                    .color(color::MUTED),
            );
        });
    }
    let mut opacity = f32::from(m.srgba[3]) / 255.0 * 100.0;
    caption(ui, &format!("Opacity {opacity:.0} %"));
    if ui
        .add(SoftSlider::new(&mut opacity, 0.0..=100.0, "Opacity").suffix(" %"))
        .changed()
    {
        let mut x = base(m);
        x.surface_mut().base[3] = (opacity / 100.0).clamp(0.0, 1.0);
        ops.push(PanelOp::Material(MaterialOp::Edit(m.id, x)));
    }
    texture(ui, p, m, ops);
    let s = m.material.surface();
    amount(ui, m, ops, "Roughness", s.roughness, 1.0, |s, x| {
        s.roughness = x
    });
    amount(ui, m, ops, "Metalness", s.metalness, 1.0, |s, x| {
        s.metalness = x
    });
    light(ui, m, ops);
    ui.label(
        RichText::new("Render > Render View shows all of these; the viewport shows the colour.")
            .color(color::MUTED),
    );
}

/// A named slider from 0 to `most` for one of a surface's amounts.
fn amount(
    ui: &mut Ui,
    m: &MaterialRow,
    ops: &mut Vec<PanelOp>,
    name: &str,
    now: f32,
    most: f32,
    set: impl FnOnce(&mut Principled, f32),
) {
    let mut x = now;
    caption(ui, &format!("{name} {x:.2}"));
    if ui.add(SoftSlider::new(&mut x, 0.0..=most, name)).changed() {
        change(m, ops, |s| set(s, (x * 100.0).round() / 100.0));
    }
}

/// Ask for the chosen material with its surface changed.
fn change(m: &MaterialRow, ops: &mut Vec<PanelOp>, set: impl FnOnce(&mut Principled)) {
    let mut x = m.material.clone();
    set(x.surface_mut());
    ops.push(PanelOp::Material(MaterialOp::Edit(m.id, x)));
}

/// Glass, glow, clear coat and bump: each one's further settings show once
/// it is used.
fn light(ui: &mut Ui, m: &MaterialRow, ops: &mut Vec<PanelOp>) {
    let s = m.material.surface();
    amount(ui, m, ops, "Glass", s.glass, 1.0, set_glass);
    if s.glass > 0.0 {
        caption(ui, "Roughness frosts it");
        let mut ior = s.ior;
        caption(ui, &format!("Bends light {ior:.2}"));
        if ui
            .add(SoftSlider::new(&mut ior, 1.0..=2.5, "Index of refraction"))
            .on_hover_text("Its index of refraction: water 1.33, glass 1.5, diamond 2.42")
            .changed()
        {
            change(m, ops, |s| s.ior = (ior * 100.0).round() / 100.0);
        }
    }
    // The slider runs with the root: fine at the dim end, up to 100.
    let mut glow = s.glow.max(0.0).sqrt();
    caption(ui, &format!("Glow {:.2}", s.glow));
    if ui
        .add(SoftSlider::new(&mut glow, 0.0..=10.0, "Glow"))
        .on_hover_text("1 is as bright as white in the sun; a lamp in a room needs 10 or more")
        .changed()
    {
        change(m, ops, |s| s.glow = (glow * glow * 100.0).round() / 100.0);
    }
    if s.glow > 0.0 {
        ui.horizontal_wrapped(|ui| {
            ui.label("Glow colour");
            let screen = |c: f32| (linear_to_srgb(c.clamp(0.0, 1.0)) * 255.0).round() as u8;
            let own = [m.srgba[0], m.srgba[1], m.srgba[2]];
            let mut rgb = s.emission.map_or(own, |c| c.map(screen));
            if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                change(m, ops, |s| {
                    s.emission = Some(rgb.map(|c| srgb_to_linear(f32::from(c) / 255.0)));
                });
            }
            if s.emission.is_some()
                && ui
                    .add(SoftButton::new("Its Own").small())
                    .on_hover_text("Glow in the material's own colour or image")
                    .clicked()
            {
                change(m, ops, |s| s.emission = None);
            }
        });
    }
    amount(ui, m, ops, "Clear coat", s.coat, 1.0, |s, x| s.coat = x);
    if s.coat > 0.0 {
        amount(
            ui,
            m,
            ops,
            "Coat roughness",
            s.coat_roughness,
            1.0,
            |s, x| s.coat_roughness = x,
        );
    }
    if m.texture.is_some() || m.bump_image.is_some() {
        amount(ui, m, ops, "Bump", s.bump, 1.0, |s, x| s.bump = x);
    }
    ui.horizontal_wrapped(|ui| {
        let own = m.bump_image.is_some();
        let label = if own {
            "Replace Bump Image…"
        } else {
            "Bump Image…"
        };
        if ui
            .add(SoftButton::new(label).small())
            .on_hover_text("A PNG or JPEG whose white parts stand out and black parts lie deep")
            .clicked()
        {
            ops.push(PanelOp::LoadImage(ImageTo::Bump(m.id)));
        }
        if own
            && ui
                .add(SoftButton::new("Remove Bump Image").small())
                .clicked()
        {
            ops.push(PanelOp::Material(MaterialOp::RemoveBump(m.id)));
        }
    });
}

/// Glass starts clear: raised from nothing, it takes the roughness away.
fn set_glass(s: &mut Principled, x: f32) {
    if s.glass == 0.0 && x > 0.0 {
        s.roughness = 0.0;
    }
    s.glass = x;
}

/// The chosen material's texture: load or replace its image, its size in
/// the model (the shape kept unless unlocked), or remove it.
fn texture(ui: &mut Ui, p: &mut Panels, m: &MaterialRow, ops: &mut Vec<PanelOp>) {
    ui.add_space(size::MENU_PAD);
    if m.texture.is_none() {
        caption(ui, "Texture: none");
        if ui
            .add(SoftButton::new("Load Image…").small())
            .on_hover_text("A PNG or JPEG, repeated to fill each face")
            .clicked()
        {
            ops.push(PanelOp::LoadImage(ImageTo::Texture(m.id)));
        }
    }
    // The bump image shares the texture's size, or has it alone.
    let Some(t) = m.texture.as_ref().or(m.bump_image.as_ref()) else {
        return;
    };
    let what = if m.texture.is_some() {
        "Texture"
    } else {
        "Bump image"
    };
    caption(
        ui,
        &format!("{what}: {} × {} pixels", t.pixels[0], t.pixels[1]),
    );
    let text = match &mut p.texture_text {
        Some((id, x)) if *id == m.id => x,
        _ => {
            p.texture_text = Some((m.id, t.size_text.clone()));
            &mut p.texture_text.as_mut().expect("set").1
        }
    };
    let mut typed = None;
    egui::Grid::new("texture size").show(ui, |ui| {
        for (k, label) in ["Width", "Height"].into_iter().enumerate() {
            ui.label(label);
            let resp = field(ui, &mut text[k], label, 120.0);
            if resp.lost_focus() && text[k].trim() != t.size_text[k] {
                typed = Some((k, text[k].clone()));
            }
            ui.end_row();
        }
    });
    if let Some((k, text)) = typed {
        ops.push(PanelOp::Material(MaterialOp::TextureSize {
            id: m.id,
            text,
            height: k == 1,
            keep_shape: !p.texture_free_shape,
        }));
        p.texture_text = None;
    } else if !ui.memory(|mem| mem.focused().is_some())
        && p.texture_text
            .as_ref()
            .is_some_and(|(_, x)| *x != t.size_text)
    {
        // The size changed elsewhere (undo, the other side): follow it.
        p.texture_text = None;
    }
    let mut keep = !p.texture_free_shape;
    if ui
        .add(prism_ui::widgets::SoftToggle::new(&mut keep, "Keep shape"))
        .changed()
    {
        p.texture_free_shape = !keep;
    }
    if m.texture.is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.add(SoftButton::new("Replace Image…").small()).clicked() {
            ops.push(PanelOp::LoadImage(ImageTo::Texture(m.id)));
        }
        if ui
            .add(SoftButton::new("Remove Texture").small())
            .on_hover_text("Back to its colour")
            .clicked()
        {
            ops.push(PanelOp::Material(MaterialOp::RemoveTexture(m.id)));
        }
    });
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(color::MUTED));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Glass starts clear, and roughness set after that stays.
    #[test]
    fn glass_starts_clear() {
        let mut s = Principled::default();
        assert!(s.roughness > 0.0);
        set_glass(&mut s, 0.4);
        assert_eq!((s.glass, s.roughness), (0.4, 0.0));
        s.roughness = 0.3;
        set_glass(&mut s, 0.9);
        assert_eq!(s.roughness, 0.3);
    }
}
