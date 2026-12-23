//! The Paint window's swatches (brief 70 part 2): whole materials that
//! belong to the app, not to a document. Kept in the settings folder, and
//! exported and imported as one file with the images they use.

use std::collections::BTreeMap;

use prism_doc::material::PALETTE;
use prism_doc::{Image, Material};
use serde::{Deserialize, Serialize};

/// A swatch set's file extension.
pub const EXT: &str = "swatches";
const SAVED: &str = "swatches.json";

/// A material, and the images it uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub material: Material,
    pub images: Vec<Image>,
}

impl Swatch {
    pub fn plain(material: Material) -> Swatch {
        Swatch {
            material,
            images: Vec::new(),
        }
    }
}

/// The file: the materials, and each image once, by its id, its bytes in
/// hex.
#[derive(Serialize, Deserialize)]
struct Saved {
    prism_swatches: u32,
    materials: Vec<Material>,
    #[serde(default)]
    images: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Swatches {
    pub list: Vec<Swatch>,
}

impl Default for Swatches {
    /// The colours to start with, then a few to show what else there is.
    fn default() -> Self {
        let made = |name: &str, c: [u8; 3], set: &dyn Fn(&mut prism_doc::material::Principled)| {
            let mut m = Material::colour(name, c);
            set(m.surface_mut());
            Swatch::plain(m)
        };
        let mut list: Vec<Swatch> = PALETTE
            .iter()
            .map(|(name, c)| Swatch::plain(Material::colour(name, *c)))
            .collect();
        list.extend([
            made("Gold", [0xf2, 0xc0, 0x63], &|s| {
                s.metalness = 1.0;
                s.roughness = 0.2;
            }),
            made("Hammered Copper", [0xe0, 0x8f, 0x6d], &|s| {
                s.metalness = 1.0;
                s.roughness = 0.3;
                s.grain = 0.7;
            }),
            made("Clear Glass", [0xf2, 0xfb, 0xfa], &|s| {
                s.glass = 1.0;
                s.roughness = 0.0;
            }),
            made("Beetle", [0x1d, 0x3a, 0x4a], &|s| {
                s.metalness = 1.0;
                s.roughness = 0.2;
                s.film = 1.0;
                s.film_shift = 0.45;
            }),
            made("Warm Lamp", [0xff, 0xb4, 0x5a], &|s| s.glow = 4.0),
        ]);
        Swatches { list }
    }
}

impl Swatches {
    /// The saved ones, or those to start with.
    pub fn load() -> Swatches {
        crate::storage::load_named(SAVED)
            .and_then(|t| match read(&t) {
                Ok(list) => Some(Swatches { list }),
                Err(e) => {
                    log::warn!("could not read the swatches: {e}");
                    None
                }
            })
            .unwrap_or_default()
    }

    pub fn save(&self) {
        crate::storage::save_named(SAVED, &self.text());
    }

    /// The whole set as a file.
    pub fn text(&self) -> String {
        let images = self
            .list
            .iter()
            .flat_map(|s| &s.images)
            .map(|i| (i.id().0, hex(&i.bytes)))
            .collect();
        let saved = Saved {
            prism_swatches: 1,
            materials: self.list.iter().map(|s| s.material.clone()).collect(),
            images,
        };
        serde_json::to_string(&saved).unwrap_or_default()
    }

    /// Add the swatches of a file that are not here yet. How many.
    pub fn import(&mut self, bytes: &[u8]) -> Result<usize, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| NOT_SWATCHES.to_owned())?;
        let before = self.list.len();
        for s in read(text)? {
            if !self.list.contains(&s) {
                self.list.push(s);
            }
        }
        Ok(self.list.len() - before)
    }
}

const NOT_SWATCHES: &str = "that is not a set of Prism swatches";

fn read(text: &str) -> Result<Vec<Swatch>, String> {
    let saved: Saved = serde_json::from_str(text).map_err(|_| NOT_SWATCHES.to_owned())?;
    let mut images = BTreeMap::new();
    for (id, h) in &saved.images {
        let image = unhex(h).and_then(|b| Image::read(b).ok());
        let image = image.ok_or("one of its images cannot be read")?;
        images.insert(id.clone(), image);
    }
    Ok(saved
        .materials
        .into_iter()
        .filter(|m| !m.nodes.is_empty())
        .map(|mut material| {
            // An image the file lacks is left out.
            let has = |t: &prism_doc::Texture| images.contains_key(&t.image.0);
            material.texture = material.texture.filter(has);
            material.bump_image = material.bump_image.filter(has);
            let mut own: Vec<Image> = Vec::new();
            for i in material.images().filter_map(|i| images.get(&i.0)) {
                if !own.contains(i) {
                    own.push(i.clone());
                }
            }
            Swatch {
                material,
                images: own,
            }
        })
        .collect())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let (pairs, rest) = s.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let digit = |c: u8| char::from(c).to_digit(16);
    pairs
        .iter()
        .map(|[a, b]| Some((digit(*a)? * 16 + digit(*b)?) as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A set written and read again is the same, images too, and importing
    /// it twice adds nothing the second time.
    #[test]
    fn a_set_goes_to_a_file_and_back() {
        let image = Image::from_rgb(2, 1, &[255, 0, 0, 0, 0, 255]).expect("an image");
        let mut m = Material::colour("Tiles", [200, 90, 40]);
        m.texture = Some(prism_doc::Texture::of(&image));
        let mut set = Swatches::default();
        set.list.push(Swatch {
            material: m,
            images: vec![image],
        });
        let text = set.text();
        assert_eq!(read(&text).expect("reads"), set.list);
        let mut other = Swatches::default();
        assert_eq!(other.import(text.as_bytes()), Ok(1));
        assert_eq!(other, set);
        assert_eq!(other.import(text.as_bytes()), Ok(0));
    }

    #[test]
    fn a_file_that_is_no_set_is_refused_and_changes_nothing() {
        let mut set = Swatches::default();
        for bad in [&b"{}"[..], b"\xff\xfe", b"not json"] {
            assert!(set.import(bad).is_err());
        }
        let broken = r#"{"prism_swatches":1,"materials":[],"images":{"a":"zz"}}"#;
        assert!(set.import(broken.as_bytes()).is_err());
        assert_eq!(set, Swatches::default());
    }
}
