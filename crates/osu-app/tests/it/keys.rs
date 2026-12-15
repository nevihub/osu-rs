use osu_app::keys::*;
use osu_app::play_keys::ModKey;
use winit::keyboard::KeyCode;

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
