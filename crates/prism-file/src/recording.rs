//! The modeling recorder's file (brief 60 Part 2): `name.prismrec`
//! beside `name.prism`.
//!
//! A zip, like a `.prism` file:
//! - `manifest.json`: what it is, its version and how many segments;
//! - `segments/<k>/start.prism`: the document when that recording began,
//!   as a whole `.prism` file (the same geometry format and migrations);
//! - `segments/<k>/keys/<n>.prism`: the copies kept every so often;
//! - `segments/<k>/steps.json`: the steps, as the recovery journal keeps
//!   commands (JSON, numbers bit for bit).
//!
//! Read only through [`read_recording`], which checks everything it reads.

use prism_doc::recorder::{Recording, Segment, Step};
use serde_json::{Value, json};

use crate::{Contents, FileError, Settings};

/// The recording file's extension.
pub const REC_EXTENSION: &str = "prismrec";
/// What the manifest says a recording is.
const REC_FORMAT: &str = "prism-recording";
/// The newest recording format this version writes and reads.
pub const REC_VERSION: u32 = 1;

/// The recording file's path for a document at `path` (`name.prism` gives
/// `name.prismrec`).
pub fn recording_path(path: &str) -> String {
    let p = std::path::Path::new(path);
    p.with_extension(REC_EXTENSION)
        .to_string_lossy()
        .into_owned()
}

/// A document's geometry as a whole `.prism` file.
fn whole(asm: &prism_doc::Assembly, app: &str) -> Vec<u8> {
    crate::write(
        &Contents {
            assembly: asm.clone(),
            settings: Settings::default(),
        },
        app,
    )
}

/// The geometry of a whole `.prism` file inside a recording.
fn unwhole(bytes: &[u8], name: &str) -> Result<prism_doc::Assembly, FileError> {
    crate::read(bytes)
        .map(|c| c.assembly)
        .map_err(|e| FileError::Damaged(format!("{name}: {e}")))
}

/// The recording as a file.
pub fn write_recording(rec: &Recording, app: &str) -> Vec<u8> {
    let manifest = json!({
        "format": REC_FORMAT,
        "version": REC_VERSION,
        "app": app,
        "segments": rec.segments.len(),
        "steps": rec.len(),
    });
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        crate::MANIFEST.into(),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    )];
    for (k, seg) in rec.segments.iter().enumerate() {
        files.push((format!("segments/{k}/start.prism"), whole(&seg.start, app)));
        for (n, asm) in &seg.keys {
            files.push((format!("segments/{k}/keys/{n}.prism"), whole(asm, app)));
        }
        files.push((
            format!("segments/{k}/steps.json"),
            serde_json::to_vec(&seg.steps).unwrap_or_default(),
        ));
    }
    files.push((
        "timeline.json".into(),
        serde_json::to_vec(&rec.timeline).unwrap_or_default(),
    ));
    let named: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    crate::zip_files(&named)
}

/// A recording read back from its file.
pub fn read_recording(bytes: &[u8]) -> Result<Recording, FileError> {
    let files = crate::unzip_any(bytes)?;
    let m = files
        .get(crate::MANIFEST)
        .ok_or_else(|| FileError::NotPrism(format!("no {}", crate::MANIFEST)))?;
    let manifest: Value = serde_json::from_slice(m)
        .map_err(|e| FileError::Damaged(format!("{}: {e}", crate::MANIFEST)))?;
    if manifest.get("format").and_then(Value::as_str) != Some(REC_FORMAT) {
        return Err(FileError::NotPrism("not a Prism recording".into()));
    }
    let version = manifest.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version > u64::from(REC_VERSION) {
        return Err(FileError::Newer {
            schema: u32::try_from(version).unwrap_or(u32::MAX),
        });
    }
    let count = manifest
        .get("segments")
        .and_then(Value::as_u64)
        .ok_or_else(|| FileError::Damaged("the manifest has no segment count".into()))?;
    let mut rec = Recording::default();
    if let Some(t) = files.get("timeline.json") {
        rec.timeline = serde_json::from_slice(t)
            .map_err(|e| FileError::Damaged(format!("timeline.json: {e}")))?;
    }
    for k in 0..count {
        let get = |name: &str| {
            files
                .get(name)
                .ok_or_else(|| FileError::Damaged(format!("{name} is missing")))
        };
        let start_name = format!("segments/{k}/start.prism");
        let start = unwhole(get(&start_name)?, &start_name)?;
        let steps_name = format!("segments/{k}/steps.json");
        let steps: Vec<Step> = serde_json::from_slice(get(&steps_name)?)
            .map_err(|e| FileError::Damaged(format!("{steps_name}: {e}")))?;
        let prefix = format!("segments/{k}/keys/");
        let mut keys = Vec::new();
        for (name, data) in files.range(prefix.clone()..) {
            let Some(rest) = name.strip_prefix(&prefix) else {
                break;
            };
            let n: usize = rest
                .strip_suffix(".prism")
                .and_then(|x| x.parse().ok())
                .ok_or_else(|| FileError::Damaged(format!("{name}: not a step number")))?;
            if n > steps.len() {
                return Err(FileError::Damaged(format!("{name}: past the last step")));
            }
            keys.push((n, unwhole(data, name)?));
        }
        keys.sort_by_key(|(n, _)| *n);
        // Undo and redo go back to states that exist.
        for (i, s) in steps.iter().enumerate() {
            if let Step::Jump { to, .. } = s
                && *to > i
            {
                return Err(FileError::Damaged(format!(
                    "{steps_name}: step {i} goes forward to {to}"
                )));
            }
        }
        rec.segments.push(Segment { start, steps, keys });
    }
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_doc::{Command, Document};

    fn recorded() -> Document {
        let mut d = Document::new();
        d.start_recording();
        for k in 0..prism_doc::recorder::KEY_EVERY + 5 {
            let x = k as f64 * 3.0;
            d.run(Command::Rect {
                x0: x,
                y0: 0.0,
                x1: x + 1.0,
                y1: 1.0,
                z: 0.0,
            });
            if k == 7 {
                d.undo();
                d.redo();
            }
        }
        d.stop_recording();
        d
    }

    #[test]
    fn a_recording_comes_back_from_its_file_exactly() {
        let d = recorded();
        let mut rec = d.recording().expect("recorded").clone();
        assert_eq!(rec.segments[0].keys.len(), 1);
        rec.timeline.one_day(172.0, 6.0, 19.0, rec.len() as f64);
        let rec = &rec;
        let bytes = write_recording(rec, "test");
        let back = read_recording(&bytes).expect("read");
        assert_eq!(&back, rec);
        assert!(back.segments[0].check().is_empty());
        // The same bytes each time.
        assert_eq!(write_recording(&back, "test"), bytes);
    }

    #[test]
    fn a_damaged_or_foreign_file_is_refused() {
        assert!(read_recording(b"not a zip").is_err());
        let doc = crate::write(&Contents::default(), "test");
        assert!(matches!(read_recording(&doc), Err(FileError::NotPrism(_))));
        let d = recorded();
        let mut bytes = write_recording(d.recording().unwrap(), "test");
        let n = bytes.len();
        bytes.truncate(n / 2);
        assert!(read_recording(&bytes).is_err());
    }

    #[test]
    fn the_recording_sits_beside_its_document() {
        assert_eq!(recording_path("/a/b/house.prism"), "/a/b/house.prismrec");
    }
}
