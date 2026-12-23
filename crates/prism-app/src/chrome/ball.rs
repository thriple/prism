//! A small lit ball showing a material (the Paint window's result and
//! swatches): drawn on the processor, once for each material and size. It
//! is a picture of the material's settings, not a render.

use std::collections::HashMap;

use egui::{ColorImage, Context, TextureHandle, TextureId};
use prism_doc::Image;
use prism_doc::material::{Material, Principled, linear_to_srgb, srgb_to_linear};

/// The balls drawn so far.
#[derive(Default)]
pub struct Balls {
    drawn: HashMap<String, (TextureHandle, bool)>,
}

impl Balls {
    /// The ball of `m`, `px` pixels wide.
    pub fn of(&mut self, ctx: &Context, m: &Material, images: &[Image], px: usize) -> TextureId {
        let key = format!("{px} {:?} {:?}", m.surface(), m.texture);
        if let Some((t, used)) = self.drawn.get_mut(&key) {
            *used = true;
            return t.id();
        }
        let image = m
            .texture
            .as_ref()
            .and_then(|t| images.iter().find(|i| i.id() == t.image));
        let t = ctx.load_texture("ball", picture(&m.surface(), image, px), Default::default());
        let id = t.id();
        self.drawn.insert(key, (t, true));
        id
    }

    /// Let go of those not used since the last call.
    pub fn sweep(&mut self) {
        self.drawn.retain(|_, (_, used)| std::mem::take(used));
    }
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A fixed number from -0.5 to 0.5 for a whole place, and between them.
fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let at = |a: f32, b: f32| {
        let h = (a as i32 as u32)
            .wrapping_mul(0x9e37_79b1)
            .wrapping_add((b as i32 as u32).wrapping_mul(0x85eb_ca77));
        let h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        ((h ^ (h >> 13)) & 0xffff) as f32 / 65535.0 - 0.5
    };
    let (u, v) = (step(0.0, 1.0, x - i), step(0.0, 1.0, y - j));
    mix(
        mix(at(i, j), at(i + 1.0, j), u),
        mix(at(i, j + 1.0), at(i + 1.0, j + 1.0), u),
        v,
    )
}

/// The room around the ball seen that way (x right, y up, z to the eye):
/// dark below, light above, a big lamp and a small one. Blurred by `r`.
fn room(d: [f32; 3], r: f32) -> f32 {
    let w = 0.05 + r * 1.1;
    let big = -0.45 * d[0] + 0.68 * d[1] + 0.58 * d[2];
    let small = 0.88 * d[0] + 0.1 * d[1] + 0.46 * d[2];
    mix(0.07, 0.55, step(-w, w, d[1] + 0.12))
        + 2.3 * step(0.9 - w * 0.55, 0.93 + w * 0.18, big) / (1.0 + 7.0 * r)
        + 0.5 * step(0.88 - w * 0.4, 0.97 + w * 0.1, small) / (1.0 + 5.0 * r)
}

