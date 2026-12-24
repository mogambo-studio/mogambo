//! Reading the files a document names.
//!
//! A document may name a file to import. Documents are passed about, and
//! are written by assistants as well as by people, so a name in one must
//! never reach a file its reader did not mean to offer: only a file inside
//! one folder, the document's own or one the caller chose, of a kind
//! Mogambo imports. A name that is absolute, climbs out with `..`, or leads
//! out through a link is refused, whatever it points at.

use std::path::{Component, Path, PathBuf};

/// The most of a file that is read: far above any part's, and a bound on
/// what a name can make this read.
const LARGEST: u64 = 256 * 1024 * 1024;

/// The kinds of file imported, by the ending of the name.
const KINDS: &[&str] = &["step", "stp"];

/// Where a document's files may be read from: one folder, or nowhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Files {
    folder: Option<PathBuf>,
}

impl Files {
    /// No files: every name is refused.
    pub fn none() -> Self {
        Self::default()
    }

    /// Files inside `folder`, and nowhere else.
    pub fn in_folder(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: Some(folder.into()),
        }
    }

    /// The text of the file called `name`, a path inside the folder
    /// written with `/`. Refused, with the reason, unless it is a file of
    /// a kind that is imported and lies inside the folder.
    pub fn read(&self, name: &str) -> Result<String, String> {
        let folder = self.folder.as_ref().ok_or_else(|| {
            String::from("this document is being built with no folder to read files from")
        })?;
        check(name)?;
        let folder = folder
            .canonicalize()
            .map_err(|_| String::from("the document's folder could not be found"))?;
        // Every link on the way is followed before the place is judged.
        let path = folder
            .join(name)
            .canonicalize()
            .map_err(|_| format!("no file \"{name}\" in the document's folder"))?;
        if !path.starts_with(&folder) {
            return Err(format!(
                "\"{name}\" leads outside the document's folder, which is not read"
            ));
        }
        let about = std::fs::metadata(&path)
            .map_err(|_| format!("no file \"{name}\" in the document's folder"))?;
        if !about.is_file() {
            return Err(format!("\"{name}\" is not a file"));
        }
        if about.len() > LARGEST {
            return Err(format!("\"{name}\" is too large to import"));
        }
        std::fs::read_to_string(&path).map_err(|_| format!("\"{name}\" could not be read as text"))
    }
}

/// Whether `name` is one that may be looked for at all: a path of plain
/// parts down from the folder, to a file of a kind that is imported.
pub fn check(name: &str) -> Result<(), String> {
    let refuse = |why: &str| Err(format!("\"{name}\" {why}"));
    if name.is_empty() {
        return Err(String::from("a file needs a name"));
    }
    if name.contains('\\') || name.contains('\0') || name.contains(':') {
        return refuse(
            "is not a plain path inside the document's folder: write it with `/`, and no drive or scheme",
        );
    }
    if name.starts_with('/') || name.starts_with('~') {
        return refuse("is not inside the document's folder: name a file relative to it");
    }
    for part in Path::new(name).components() {
        match part {
            Component::Normal(_) => {}
            Component::CurDir => {}
            _ => {
                return refuse(
                    "is not inside the document's folder: `..` and absolute paths are not read",
                );
            }
        }
    }
    if name.split('/').any(|part| part == "..") {
        return refuse("is not inside the document's folder: `..` is not read");
    }
    let kind = name.rsplit_once('.').map(|(_, k)| k.to_ascii_lowercase());
    if !kind.is_some_and(|k| KINDS.contains(&k.as_str())) {
        return refuse("is not a kind of file that is imported: a STEP file ends in .step or .stp");
    }
    Ok(())
}
