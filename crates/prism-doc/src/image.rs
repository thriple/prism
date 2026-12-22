//! Texture images (Basic Materials part 2, brief 28). An image is kept
//! once in the document, named by its content (the start of its SHA-256),
//! as the PNG or JPEG bytes it was loaded from; the file stores those bytes
//! as they are. Decoding is pure: the same bytes give the same pixels.

use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// An image's name: the first 16 bytes of its SHA-256, in hex.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ImageId(pub String);

/// The formats Prism reads (brief 28: PNG and JPEG).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageKind {
    Png,
    Jpeg,
}

impl ImageKind {
    /// The file extension for it.
    pub fn extension(self) -> &'static str {
        match self {
            ImageKind::Png => "png",
            ImageKind::Jpeg => "jpg",
        }
    }
}

/// Said when bytes are not a PNG or JPEG Prism can read.
pub const NOT_AN_IMAGE: &str = "That is not a PNG or JPEG image Prism can read.";

/// The largest side kept for the viewport (WebGL2's limit); the file keeps
/// the original.
pub const VIEWPORT_MAX: u32 = 2048;

/// An image as loaded: its bytes, format and size in pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub kind: ImageKind,
    pub width: u32,
    pub height: u32,
    pub bytes: Arc<Vec<u8>>,
    /// Its pixels for the viewport, decoded once when first asked for.
    #[serde(skip)]
    pub cache: Decoded,
}

/// An image's pixels for the viewport, decoded on first use and shared by
/// every copy of the image (so building the scene again costs nothing).
#[derive(Clone, Debug, Default)]
pub struct Decoded(Arc<OnceLock<Option<Pixels>>>);

/// Pixels ready for the viewport: at most [`VIEWPORT_MAX`] on a side.
#[derive(Clone, Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// sRGB with straight alpha, row by row from the top.
    pub rgba: Arc<Vec<u8>>,
    /// The average colour, sRGB with alpha.
    pub average: [u8; 4],
    /// Whether any pixel is see-through (then faces wearing it are drawn
    /// with the see-through ones).
    pub clear: bool,
}

impl PartialEq for Decoded {
    /// A cache: it never makes two images differ.
    fn eq(&self, _: &Decoded) -> bool {
        true
    }
}

impl Image {
    /// Read PNG or JPEG bytes (the size is checked by decoding them).
    pub fn read(bytes: Vec<u8>) -> Result<Image, &'static str> {
        let kind = match image::guess_format(&bytes) {
            Ok(image::ImageFormat::Png) => ImageKind::Png,
            Ok(image::ImageFormat::Jpeg) => ImageKind::Jpeg,
            _ => return Err(NOT_AN_IMAGE),
        };
        let img = decode(&bytes, kind).ok_or(NOT_AN_IMAGE)?;
        if img.width() == 0 || img.height() == 0 {
            return Err(NOT_AN_IMAGE);
        }
        Ok(Image {
            kind,
            width: img.width(),
            height: img.height(),
            bytes: Arc::new(bytes),
            cache: Decoded::default(),
        })
    }

    /// An 8-bit RGB picture, rows from the top, as a PNG image (a baked
    /// normal map, brief 57). None if the sizes do not match.
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Option<Image> {
        use image::ImageEncoder;
        if rgb.len() != (width as usize) * (height as usize) * 3 || width == 0 || height == 0 {
            return None;
        }
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(rgb, width, height, image::ExtendedColorType::Rgb8)
            .ok()?;
        Image::read(bytes).ok()
    }

    /// The normal map of its relief (tangent space, green up): white is
    /// high, `depth` above black, over one copy of `size` (metres). At most
    /// [`VIEWPORT_MAX`] on a side.
    pub fn normal_map(&self, size: [f64; 2], depth: f64) -> Option<Image> {
        let px = self.viewport()?;
        let (w, h) = (px.width as usize, px.height as usize);
        let high = |x: usize, y: usize| {
            let p = &px.rgba[(y % h * w + x % w) * 4..];
            (f64::from(p[0]) * 0.2126 + f64::from(p[1]) * 0.7152 + f64::from(p[2]) * 0.0722) / 255.0
        };
        let per = [w as f64 / size[0], h as f64 / size[1]].map(|n| n * 0.5 * depth);
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let across = (high(x + 1, y) - high(x + w - 1, y)) * per[0];
                // Rows run down, and v up.
                let up = (high(x, y + h - 1) - high(x, y + 1)) * per[1];
                let n = prism_math::DVec3::new(-across, -up, 1.0).normalize();
                rgb.extend(
                    n.to_array()
                        .map(|c| ((c * 0.5 + 0.5) * 255.0).round() as u8),
                );
            }
        }
        Image::from_rgb(px.width, px.height, &rgb)
    }

    /// Its name: the same bytes always give the same id.
    pub fn id(&self) -> ImageId {
        id_of(&self.bytes)
    }

    /// Its pixels as RGBA, at most `max` pixels on a side (downscaled,
    /// keeping its shape). None if the bytes no longer decode.
    pub fn rgba(&self, max: u32) -> Option<(u32, u32, Vec<u8>)> {
        let mut img = decode(&self.bytes, self.kind)?;
        if img.width() > max || img.height() > max {
            img = img.resize(max, max, image::imageops::FilterType::Triangle);
        }
        let rgba = img.to_rgba8();
        Some((rgba.width(), rgba.height(), rgba.into_raw()))
    }

    /// Its pixels for the viewport (decoded the first time only). None if
    /// the bytes no longer decode.
    pub fn viewport(&self) -> Option<&Pixels> {
        self.cache
            .0
            .get_or_init(|| {
                let (width, height, rgba) = self.rgba(VIEWPORT_MAX)?;
                let average = average_of(&rgba);
                let clear = rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
                Some(Pixels {
                    width,
                    height,
                    rgba: Arc::new(rgba),
                    average,
                    clear,
                })
            })
            .as_ref()
    }

    /// A square picture of it, `side` pixels a side, cut from its middle
    /// (the Materials window's swatches). sRGB with straight alpha.
    pub fn thumbnail(&self, side: u32) -> Option<Vec<u8>> {
        let side = side.max(1);
        let img = decode(&self.bytes, self.kind)?.resize_to_fill(
            side,
            side,
            image::imageops::FilterType::Triangle,
        );
        Some(img.to_rgba8().into_raw())
    }

    /// Its average colour, sRGB with alpha (what the Shaded style without
    /// textures draws).
    pub fn average(&self) -> Option<[u8; 4]> {
        let (_, _, px) = self.rgba(64)?;
        Some(average_of(&px))
    }
}

