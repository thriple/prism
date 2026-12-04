//! The components library in the app (brief 62 part C): which folders it
//! reads, listing them, the files opened on the web, and Save as Component.
//!
//! Files are read only through `prism_file::read` (`prism_file::library`):
//! nothing in them runs.

use std::sync::Arc;

use prism_doc::Assembly;
use prism_file::library::{LibraryFile, file_name};

/// Where the extra folders (Preferences) are saved.
const FOLDERS: &str = "library.json";

/// One component the Library tab lists, by its place in [`Library::all`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryRow {
    /// The file's name, and why it did not open.
    pub file: String,
    pub error: Option<String>,
    /// Its components: their keys and names.
    pub components: Vec<(usize, String)>,
}

/// The library as last listed.
#[derive(Default)]
pub struct Library {
    /// The files of the folders (native) or opened this session (web).
    pub files: Vec<LibraryFile>,
    /// Whether the folders were read since the window opened.
    pub listed: bool,
    /// Counts each new listing, so pictures are drawn again.
    pub generation: u64,
    /// Files as last read: a listing reads only those that changed.
    #[cfg(not(target_arch = "wasm32"))]
    cache: prism_file::library::ScanCache,
}

impl Library {
    /// Every component in order, keyed by its place in this list.
    pub fn all(&self) -> Vec<&prism_file::library::LibraryComponent> {
        self.files
            .iter()
            .filter_map(|f| f.components.as_ref().ok())
            .flatten()
            .collect()
    }

    /// The component with key `k`, as a clip to place.
    pub fn clip(&self, k: usize) -> Option<Arc<Assembly>> {
        self.all().get(k).map(|c| Arc::new(c.clip.clone()))
    }

    /// What the window shows.
    pub fn rows(&self) -> Vec<LibraryRow> {
        let mut k = 0;
        self.files
            .iter()
            .map(|f| {
                let (error, components) = match &f.components {
                    Ok(cs) => (
                        None,
                        cs.iter()
                            .map(|c| {
                                k += 1;
                                (k - 1, c.name.clone())
                            })
                            .collect(),
                    ),
                    Err(e) => (Some(e.clone()), Vec::new()),
                };
                LibraryRow {
                    file: f.name.clone(),
                    error,
                    components,
                }
            })
            .collect()
    }

    /// Read the folders again (native). The default folder is made if it
    /// is not there yet.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn list(&mut self) {
        let cache = &mut self.cache;
        self.files = folders().iter().flat_map(|d| cache.scan(d)).collect();
        self.listed = true;
        self.generation += 1;
    }

    /// The web has no folders: what was opened stays listed.
    #[cfg(target_arch = "wasm32")]
    pub fn list(&mut self) {
        self.listed = true;
    }

    /// A `.prism` file the user opened for the library (the web's way in;
    /// native builds can use it too): listed until the app closes, first.
    pub fn add_opened(&mut self, name: &str, bytes: &[u8]) {
        self.files.retain(|f| f.path != name);
        self.files.insert(0, prism_file::library::file(name, bytes));
        self.generation += 1;
    }
}

/// The extra folders chosen in Preferences.
pub fn extra_folders() -> Vec<String> {
    crate::storage::load_named(FOLDERS)
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn set_extra_folders(list: &[String]) {
    if let Ok(t) = serde_json::to_string_pretty(list) {
        crate::storage::save_named(FOLDERS, &t);
    }
}

/// The user's own library folder: `Documents/Prism/Components`.
#[cfg(not(target_arch = "wasm32"))]
pub fn default_folder() -> Option<std::path::PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)?;
    Some(home.join("Documents").join("Prism").join("Components"))
}

/// Every folder the library reads: the user's own (made on first use),
/// then the extra ones.
#[cfg(not(target_arch = "wasm32"))]
pub fn folders() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Some(d) = default_folder() {
        if let Err(e) = std::fs::create_dir_all(&d) {
            log::warn!("could not make the library folder: {e}");
        }
        out.push(d);
    }
    for f in extra_folders() {
        let p = std::path::PathBuf::from(f);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Ask for a folder to add to the library.
#[cfg(not(target_arch = "wasm32"))]
pub fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|p| p.display().to_string())
}

/// A free path for `name` in `dir`: `Window.prism`, else `Window 2.prism`…
#[cfg(not(target_arch = "wasm32"))]
fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = dir.join(file_name(name));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(file_name(&format!("{name} {n}"))))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Save as Component: the file's bytes written into the user's library
/// folder (native) or downloaded (web). Returns where it went.
pub fn save_component(name: &str, bytes: &[u8]) -> Result<String, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = default_folder().ok_or("no home folder")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = free_path(&dir, name);
        crate::doc_files::save_atomic(&path, bytes)?;
        Ok(path.display().to_string())
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::mesh_files::save(&file_name(name), "prism", bytes)
            .map(|w| w.unwrap_or_else(|| "your downloads".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_key_components_in_order_and_show_broken_files() {
        let mut lib = Library::default();
        lib.add_opened("broken.prism", b"nope");
        let rows = lib.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].file, "broken");
        assert!(rows[0].error.is_some());
        assert!(lib.all().is_empty());
        assert!(lib.clip(0).is_none());
    }

    /// The web's way in: a file opened for the library lists its
    /// components, and the first can be placed.
    #[test]
    fn an_opened_file_lists_its_components() {
        use prism_doc::{Command, Document};
        let mut d = Document::new();
        d.run(Command::Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
            z: 0.0,
        });
        let m = d.model();
        let selection = prism_ops::Selection {
            faces: m.faces().map(|(id, _)| id).collect(),
            edges: m.edges().map(|(id, _)| id).collect(),
            ..Default::default()
        };
        let w = d.assembly().next_instance();
        d.run(Command::MakeComponent {
            selection,
            instances: Default::default(),
            name: "Tile".into(),
        });
        let def = d.assembly().context_def(&[w]).unwrap();
        let bytes =
            prism_file::library::component_file(d.assembly(), def, &Default::default(), "test")
                .unwrap();
        let mut lib = Library::default();
        lib.add_opened("tiles.prism", &bytes);
        let rows = lib.rows();
        assert_eq!(rows[0].file, "tiles");
        assert_eq!(rows[0].components, vec![(0, "Tile".to_owned())]);
        assert!(lib.clip(0).is_some());
        assert_eq!(lib.generation, 1);
    }
}
