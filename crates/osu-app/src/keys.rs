//! The key bindings of the user's osu! stable, read from stable's config file (`osu!.<windows user>.cfg`).
//!
//! SAFETY: that file also holds the account's data. It is opened read only and read line by line; a line is looked at
//! only when it starts with `key`, every other line is dropped without being kept, printed or logged. Nothing is ever
//! written to it. Only the names in [`StableKeys::from_pairs`] are used, and the result lives in memory only.

use crate::play_keys::ModKey;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use winit::keyboard::KeyCode;

/// The folder of the stable install: `OSU_RS_STABLE_DIR`, else `C:\Games\osu!`.
// shortcut: the app has no other knowledge of where stable lives; the default is the user's install, the variable
// is for any other place. Upgrade: ask the registry for stable's path.
pub fn stable_dir() -> PathBuf {
    std::env::var_os("OSU_RS_STABLE_DIR").map_or_else(|| PathBuf::from(r"C:\Games\osu!"), PathBuf::from)
}

/// Stable's config file in `dir`: `osu!.<user>.cfg` for `user` (the Windows user name), else the first
/// `osu!.<name>.cfg` by name. `osu!.cfg` (no user part) is not it.
pub fn find_cfg(dir: &Path, user: Option<&str>) -> Option<PathBuf> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(mid) = name.strip_prefix("osu!.").and_then(|r| r.strip_suffix(".cfg")) else { continue };
        if !mid.is_empty() && e.path().is_file() {
            found.push((mid.to_string(), e.path()));
        }
    }
    found.sort();
    if let Some(u) = user
        && let Some((_, p)) = found.iter().find(|(m, _)| m.eq_ignore_ascii_case(u))
    {
        return Some(p.clone());
    }
    found.into_iter().next().map(|(_, p)| p)
}

/// Stable's config file for this user, if the install is there.
pub fn stable_cfg() -> Option<PathBuf> {
    find_cfg(&stable_dir(), std::env::var("USERNAME").ok().as_deref())
}

/// The `(name, value)` of every line of `text` that starts with `key`. Other lines are never looked at past their
/// first three letters.
pub fn key_lines<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<(String, String)> {
    lines
        .filter(|l| l.starts_with("key"))
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

/// The key lines of the file at `path`, read only and line by line (a line that is not a key line is dropped at once).
pub fn read_key_lines(path: &Path) -> Vec<(String, String)> {
    let Ok(f) = std::fs::File::open(path) else { return Vec::new() };
    let mut out = Vec::new();
    for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
        out.extend(key_lines(std::iter::once(line.as_str())));
    }
    out
}

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyC, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyF, KeyCode::KeyG, KeyCode::KeyH, KeyCode::KeyI,
    KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL, KeyCode::KeyM, KeyCode::KeyN, KeyCode::KeyO, KeyCode::KeyP, KeyCode::KeyQ, KeyCode::KeyR,
    KeyCode::KeyS, KeyCode::KeyT, KeyCode::KeyU, KeyCode::KeyV, KeyCode::KeyW, KeyCode::KeyX, KeyCode::KeyY, KeyCode::KeyZ,
];
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7,
    KeyCode::Digit8, KeyCode::Digit9,
];
const FKEYS: [KeyCode; 12] = [
    KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4, KeyCode::F5, KeyCode::F6, KeyCode::F7, KeyCode::F8, KeyCode::F9, KeyCode::F10,
    KeyCode::F11, KeyCode::F12,
];

/// The winit key (US layout position) of a .NET `System.Windows.Forms.Keys` name, as stable writes it.
pub fn key_of_name(name: &str) -> Option<KeyCode> {
    let name = name.trim();
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphabetic()
    {
        return Some(LETTERS[(c.to_ascii_uppercase() as u8 - b'A') as usize]);
    }
    if let Some(d) = name.strip_prefix('D').and_then(|r| r.parse::<usize>().ok()).filter(|d| *d <= 9 && name.len() == 2) {
        return Some(DIGITS[d]);
    }
    if let Some(n) = name.strip_prefix('F').and_then(|r| r.parse::<usize>().ok()).filter(|n| (1..=12).contains(n)) {
        return Some(FKEYS[n - 1]);
    }
    Some(match name {
        "Space" => KeyCode::Space,
        "Escape" => KeyCode::Escape,
        "Tab" => KeyCode::Tab,
        "Return" | "Enter" => KeyCode::Enter,
        "Back" | "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Insert" => KeyCode::Insert,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" | "Prior" => KeyCode::PageUp,
        "PageDown" | "Next" => KeyCode::PageDown,
        "Up" => KeyCode::ArrowUp,
        "Down" => KeyCode::ArrowDown,
        "Left" => KeyCode::ArrowLeft,
        "Right" => KeyCode::ArrowRight,
        "LeftShift" | "LShiftKey" => KeyCode::ShiftLeft,
        "RightShift" | "RShiftKey" => KeyCode::ShiftRight,
        "LeftControl" | "LControlKey" => KeyCode::ControlLeft,
        "RightControl" | "RControlKey" => KeyCode::ControlRight,
        "LeftAlt" | "LMenu" => KeyCode::AltLeft,
        "RightAlt" | "RMenu" => KeyCode::AltRight,
        "CapsLock" | "Capital" => KeyCode::CapsLock,
        "OemTilde" | "Oemtilde" => KeyCode::Backquote,
        "OemPlus" => KeyCode::Equal,
        "OemMinus" => KeyCode::Minus,
        "OemOpenBrackets" => KeyCode::BracketLeft,
        "OemCloseBrackets" => KeyCode::BracketRight,
        "OemSemicolon" | "Oem1" => KeyCode::Semicolon,
        "OemQuotes" | "Oem7" => KeyCode::Quote,
        "OemComma" => KeyCode::Comma,
        "OemPeriod" => KeyCode::Period,
        "OemQuestion" | "Oem2" => KeyCode::Slash,
        "OemPipe" | "Oem5" => KeyCode::Backslash,
        _ => return None,
    })
}

