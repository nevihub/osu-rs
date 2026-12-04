//! Errors of the map loader.

use std::fmt;

/// Why a map could not be loaded.
#[derive(Debug)]
pub enum Error {
    /// The file could not be read as a beatmap at all.
    Read(std::io::Error),
    /// The file is a valid beatmap that this crate does not handle (for example another game mode).
    Unsupported(String),
    /// The mod set is invalid or contains incompatible mods.
    InvalidMods(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => write!(f, "could not read beatmap: {e}"),
            Error::Unsupported(s) => write!(f, "unsupported beatmap: {s}"),
            Error::InvalidMods(s) => write!(f, "invalid mods: {s}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Read(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Read(e)
    }
}
