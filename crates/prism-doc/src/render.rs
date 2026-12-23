//! How the Render View makes its picture (brief 69 part 5): kept with the
//! document, changed like the rest of it.

use prism_math::DVec3;
use serde::{Deserialize, Serialize};

/// How light becomes the picture's colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// Colours as in the viewport, until they are nearly white.
    #[default]
    Neutral,
    /// Soft in the lights and the darks, like film (AgX).
    Film,
    /// As they are; too bright is white.
    Plain,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Neutral, Look::Film, Look::Plain];

    pub fn name(self) -> &'static str {
        match self {
            Look::Neutral => "Neutral",
            Look::Film => "Film",
            Look::Plain => "Plain",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderSettings {
    /// Samples each pixel gets before the picture is done.
    pub samples: u32,
    /// How often light may bounce between faces.
    pub bounces: u32,
    /// How strongly the denoiser evens out grain (0 to 1).
    pub smooth: f32,
    /// Brighter or darker, in stops: 1 more is twice the light.
    pub exposure: f32,
    /// Cooler (-1) or warmer (1).
    pub warmth: f32,
    pub look: Look,
    /// How wide a point far behind the focus is smeared, as a part of the
    /// picture's height. 0: all is sharp.
    pub blur: f32,
    /// What is sharp (`None`: what the camera turns about).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<DVec3>,
    /// Everything in plain grey, to see its form.
    pub clay: bool,
    /// Render Image: the picture's longer side in pixels, its own samples,
    /// and the most minutes it may take (0: no limit).
    pub size: u32,
    pub final_samples: u32,
    pub limit: f32,
}

impl Default for RenderSettings {
    fn default() -> Self {
        RenderSettings {
            samples: 512,
            bounces: 8,
            smooth: 1.0,
            exposure: 0.0,
            warmth: 0.0,
            look: Look::Neutral,
            blur: 0.0,
            focus: None,
            clay: false,
            size: 1920,
            final_samples: 1000,
            limit: 0.0,
        }
    }
}

/// The most samples (the tracer counts them in 12 bits), bounces, stops
/// either way, and blur.
pub const MOST_SAMPLES: u32 = 4000;
pub const MOST_BOUNCES: u32 = 32;
pub const MOST_EXPOSURE: f32 = 5.0;
pub const MOST_BLUR: f32 = 0.25;
/// The longer side of a rendered image, and its time limit in minutes.
pub const SIZES: std::ops::RangeInclusive<u32> = 16..=16384;
pub const MOST_MINUTES: f32 = 10_000.0;

/// Samples and bounces that go together.
pub const PRESETS: [(&str, u32, u32); 3] =
    [("Draft", 64, 4), ("Preview", 512, 8), ("High", 2000, 16)];

impl RenderSettings {
    pub fn sound(&self) -> bool {
        (1..=MOST_SAMPLES).contains(&self.samples)
            && (1..=MOST_BOUNCES).contains(&self.bounces)
            && (0.0..=1.0).contains(&self.smooth)
            && (-MOST_EXPOSURE..=MOST_EXPOSURE).contains(&self.exposure)
            && (-1.0..=1.0).contains(&self.warmth)
            && (0.0..=MOST_BLUR).contains(&self.blur)
            && SIZES.contains(&self.size)
            && (1..=MOST_SAMPLES).contains(&self.final_samples)
            && (0.0..=MOST_MINUTES).contains(&self.limit)
            && self.focus.is_none_or(|p| p.is_finite())
    }

    /// What light is multiplied by, for the exposure and warmth. Warmth
    /// leaves the brightness of white as it is.
    pub fn gain(&self) -> [f32; 3] {
        let tint = [0.5 * self.warmth, 0.0, -0.5 * self.warmth].map(f32::exp2);
        let white = tint[0] * 0.2126 + tint[1] * 0.7152 + tint[2] * 0.0722;
        tint.map(|c| c / white * self.exposure.exp2())
    }
}