/// Stable's bindings that this client uses, each as the winit key. Stable's defaults where the file has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StableKeys {
    /// `keyOsuLeft`, `keyOsuRight`: the hit keys (also seeded into the settings).
    pub osu_left: KeyCode,
    pub osu_right: KeyCode,
    /// `keyPause`: opens and closes the pause menu.
    pub pause: KeyCode,
    /// `keySkip`: skips the intro.
    pub skip: KeyCode,
    /// `keyQuickRetry`: hold to restart.
    pub quick_retry: KeyCode,
    /// `keyToggleScoreboard` (the in-play scoreboard).
    pub toggle_scoreboard: KeyCode,
    pub increase_offset: KeyCode,
    pub decrease_offset: KeyCode,
    /// `keyToggleFrameLimiter`.
    pub frame_limiter: KeyCode,
    /// `keyScreenshot` (no screenshots in this client).
    pub screenshot: KeyCode,
    /// `keyDisableMouseButtons`.
    pub disable_mouse: KeyCode,
    /// `keyVolumeIncrease`, `keyVolumeDecrease` (Up and Down are the practice AR keys here, so unused).
    pub volume_up: KeyCode,
    pub volume_down: KeyCode,
    /// The mod select hotkeys.
    pub mods: Vec<(ModKey, KeyCode)>,
}

impl Default for StableKeys {
    fn default() -> Self {
        StableKeys {
            osu_left: KeyCode::KeyZ,
            osu_right: KeyCode::KeyX,
            pause: KeyCode::Escape,
            skip: KeyCode::Space,
            quick_retry: KeyCode::Backquote,
            toggle_scoreboard: KeyCode::Tab,
            increase_offset: KeyCode::Equal,
            decrease_offset: KeyCode::Minus,
            frame_limiter: KeyCode::F7,
            screenshot: KeyCode::F12,
            disable_mouse: KeyCode::F10,
            volume_up: KeyCode::ArrowUp,
            volume_down: KeyCode::ArrowDown,
            mods: ModKey::ALL.iter().map(|m| (*m, m.stable_default())).collect(),
        }
    }
}

impl StableKeys {
    /// The defaults with the bindings in `pairs` (from [`key_lines`]) laid over them. A name this client does not use
    /// is ignored; a key name that is not known keeps the default and is returned in the second list (to warn about).
    pub fn from_pairs(pairs: &[(String, String)]) -> (StableKeys, Vec<String>) {
        let mut k = StableKeys::default();
        let mut unknown = Vec::new();
        for (name, value) in pairs {
            let slot: Option<&mut KeyCode> = match name.as_str() {
                "keyOsuLeft" => Some(&mut k.osu_left),
                "keyOsuRight" => Some(&mut k.osu_right),
                "keyPause" => Some(&mut k.pause),
                "keySkip" => Some(&mut k.skip),
                "keyQuickRetry" => Some(&mut k.quick_retry),
                "keyToggleScoreboard" => Some(&mut k.toggle_scoreboard),
                "keyIncreaseAudioOffset" => Some(&mut k.increase_offset),
                "keyDecreaseAudioOffset" => Some(&mut k.decrease_offset),
                "keyToggleFrameLimiter" => Some(&mut k.frame_limiter),
                "keyScreenshot" => Some(&mut k.screenshot),
                "keyDisableMouseButtons" => Some(&mut k.disable_mouse),
                "keyVolumeIncrease" => Some(&mut k.volume_up),
                "keyVolumeDecrease" => Some(&mut k.volume_down),
                other => {
                    if let Some(m) = ModKey::ALL.iter().find(|m| m.cfg_name() == other) {
                        match key_of_name(value) {
                            Some(code) => {
                                if let Some(e) = k.mods.iter_mut().find(|(mm, _)| mm == m) {
                                    e.1 = code;
                                }
                            }
                            None => unknown.push(format!("{other} = {value}")),
                        }
                    }
                    None
                }
            };
            if let Some(slot) = slot {
                match key_of_name(value) {
                    Some(code) => *slot = code,
                    None => unknown.push(format!("{name} = {value}")),
                }
            }
        }
        (k, unknown)
    }

