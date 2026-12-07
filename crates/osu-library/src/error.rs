use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{path}: bad index JSON: {source}")]
    Json { path: PathBuf, source: serde_json::Error },
    #[error("{path}: cannot read the lazer database: {reason}")]
    Realm { path: PathBuf, reason: String },
    #[error("{path}: bad zip: {source}")]
    Zip { path: PathBuf, source: zip::result::ZipError },
    #[error("unsupported lazer index schema {0} (expected 1)")]
    IndexSchema(u32),
    #[error("lazer index holds a malformed file hash: {0:?}")]
    BadHash(String),
    #[error("zip entry {0:?} would leave the target folder; nothing was imported")]
    UnsafeEntry(String),
    #[error("{path}: {reason}; nothing was imported")]
    TooLarge { path: PathBuf, reason: String },
    #[error("{0}: no osu!standard difficulty in this set")]
    NoStandardDifficulty(PathBuf),
    #[error("no file named {name:?} in the set")]
    FileNotFound { name: String },
    #[error("set or difficulty id is not in this library (or the lazer source is not loaded)")]
    BadId,
}

impl LibraryError {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        LibraryError::Io { path: path.to_path_buf(), source }
    }
}