fn average_of(px: &[u8]) -> [u8; 4] {
    let n = (px.len() / 4).max(1) as u64;
    let mut sum = [0u64; 4];
    for p in px.as_chunks::<4>().0 {
        for (s, c) in sum.iter_mut().zip(p) {
            *s += u64::from(*c);
        }
    }
    sum.map(|s| u8::try_from(s / n).unwrap_or(255))
}

/// The id bytes would have.
pub fn id_of(bytes: &[u8]) -> ImageId {
    let hash = Sha256::digest(bytes);
    ImageId(hash[..16].iter().map(|b| format!("{b:02x}")).collect())
}

fn decode(bytes: &[u8], kind: ImageKind) -> Option<image::DynamicImage> {
    let format = match kind {
        ImageKind::Png => image::ImageFormat::Png,
        ImageKind::Jpeg => image::ImageFormat::Jpeg,
    };
    image::load_from_memory_with_format(bytes, format).ok()
}

/// A material's base-colour texture: the image, and how big one copy of it
/// is in the model (metres, width along u and height along v). It repeats
/// to fill each face.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub image: ImageId,
    pub size: [f64; 2],
}

impl Texture {
    /// A texture one metre wide, its height keeping the image's shape.
    pub fn of(image: &Image) -> Texture {
        Texture {
            image: image.id(),
            size: [1.0, f64::from(image.height) / f64::from(image.width)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny PNG made in memory.
    pub(crate) fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        out.into_inner()
    }

    #[test]
    fn an_image_reads_its_size_and_is_named_by_its_bytes() {
        let bytes = png(4, 2, [200, 100, 50, 255]);
        let a = Image::read(bytes.clone()).expect("a png");
        assert_eq!((a.kind, a.width, a.height), (ImageKind::Png, 4, 2));
        assert_eq!(a.id(), Image::read(bytes).unwrap().id());
        assert_ne!(a.id(), Image::read(png(4, 2, [0, 0, 0, 255])).unwrap().id());
        assert_eq!(a.id().0.len(), 32);
        assert_eq!(a.average(), Some([200, 100, 50, 255]));
        assert_eq!(Texture::of(&a).size, [1.0, 0.5]);
        assert_eq!(Image::read(b"not an image".to_vec()), Err(NOT_AN_IMAGE));
    }

    /// A ramp up to the right leans every normal left, and none up or down.
    #[test]
    fn a_normal_map_leans_down_the_slope() {
        let img = image::RgbaImage::from_fn(8, 4, |x, _| {
            let c = (x * 30) as u8;
            image::Rgba([c, c, c, 255])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        let n = Image::read(out.into_inner())
            .unwrap()
            .normal_map([1.0, 0.5], 0.1)
            .unwrap();
        let px = n.viewport().unwrap();
        let mid = &px.rgba[(8 + 3) * 4..][..3];
        assert!(
            mid[0] < 125 && (127..=128).contains(&mid[1]) && mid[2] > 240,
            "{mid:?}"
        );
    }

    #[test]
    fn a_thumbnail_is_square_and_cut_from_the_middle() {
        // Wide: red on the left and right quarters, blue in the middle.
        let mut img = image::RgbaImage::from_pixel(40, 10, image::Rgba([0, 0, 255, 255]));
        for x in (0..10).chain(30..40) {
            for y in 0..10 {
                img.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        let a = Image::read(out.into_inner()).unwrap();
        let t = a.thumbnail(8).expect("decodes");
        assert_eq!(t.len(), 8 * 8 * 4);
        assert!(
            t.chunks(4).all(|p| p[2] > 200 && p[0] < 60),
            "only the blue middle shows"
        );
    }

    #[test]
    fn a_big_image_is_downscaled_for_the_viewport() {
        let a = Image::read(png(3000, 1500, [1, 2, 3, 255])).unwrap();
        let (w, h, px) = a.rgba(VIEWPORT_MAX).unwrap();
        assert_eq!((w, h), (2048, 1024));
        assert_eq!(px.len(), (w * h * 4) as usize);
        assert_eq!((a.width, a.height), (3000, 1500), "the original is kept");
        let p = a.viewport().expect("decodes");
        assert_eq!((p.width, p.height, p.clear), (2048, 1024, false));
        assert!(
            std::ptr::eq(p, a.clone().viewport().unwrap()),
            "decoded once"
        );
    }
}