    /// The mod a mod select hotkey toggles.
    pub fn mod_of(&self, code: KeyCode) -> Option<ModKey> {
        self.mods.iter().find(|(_, k)| *k == code).map(|(m, _)| *m)
    }

    /// Reads stable's config file (if there) and warns about key names it cannot map.
    pub fn load() -> StableKeys {
        let Some(path) = stable_cfg() else { return StableKeys::default() };
        let (k, unknown) = StableKeys::from_pairs(&read_key_lines(&path));
        for u in unknown {
            crate::diag_warn!("stable key bindings: cannot map {u}; keeping the default");
        }
        k
    }
}

static STABLE: OnceLock<StableKeys> = OnceLock::new();

/// The bindings in force: stable's, read once.
pub fn stable() -> &'static StableKeys {
    STABLE.get_or_init(StableKeys::load)
}

static LAZER: OnceLock<StableKeys> = OnceLock::new();

/// lazer's default bindings for the actions this client has (the user's stable file is not read).
// lazer: GlobalActionContainer.globalKeyBindings / inGameKeyBindings / editorKeyBindings: Back = Escape (pauses a
// play), SkipCutscene = Space, QuickRetry = Tilde, ToggleInGameLeaderboard = Tab, IncreaseOffset = Plus,
// DecreaseOffset = Minus, ToggleGameplayMouseButtons = F10, hit keys Z and X.
// The mod select's column hotkeys are `ModColumn`'s own (Sequential or Classic, `OsuSetting.ModSelectHotkeyStyle`), ported in
// `osu_lazer::mod_select::overlay`; this table is only the stable menu's.
// shortcut: the frame limiter (F7) and the screenshot key (F12) have no lazer action here; upgrade if lazer's keys are wanted.
pub fn lazer() -> &'static StableKeys {
    LAZER.get_or_init(StableKeys::default)
}

/// The bindings in force: stable's own file under Controls=Stable, lazer's defaults under Controls=Lazer.
pub fn active() -> &'static StableKeys {
    match crate::settings::controls() {
        crate::settings::Controls::Stable => stable(),
        crate::settings::Controls::Lazer => lazer(),
    }
}