fn picture(s: &Principled, image: Option<&Image>, px: usize) -> ColorImage {
    let pixels = image.and_then(|i| i.viewport());
    let glow = (s.glow.max(0.0).sqrt() / 4.0).min(1.0);
    let lamp = s.emission.unwrap_or([s.base[0], s.base[1], s.base[2]]);
    let half = px as f32 * 0.5;
    // Room for the light around a glowing one.
    let radius = px as f32 * if glow > 0.0 { 0.39 } else { 0.47 };
    let grains = mix(12.0, 2.5, s.grain);
    let rough = s.roughness * s.roughness * 0.9 + s.roughness * 0.1;
    let mut out = vec![0u8; px * px * 4];
    for (i, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = ((i % px) as f32 + 0.5 - half) / radius;
        let y = -((i / px) as f32 + 0.5 - half) / radius;
        let q = x * x + y * y;
        let edge = (1.0 - q.sqrt()) * radius + 0.5;
        if edge <= 0.0 {
            if glow > 0.0 {
                let a = (1.0 - (q.sqrt() - 1.0) / 0.28).clamp(0.0, 1.0);
                for c in 0..3 {
                    pixel[c] = byte(mix(lamp[c], 1.0, 0.12));
                }
                pixel[3] = (255.0 * a * a * (0.35 + 0.55 * glow)) as u8;
            }
            continue;
        }
        let z = (1.0 - q).max(0.0).sqrt();
        let mut n = [x, y, z];
        if s.grain > 0.0 {
            // As in the renderer, deeper on a rougher surface.
            let deep = 0.25 + 1.1 * s.roughness;
            n[0] += deep * noise(x * grains + 9.0, y * grains);
            n[1] += deep * noise(x * grains, y * grains + 31.0);
        }
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let n = n.map(|c| c / len);
        let away = (1.0 - n[2]).clamp(0.0, 1.0);
        let back = [
            2.0 * n[2] * n[0],
            2.0 * n[2] * n[1],
            2.0 * n[2] * n[2] - 1.0,
        ];
        let shine = room(back, rough);
        let coat = s.coat * (0.04 + 0.96 * away.powi(5)) * room(back, s.coat_roughness * 0.6);
        let rim = away.powi(5) * (1.0 - s.roughness * 0.6);
        let film = prism_doc::material::film(n[2], s.film_shift);
        let lit = 0.16 + 0.95 * (-0.45 * n[0] + 0.68 * n[1] + 0.58 * n[2]).max(0.0);
        let own = match &pixels {
            Some(p) => {
                // The image wrapped once over the half seen.
                let at = |t: f32, w: u32| {
                    ((t.asin() / std::f32::consts::PI + 0.5) * w as f32).clamp(0.0, w as f32 - 1.0)
                        as usize
                };
                let k = at(-y.clamp(-1.0, 1.0), p.height) * p.width as usize
                    + at(x.clamp(-1.0, 1.0), p.width);
                [0, 1, 2].map(|c| srgb_to_linear(f32::from(p.rgba[k * 4 + c]) / 255.0))
            }
            None => [s.base[0], s.base[1], s.base[2]],
        };
        // Through glass: a checked cloth behind, upside down.
        let bend = 1.0 - (s.ior - 1.0) * 2.2 * (0.55 + 0.45 * q);
        let soft = 0.06 + s.roughness * 2.5;
        let cloth = step(-soft, soft, (x * bend * 5.2).sin() * (y * bend * 5.2).sin());
        let behind = mix(0.16, 0.75, cloth) * (1.0 - 0.45 * q * q);
        for c in 0..3 {
            // Reflected, with the film as the renderer has it, and the rest.
            let plain = mix(mix(0.04, own[c], s.metalness), 1.0, rim);
            let coloured = mix(film[c] * mix(0.35, 1.0, s.metalness), 1.0, rim);
            let f = mix(plain, coloured, s.film);
            let deep = mix(own[c] * lit, own[c] * behind, s.glass);
            let mut v = (1.0 - s.metalness) * (1.0 - f) * deep + f * shine * 1.2;
            v = v * (1.0 - coat.min(1.0)) + coat;
            if glow > 0.0 {
                v = v * 0.3 + lamp[c] * (0.55 + 0.5 * glow) + 0.22 * glow * n[2].powi(3);
            }
            pixel[c] = byte(v);
        }
        // See-through shows as such, but never vanishes.
        let solid = mix(s.base[3].max(0.25), 1.0, s.glass);
        pixel[3] = (255.0 * edge.min(1.0) * solid) as u8;
    }
    ColorImage::from_rgba_unmultiplied([px, px], &out)
}

fn byte(linear: f32) -> u8 {
    (linear_to_srgb(linear.clamp(0.0, 1.0)) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn middle(m: &Material) -> egui::Color32 {
        let p = picture(&m.surface(), None, 64);
        p.pixels[32 * 64 + 32]
    }

    /// Each kind of material shows as something else, in its own colour.
    #[test]
    fn the_ball_shows_the_material() {
        let paint = Material::colour("Red", [200, 40, 40]);
        let c = middle(&paint);
        assert!(c.r() > 2 * c.g() && c.a() == 255, "{c:?}");
        let p = picture(&paint.surface(), None, 64);
        assert_eq!(p.pixels[0].a(), 0, "nothing in the corner");
        let mut seen = vec![p.pixels];
        type Set = fn(&mut Principled);
        let kinds: [Set; 6] = [
            |s| s.metalness = 1.0,
            |s| s.glass = 1.0,
            |s| s.glow = 5.0,
            |s| s.film = 1.0,
            |s| s.grain = 0.6,
            |s| s.coat = 1.0,
        ];
        for set in kinds {
            let mut m = paint.clone();
            set(m.surface_mut());
            let p = picture(&m.surface(), None, 64).pixels;
            assert!(!seen.contains(&p));
            seen.push(p);
        }
    }
}
