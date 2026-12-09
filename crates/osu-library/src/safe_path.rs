//! One strict check for a relative path supplied by an archive entry or by a `.osu` header.
//!
//! The zip crate's `ZipFile::enclosed_name` already refuses `..` escapes and (on Windows)
//! invalid components; the extra component test below (like the zip crate's
//! `path.rs` `is_windows_invalid_component`) is applied on every host, so a name Windows
//! would normalise into a different file — trailing dots or spaces (`.. `, `...`,
//! `evil.txt.`), DOS device names (`CON.txt`, `COM1`, ...), illegal characters or an
//! over-long component — is refused everywhere, not only where the archive is unpacked.

use std::path::{Component, Path, PathBuf};

/// Whether `name` is a DOS reserved device name (`CON`, `PRN`, `AUX`, `NUL`,
/// `COM1`..=`COM9`, `LPT1`..=`LPT9`, `CONIN$`, `CONOUT$`, `CLOCK$`, `CONFIG$`), with
/// or without an extension and allowing trailing spaces or dots on the stem.
fn is_windows_reserved_device_name(name: &str) -> bool {
    let Some(stem) = name.split(['.', ':']).next() else { return false };
    if stem.len() < 3 {
        return false;
    }
    let stem = stem.trim_end_matches([' ', '.']);
    if stem.len() < 3 || stem.len() > 7 {
        return false;
    }
    let stem = stem.to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$" | "CONFIG$") {
        return true;
    }
    if stem.len() >= 4 && stem.is_char_boundary(3) {
        let (prefix, rest) = stem.split_at(3);
        if matches!(prefix, "COM" | "LPT") {
            let mut chars = rest.chars();
            if let Some(c) = chars.next()
                && chars.next().is_none()
                && matches!(c, '1'..='9' | '¹' | '²' | '³' | '⁴'..='⁹')
            {
                return true;
            }
        }
    }
    false
}

/// Whether one path component is invalid on Windows: empty, over 255 UTF-16 code
/// units, holding `< > : " / \ | ? *` or an ASCII control character, ending in a dot
/// or a space (Win32 strips those, so `.. ` becomes `..` and `evil.txt.` aliases
/// `evil.txt`), or a reserved DOS device name.
pub fn is_windows_invalid_component(s: &str) -> bool {
    s.is_empty()
        || s.encode_utf16().count() > 255
        || s.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || s.chars().any(|c| c.is_ascii_control())
        || s.ends_with(['.', ' '])
        || is_windows_reserved_device_name(s)
}

/// The components of `name` (`/` and `\` both separate, empty and `.` components
/// dropped), or `None` when the name is absolute or rooted, holds a `..`, or holds a
/// component [`is_windows_invalid_component`] refuses. An empty result means the name
/// pointed at the folder itself (a directory entry).
pub fn safe_relative_parts(name: &str) -> Option<Vec<String>> {
    if name.starts_with(['/', '\\']) {
        return None;
    }
    let mut parts = Vec::new();
    for p in name.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => return None,
            p if is_windows_invalid_component(p) => return None,
            p => parts.push(p.to_string()),
        }
    }
    Some(parts)
}

/// [`safe_relative_parts`] as a [`PathBuf`].
pub fn safe_relative_path(name: &str) -> Option<PathBuf> {
    safe_relative_parts(name).map(|parts| parts.iter().collect())
}

/// Whether the zip crate's `enclosed_name` for an entry agrees with the components
/// [`safe_relative_parts`] accepted for its raw name. The two parsers must not differ:
/// if `enclosed_name` splits a name somewhere else (a verbatim prefix, a drive
/// prefix), the joined components disagree and the entry is refused.
pub fn enclosed_agrees(parts: &[String], enclosed: &Path) -> bool {
    let mut it = enclosed.components();
    for part in parts {
        match it.next() {
            Some(Component::Normal(s)) if s.to_str() == Some(part.as_str()) => {}
            _ => return false,
        }
    }
    it.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_invalid_components_are_refused() {
        for bad in [
            ".. ",
            ".. .",
            "...",
            ".",
            "evil.txt.",
            "evil.txt ",
            "CON",
            "con.txt",
            "NUL",
            "aux.json",
            "PRN.txt",
            "COM1",
            "com9.dat",
            "LPT1",
            "lpt9.txt",
            "CON .txt",
            "file:stream",
            "C:",
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "a\tb",
        ] {
            assert!(is_windows_invalid_component(bad) || bad == ".", "{bad:?}");
        }
        assert!(is_windows_invalid_component(&"a".repeat(256)));
        for good in ["normal.txt", "contact.txt", "auxiliary.rs", "com0.txt", "lpt0.dat", "..foo", "...txt"] {
            assert!(!is_windows_invalid_component(good), "{good:?}");
        }
    }

    #[test]
    fn safe_relative_parts_keeps_good_names_and_refuses_bad_ones() {
        assert_eq!(safe_relative_parts("a/b.osu").unwrap(), ["a", "b.osu"]);
        assert_eq!(safe_relative_parts("a\\b.osu").unwrap(), ["a", "b.osu"]);
        assert_eq!(safe_relative_parts("./a//b/").unwrap(), ["a", "b"]);
        assert_eq!(safe_relative_parts(""), Some(Vec::new()));
        for bad in ["../x", ".. /x", ".../x", "/x", "\\x", "C:/x", "a/../x", "CON.txt", "a/evil.txt.", "a/b:c"] {
            assert_eq!(safe_relative_parts(bad), None, "{bad:?}");
        }
    }
}
