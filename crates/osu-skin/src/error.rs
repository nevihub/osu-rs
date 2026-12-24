use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SkinError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{path}: bad index JSON: {source}")]
    Json { path: PathBuf, source: serde_json::Error },
    #[error("unsupported skin index schema {0} (expected 1)")]
    IndexSchema(u32),
    #[error("skin index holds a malformed file hash: {0:?}")]
    BadHash(String),
    #[error("no skin with id {0:?} in the index")]
    NoSuchSkin(String),
    #[error("the index names no selected skin (game.ini has none, or it is not in the database)")]
    NoSelectedSkin,
    #[error(
        "skin {name:?} is class {class:?}: only image-file skins (LegacySkin, DefaultLegacySkin, RetroSkin) can be read here; \
         lazer's built-in Argon/Triangles skins have no files"
    )]
    NotAFileSkin { name: String, class: String },
    #[error("the file list of skin {0:?} was released: read the skin index again")]
    FilesReleased(String),
}

impl SkinError {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        SkinError::Io { path: path.to_path_buf(), source }
    }
}
