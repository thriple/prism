//! The components library (brief 62 part C): the components found in the
//! `.prism` files of a folder, and one component written as a file of its
//! own (Save as Component).
//!
//! A library file is read only through [`crate::read`], like any document:
//! nothing in it runs. A file that does not open is listed with the reason.

use prism_doc::{Assembly, DefId};
use prism_topo::Model;

use crate::{Contents, FileError, Settings, read, write};

/// The file extension a library looks for.
pub const EXTENSION: &str = "prism";

/// One component a library file offers.
#[derive(Clone, Debug)]
pub struct LibraryComponent {
    pub name: String,
    /// The component on its own, ready to paste (`Assembly::component_clip`).
    pub clip: Assembly,
    /// Its geometry in one model, for its picture.
    pub model: Model,
}

/// One file of a library folder: its components, or why it did not open.
#[derive(Clone, Debug)]
pub struct LibraryFile {
    /// Where it is (a path on disk, or the name of a file opened on the web).
    pub path: String,
    /// Its name without the folder or the extension.
    pub name: String,
    pub components: Result<Vec<LibraryComponent>, String>,
}

/// The components a `.prism` file offers: those at its top level.
pub fn list(bytes: &[u8]) -> Result<Vec<LibraryComponent>, FileError> {
    let c = read(bytes)?;
    Ok(c.assembly
        .top_components()
        .into_iter()
        .filter_map(|(def, name)| {
            Some(LibraryComponent {
                name,
                clip: c.assembly.component_clip(def)?,
                model: c.assembly.def_flattened(def)?,
            })
        })
        .collect())
}

/// A library file read from `bytes`, named by `path`.
pub fn file(path: &str, bytes: &[u8]) -> LibraryFile {
    LibraryFile {
        path: path.to_owned(),
        name: stem(path),
        components: list(bytes).map_err(|e| e.to_string()),
    }
}

/// A path's file name without its folder or extension.
fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s.to_owned(),
        _ => name.to_owned(),
    }
}

/// Save as Component: the bytes of a `.prism` file holding only the
/// component `def` (one instance at its own axes, with what it uses).
/// None if `def` is not a component.
pub fn component_file(
    asm: &Assembly,
    def: DefId,
    settings: &Settings,
    app: &str,
) -> Option<Vec<u8>> {
    let clip = asm.component_clip(def)?;
    Some(write(
        &Contents {
            assembly: clip,
            settings: Settings {
                camera: None,
                ..settings.clone()
            },
        },
        app,
    ))
}

/// A file name for a component: its name with the characters no file
/// system takes replaced, and the extension.
pub fn file_name(component: &str) -> String {
    let mut s: String = component
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let s2 = s.trim_matches(['.', ' ']).to_owned();
    s = if s2.is_empty() {
        "Component".to_owned()
    } else {
        s2
    };
    format!("{s}.{EXTENSION}")
}

/// Every `.prism` file directly in `dir`, sorted by name. A folder that
/// cannot be read gives none.
#[cfg(not(target_arch = "wasm32"))]
pub fn scan(dir: &std::path::Path) -> Vec<LibraryFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION))
        })
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let path = p.to_string_lossy().into_owned();
            match std::fs::read(p) {
                Ok(bytes) => file(&path, &bytes),
                Err(e) => LibraryFile {
                    name: stem(&path),
                    path,
                    components: Err(format!("it could not be read ({e})")),
                },
            }
        })
        .collect()
}