/// The scan code and label of the key a stable name stands for, for the settings' hit keys.
pub fn binding_of_name(name: &str) -> Option<crate::settings::KeyBinding> {
    let code = key_of_name(name)?;
    let scan = crate::settings::scan_of_key(code)?;
    Some(crate::settings::KeyBinding { scan, label: crate::options::key_label(code) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazer_bindings_are_lazers_defaults_and_ignore_the_stable_file() {
        let (stable_keys, _) = StableKeys::from_pairs(&[("keyPause".to_string(), "P".to_string()), ("keySkip".to_string(), "S".to_string())]);
        assert_eq!(stable_keys.pause, KeyCode::KeyP);
        let l = lazer();
        assert_eq!((l.pause, l.skip, l.quick_retry, l.toggle_scoreboard), (KeyCode::Escape, KeyCode::Space, KeyCode::Backquote, KeyCode::Tab));
        assert_eq!((l.increase_offset, l.decrease_offset, l.disable_mouse), (KeyCode::Equal, KeyCode::Minus, KeyCode::F10));
    }

    const CFG: &str = "Username = someone\nPassword = secret\nkeyOsuLeft = V\nkeyOsuRight = B\nkeyPause = Escape\nkeyQuickRetry = OemTilde\n\
        keyToggleFrameLimiter = F7\nkeyHidden = F\nkeyAuto = V\nkeyIncreaseAudioOffset = OemPlus\nkeyScreenshot = Weird\nToken = hunter2\n";

    #[test]
    fn only_key_lines_are_read_and_the_password_never_is() {
        let pairs = key_lines(CFG.lines());
        assert_eq!(pairs.len(), 9);
        assert!(pairs.iter().all(|(k, _)| k.starts_with("key")));
        let dump = format!("{pairs:?}");
        for secret in ["secret", "Password", "hunter2", "Token", "someone", "Username"] {
            assert!(!dump.contains(secret), "{secret} leaked into {dump}");
        }
        let (k, _) = StableKeys::from_pairs(&pairs);
        let dump = format!("{k:?}");
        assert!(!dump.contains("secret") && !dump.contains("hunter2"));
    }

    #[test]
    fn a_file_is_read_without_its_other_lines() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("osu!.me.cfg");
        std::fs::write(&p, CFG).unwrap();
        let pairs = read_key_lines(&p);
        assert!(pairs.contains(&("keyOsuLeft".to_string(), "V".to_string())));
        assert!(!format!("{pairs:?}").contains("secret"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), CFG, "the file is left as it was");
    }

    #[test]
    fn the_user_part_picks_the_file() {
        let d = tempfile::tempdir().unwrap();
        for n in ["osu!.cfg", "osu!.bob.cfg", "osu!.alice.cfg", "other.cfg"] {
            std::fs::write(d.path().join(n), "").unwrap();
        }
        assert_eq!(find_cfg(d.path(), Some("bob")).unwrap().file_name().unwrap(), "osu!.bob.cfg");
        assert_eq!(find_cfg(d.path(), Some("BOB")).unwrap().file_name().unwrap(), "osu!.bob.cfg");
        assert_eq!(find_cfg(d.path(), Some("zed")).unwrap().file_name().unwrap(), "osu!.alice.cfg");
        assert_eq!(find_cfg(d.path(), None).unwrap().file_name().unwrap(), "osu!.alice.cfg");
        assert!(find_cfg(&d.path().join("missing"), None).is_none());
    }

    #[test]
    fn names_map_to_keys() {
        assert_eq!(key_of_name("V"), Some(KeyCode::KeyV));
        assert_eq!(key_of_name("z"), Some(KeyCode::KeyZ));
        assert_eq!(key_of_name("D0"), Some(KeyCode::Digit0));
        assert_eq!(key_of_name("D9"), Some(KeyCode::Digit9));
        assert_eq!(key_of_name("D10"), None);
        assert_eq!(key_of_name("F12"), Some(KeyCode::F12));
        assert_eq!(key_of_name("F13"), None);
        for (n, c) in [
            ("OemTilde", KeyCode::Backquote),
            ("OemPlus", KeyCode::Equal),
            ("OemMinus", KeyCode::Minus),
            ("OemOpenBrackets", KeyCode::BracketLeft),
            ("OemCloseBrackets", KeyCode::BracketRight),
            ("OemSemicolon", KeyCode::Semicolon),
            ("OemQuotes", KeyCode::Quote),
            ("OemComma", KeyCode::Comma),
            ("OemPeriod", KeyCode::Period),
            ("OemQuestion", KeyCode::Slash),
            ("OemPipe", KeyCode::Backslash),
            ("Space", KeyCode::Space),
            ("LeftShift", KeyCode::ShiftLeft),
            ("RightShift", KeyCode::ShiftRight),
            ("LeftControl", KeyCode::ControlLeft),
            ("RightControl", KeyCode::ControlRight),
            ("Up", KeyCode::ArrowUp),
            ("Down", KeyCode::ArrowDown),
            ("Left", KeyCode::ArrowLeft),
            ("Right", KeyCode::ArrowRight),
            ("Tab", KeyCode::Tab),
        ] {
            assert_eq!(key_of_name(n), Some(c), "{n}");
        }
        assert_eq!(key_of_name("Nonsense"), None);
        assert_eq!(key_of_name(""), None);
    }

    #[test]
    fn hit_key_names_become_scan_codes() {
        let v = binding_of_name("V").unwrap();
        assert_eq!((v.scan, v.label.as_str()), (0x2F, "V"));
        let b = binding_of_name("B").unwrap();
        assert_eq!(b.scan, 0x30);
        assert!(binding_of_name("Nonsense").is_none());
    }

    #[test]
    fn bindings_lay_over_the_defaults_and_unknown_names_are_reported() {
        let (k, unknown) = StableKeys::from_pairs(&key_lines(CFG.lines()));
        assert_eq!((k.osu_left, k.osu_right), (KeyCode::KeyV, KeyCode::KeyB));
        assert_eq!(k.quick_retry, KeyCode::Backquote);
        assert_eq!(k.increase_offset, KeyCode::Equal);
        assert_eq!(k.screenshot, KeyCode::F12, "an unknown name keeps the default");
        assert_eq!(unknown, vec!["keyScreenshot = Weird".to_string()]);
        assert_eq!(k.mod_of(KeyCode::KeyF), Some(ModKey::Hidden));
        assert_eq!(k.mod_of(KeyCode::KeyV), Some(ModKey::Auto));
        assert_eq!(StableKeys::default().mod_of(KeyCode::KeyQ), Some(ModKey::Easy));
    }
}
