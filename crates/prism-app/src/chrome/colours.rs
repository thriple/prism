//! The Paint window's colour models: RGB to and from HSB and CMYK (the
//! plain sums, not a print profile), and the numbers its sliders show.

/// How the colour is mixed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Model {
    #[default]
    Hsb,
    Rgb,
    Cmyk,
}

impl Model {
    pub const ALL: [(Model, &'static str); 3] = [
        (Model::Hsb, "HSB"),
        (Model::Rgb, "RGB"),
        (Model::Cmyk, "CMYK"),
    ];

    /// Each number's name and most.
    pub fn parts(self) -> &'static [(&'static str, f32)] {
        match self {
            Model::Hsb => &[("Hue", 360.0), ("Saturation", 100.0), ("Brightness", 100.0)],
            Model::Rgb => &[("Red", 255.0), ("Green", 255.0), ("Blue", 255.0)],
            Model::Cmyk => &[
                ("Cyan", 100.0),
                ("Magenta", 100.0),
                ("Yellow", 100.0),
                ("Black", 100.0),
            ],
        }
    }
}

/// The sliders' numbers. Kept while the colour stays the one they made, so
/// a grey does not lose its hue, nor black everything.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dials {
    rgb: [u8; 3],
    hsb: [f32; 3],
    cmyk: [f32; 4],
}

impl Dials {
    /// Follow a colour changed elsewhere.
    pub fn follow(&mut self, rgb: [u8; 3]) {
        if rgb == self.rgb {
            return;
        }
        self.rgb = rgb;
        let new = to_hsb(rgb);
        self.hsb = match new {
            [_, _, 0.0] => [self.hsb[0], self.hsb[1], 0.0],
            [_, 0.0, b] => [self.hsb[0], 0.0, b],
            _ => new,
        };
        self.cmyk = to_cmyk(rgb);
    }

    pub fn get(&self, m: Model) -> [f32; 4] {
        let [h, s, b] = self.hsb;
        let [r, g, l] = self.rgb.map(f32::from);
        match m {
            Model::Hsb => [h, s, b, 0.0],
            Model::Rgb => [r, g, l, 0.0],
            Model::Cmyk => self.cmyk,
        }
    }

    /// Set one model's numbers; the others follow.
    pub fn set(&mut self, m: Model, v: [f32; 4]) -> [u8; 3] {
        let rgb = colour(m, v);
        self.follow(rgb);
        match m {
            Model::Hsb => self.hsb = [v[0], v[1], v[2]],
            Model::Rgb => {}
            Model::Cmyk => self.cmyk = v,
        }
        rgb
    }
}

pub fn colour(m: Model, v: [f32; 4]) -> [u8; 3] {
    let byte = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    match m {
        Model::Hsb => {
            let (s, b) = (v[1] / 100.0, v[2] / 100.0);
            [5.0, 3.0, 1.0].map(|n: f32| {
                let k = (n + v[0] / 60.0) % 6.0;
                byte(255.0 * (b - b * s * k.min(4.0 - k).clamp(0.0, 1.0)))
            })
        }
        Model::Rgb => [v[0], v[1], v[2]].map(byte),
        Model::Cmyk => {
            [v[0], v[1], v[2]].map(|x| byte(255.0 * (1.0 - x / 100.0) * (1.0 - v[3] / 100.0)))
        }
    }
}

fn to_hsb(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    let top = r.max(g).max(b);
    let d = top - r.min(g).min(b);
    let h = if d == 0.0 {
        0.0
    } else if top == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if top == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let s = if top > 0.0 { d / top } else { 0.0 };
    [h * 60.0, s * 100.0, top * 100.0]
}

fn to_cmyk(rgb: [u8; 3]) -> [f32; 4] {
    let c = rgb.map(|c| f32::from(c) / 255.0);
    let top = c[0].max(c[1]).max(c[2]);
    if top == 0.0 {
        return [0.0, 0.0, 0.0, 100.0];
    }
    let [a, b, d] = c.map(|x| (1.0 - x / top) * 100.0);
    [a, b, d, (1.0 - top) * 100.0]
}

/// `#rrggbb` (the `#` may be left out), or its short form `#rgb`.
pub fn from_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    let d: Vec<u8> = t
        .chars()
        .map(|c| c.to_digit(16).map(|x| x as u8))
        .collect::<Option<_>>()?;
    match d[..] {
        [r, g, b] => Some([r * 17, g * 17, b * 17]),
        [a, b, c, d, e, f] => Some([a * 16 + b, c * 16 + d, e * 16 + f]),
        _ => None,
    }
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_gives_the_colour_back() {
        let some = [0u8, 1, 37, 64, 128, 200, 254, 255];
        for r in some {
            for g in some {
                for b in some {
                    let rgb = [r, g, b];
                    let mut d = Dials::default();
                    d.follow([9, 9, 9]);
                    d.follow(rgb);
                    for (m, _) in Model::ALL {
                        assert_eq!(colour(m, d.get(m)), rgb, "{m:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn known_colours_have_their_known_numbers() {
        let mut d = Dials::default();
        d.follow([51, 102, 204]);
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        assert!(near(d.get(Model::Hsb), [220.0, 75.0, 80.0, 0.0]));
        assert!(near(d.get(Model::Cmyk), [75.0, 50.0, 0.0, 20.0]));
    }

    /// Sliding the saturation or brightness to nothing and back keeps the
    /// hue.
    #[test]
    fn a_grey_keeps_its_hue() {
        let mut d = Dials::default();
        d.follow([51, 102, 204]);
        for v in [[220.0, 0.0, 80.0, 0.0], [220.0, 75.0, 0.0, 0.0]] {
            let rgb = d.set(Model::Hsb, v);
            d.follow(rgb);
            assert_eq!(d.get(Model::Hsb), v);
        }
    }

    #[test]
    fn hex_codes_are_read() {
        assert_eq!(from_hex(" #3d8C8a "), Some([0x3d, 0x8c, 0x8a]));
        assert_eq!(from_hex("f80"), Some([0xff, 0x88, 0]));
        assert_eq!(hex([0x3d, 0x8c, 0x8a]), "#3d8c8a");
        for bad in ["", "#12345", "red", "#gggggg"] {
            assert_eq!(from_hex(bad), None);
        }
    }
}
