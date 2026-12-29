//! A skin's files: a case-insensitive name -> bytes map, the way lazer's `RealmBackedResourceStore` does it.

use crate::SkinError;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// lazer: osu.Framework ExtensionMethods.ToStandardisedPath (`\` becomes `/`).
pub(crate) fn standardise(path: &str) -> String {
    path.replace('\\', "/")
}

/// lazer: RealmBackedResourceStore.getPathForFile: `filename.ToStandardisedPath()` then `ToLowerInvariant()`.
pub(crate) fn lookup_key(name: &str) -> String {
    standardise(name).to_lowercase()
}

#[derive(Debug, Clone)]
pub(crate) enum Blob {
    Path(PathBuf),
    Memory(Arc<Vec<u8>>),
}

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// The name as the skin lists it (path separators standardised, case kept).
    pub(crate) name: String,
    pub(crate) blob: Blob,
}

/// The files of one skin, looked up by name without regard to case, `\` equal to `/`.
///
/// lazer: RealmBackedResourceStore.initialiseFileCache. When two names differ only in case the one
/// listed last wins (`dictionary[f.Filename.ToLowerInvariant()] = ...`).
#[derive(Debug, Clone, Default)]
pub struct FileSet {
    map: HashMap<String, Entry>,
}

/// Reading a packed file can borrow the bytes until a caller needs to keep them.
type FileContents<'a> = (&'a str, Cow<'a, [u8]>);

impl FileSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file kept in memory (tests, synthetic skins).
    pub fn insert_memory(&mut self, name: &str, bytes: Vec<u8>) {
        self.insert(name, Blob::Memory(Arc::new(bytes)));
    }

    /// Adds a file kept on disk; it is read when first needed.
    pub fn insert_path(&mut self, name: &str, path: PathBuf) {
        self.insert(name, Blob::Path(path));
    }

    fn insert(&mut self, name: &str, blob: Blob) {
        let name = standardise(name);
        self.map.insert(name.to_lowercase(), Entry { name, blob });
    }

    /// Every file of a plain folder (recursive); names are paths relative to `dir` with `/`.
    pub fn from_folder(dir: &Path) -> Result<Self, SkinError> {
        let mut set = FileSet::new();
        walk(dir, dir, &mut set)?;
        Ok(set)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The listed (original case) name of the file a lookup name resolves to.
    pub fn resolve(&self, name: &str) -> Option<&str> {
        self.map.get(&lookup_key(name)).map(|e| e.name.as_str())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.map.contains_key(&lookup_key(name))
    }

    /// Listed names (unordered).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.map.values().map(|e| e.name.as_str())
    }

    /// Reads the file. A file that is listed but missing on disk reads as `None` (lazer's storage
    /// returns no stream for it, so the lookup carries on with the next candidate); any other I/O error is an error.
    pub(crate) fn read(&self, name: &str) -> Result<Option<FileContents<'_>>, SkinError> {
        let Some(e) = self.map.get(&lookup_key(name)) else { return Ok(None) };
        match &e.blob {
            Blob::Memory(b) => Ok(Some((&e.name, Cow::Borrowed(b.as_slice())))),
            Blob::Path(p) => match std::fs::read(p) {
                Ok(b) => Ok(Some((&e.name, Cow::Owned(b)))),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(err) => Err(SkinError::io(p, err)),
            },
        }
    }
}

fn walk(root: &Path, dir: &Path, out: &mut FileSet) -> Result<(), SkinError> {
    let rd = std::fs::read_dir(dir).map_err(|e| SkinError::io(dir, e))?;
    let mut entries: Vec<_> = rd.collect::<Result<_, _>>().map_err(|e| SkinError::io(dir, e))?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let ft = e.file_type().map_err(|e2| SkinError::io(&p, e2))?;
        if ft.is_dir() {
            walk(root, &p, out)?;
        } else if ft.is_file() {
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            out.insert_path(&rel, p);
        }
    }
    Ok(())
}

/// .NET `Path.GetExtension`: from the last `.` after the last separator, `""` when there is none or the dot is last.
pub(crate) fn get_extension(path: &str) -> &str {
    match last_dot(path) {
        Some(i) if i + 1 < path.len() => &path[i..],
        _ => "",
    }
}

/// .NET `Path.ChangeExtension(path, null)`: cuts the extension (and its dot) off.
pub(crate) fn strip_extension(path: &str) -> &str {
    match last_dot(path) {
        Some(i) => &path[..i],
        None => path,
    }
}

fn last_dot(path: &str) -> Option<usize> {
    for (i, c) in path.char_indices().rev() {
        match c {
            '.' => return Some(i),
            '/' | '\\' | ':' => return None,
            _ => {}
        }
    }
    None
}
