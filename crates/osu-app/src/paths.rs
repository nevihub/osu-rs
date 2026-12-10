//! Where the repository's data files are, found at run time (nothing is baked in at build time).

use std::path::{Path, PathBuf};

/// How many parent folders of the working directory and of the executable are tried.
const LEVELS: usize = 8;

/// The roaming app-data base: `%APPDATA%` on Windows, `$HOME/Library/Application Support` on macOS,
/// `$XDG_DATA_HOME` or `$HOME/.local/share` elsewhere (Linux). osu-rs keeps its settings and data in
/// `osu-rs` under it, never in lazer's folder.
pub fn roaming_base() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()) {
            return Some(PathBuf::from(x));
        }
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
    }
}

/// The local (non-roaming) app-data base: `%LOCALAPPDATA%` on Windows; on other platforms the same
/// XDG data base as [`roaming_base`] (the distinction does not exist there).
pub fn local_base() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        roaming_base()
    }
}

/// This program's own data folder: `%APPDATA%\osu-rs` on Windows, `$XDG_DATA_HOME/osu-rs` or
/// `~/.local/share/osu-rs` on Linux. Settings, songs, skins, scores, diagnostics and the like live here.
pub fn app_data_dir() -> Option<PathBuf> {
    roaming_base().map(|b| b.join("osu-rs"))
}

/// The local variant of [`app_data_dir`]: `%LOCALAPPDATA%\osu-rs` on Windows, the same folder elsewhere.
pub fn local_osu_rs_dir() -> Option<PathBuf> {
    local_base().map(|b| b.join("osu-rs"))
}

/// The player's lazer data folder (read-only here): `%APPDATA%\osu` on Windows,
/// `$XDG_DATA_HOME/osu` or `~/.local/share/osu` on Linux.
pub fn lazer_data_dir() -> Option<PathBuf> {
    roaming_base().map(|b| b.join("osu"))
}

/// The places `rel` (a path inside the repository, like `reference/library/index.json`) is looked for, in order:
/// the working directory and its parents, then the executable's folder and its parents.
pub fn candidates(rel: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |base: &Path| {
        for a in base.ancestors().take(LEVELS) {
            let p = a.join(rel);
            if !out.contains(&p) {
                out.push(p);
            }
        }
    };
    if let Ok(cwd) = std::env::current_dir() {
        push(&cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        push(dir);
    }
    out
}

/// The first existing file among [`candidates`]; the error names every place that was looked in.
pub fn find(rel: &str) -> Result<PathBuf, String> {
    let c = candidates(rel);
    c.iter().find(|p| p.is_file()).cloned().ok_or_else(|| {
        let tried: Vec<String> = c.iter().map(|p| p.display().to_string()).collect();
        format!("cannot find {rel}; looked in: {} (start the program in the repository folder, or name the file)", tried.join(" | "))
    })
}

/// `reference/library/index.json`.
pub fn library_index() -> Result<PathBuf, String> {
    if osu_skin::lazer_resources::lazer_hidden() {
        return Err("OSU_RS_NO_LAZER is set: no lazer library".into());
    }
    find("reference/library/index.json")
}

/// `reference/library/skins.json`.
pub fn skin_index() -> Result<PathBuf, String> {
    if osu_skin::lazer_resources::lazer_hidden() {
        return Err("OSU_RS_NO_LAZER is set: no lazer skins".into());
    }
    find("reference/library/skins.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_names_every_place_looked_in() {
        let e = find("no/such/file.json").unwrap_err();
        assert!(e.contains("file.json"), "{e}");
        let n = candidates("no/such/file.json").len();
        assert!(n >= 2, "tries the working directory and the executable's folder, got {n}");
        assert_eq!(e.matches(" | ").count() + 1, n, "{e}");
    }

    #[test]
    fn the_real_index_is_found_from_the_crate_folder() {
        // `cargo test` runs in the crate folder; the index is two parents up (it is local data, not in git).
        match library_index() {
            Ok(p) => assert!(p.is_file()),
            Err(e) => assert!(e.contains("reference"), "{e}"),
        }
    }
}
