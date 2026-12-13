use super::*;

#[test]
fn windows_path_units_keep_unpaired_surrogates_but_reject_odd_lengths_and_nuls() {
    let bytes = [b'a', 0, 0x34, 0xd8, 0x2e, 0, 0, 1];
    assert_eq!(decode_wide(&bytes), Some(vec![0x61, 0xd834, 0x2e, 0x100]));
    assert_eq!(decode_wide(&bytes[..7]), None);
    assert_eq!(decode_wide(&[b'a', 0, 0, 0, b'b', 0]), None);
}

#[test]
fn encode_then_parse_round_trips_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a b.osz");
    let b = dir.path().join("skin.OSK");
    std::fs::write(&a, b"x").unwrap();
    std::fs::write(&b, b"x").unwrap();
    assert_eq!(parse(&encode(&[a.clone(), b.clone()])), vec![a, b]);
}

/// A file whose name is not valid UTF-8 (arbitrary bytes on Linux) must survive the hand-over intact:
/// the running game imports the real file, not a lossy spelling of it. macOS file systems refuse such a
/// name outright ("Illegal byte sequence"), so no such file can exist there to hand over.
#[cfg(target_os = "linux")]
#[test]
fn a_non_unicode_file_name_survives_the_handoff() {
    use std::os::unix::ffi::OsStringExt;
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join(std::ffi::OsString::from_vec(b"bad\xffname.osz".to_vec()));
    std::fs::write(&f, b"x").unwrap();
    assert_eq!(parse(&encode(std::slice::from_ref(&f))), vec![f]);
}

#[test]
fn parse_drops_everything_that_is_not_an_importable_absolute_file() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("ok.osz");
    let other = dir.path().join("note.txt");
    std::fs::write(&ok, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    let frame = encode(&[ok.clone(), other, dir.path().join("gone.osk")]);
    assert_eq!(parse(&frame), vec![ok]);
    assert!(parse(&[]).is_empty());
    assert!(parse(&encode(&[])).is_empty(), "a bare launch's frame carries no files");
}

#[test]
fn malformed_frames_are_rejected_whole() {
    // the pipe data is untrusted: nothing a stray writer sends may panic or half-parse
    let good = encode(&[PathBuf::from(if cfg!(windows) { r"C:\maps\a.osz" } else { "/maps/a.osz" })]);
    let mut cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![FRAME_VERSION],
        vec![99, 0, 0, 0, 0],                                     // wrong version
        vec![FRAME_VERSION, 65, 0, 0, 0],                         // count over the bound
        vec![FRAME_VERSION, 1, 0, 0, 0, 9, 0, 0, 0, b'a'],        // truncated path
        vec![FRAME_VERSION, 1, 0, 0, 0, 1, 0, 0, 0, 0],           // NUL in the path
    ];
    let mut trailing = good.clone();
    trailing.push(b'x');
    cases.push(trailing);
    let mut overlong_len = vec![FRAME_VERSION, 1, 0, 0, 0];
    overlong_len.extend((MAX_PATH_BYTES + 1).to_le_bytes());
    cases.push(overlong_len);
    for (i, frame) in cases.iter().enumerate() {
        assert_eq!(decode_paths(frame), None, "case {i} must be rejected");
        assert!(parse(frame).is_empty(), "case {i} imports nothing");
    }
    assert!(decode_paths(&good).is_some(), "the well-formed frame decodes");
}

#[test]
fn launch_words_are_importable_only_when_all_are_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.osz");
    std::fs::write(&a, b"x").unwrap();
    let a = a.into_os_string();
    assert!(all_importable(std::slice::from_ref(&a)));
    assert!(!all_importable(&[]));
    assert!(!all_importable(&[a, "map.osu".into()]));
}

#[cfg(unix)]
#[test]
fn a_path_sent_through_the_socket_reaches_the_listener_and_a_second_owner_is_refused() {
    use std::sync::mpsc;
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let name = dir.path().join(format!("osu-rs-test-{}", std::process::id())).to_string_lossy().into_owned();
    let f = dir.path().join("sent.osz");
    std::fs::write(&f, b"x").unwrap();
    assert!(send_to(&name, std::slice::from_ref(&f)).is_err(), "nobody listens yet");
    let (tx, rx) = mpsc::channel();
    let _listener = start_on(&name, move |files| tx.send(files).unwrap()).unwrap();
    assert!(start_on(&name, |_| {}).is_err(), "the socket has one owner");
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f.clone()]);
    // A second launch right after the first still finds the socket.
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f]);
}

#[cfg(windows)]
#[test]
fn a_path_sent_through_the_pipe_reaches_the_listener_and_a_second_owner_is_refused() {
    use std::sync::mpsc;
    use std::time::Duration;
    let name = format!(r"\\.\pipe\osu-rs-test-{}", std::process::id());
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("sent.osz");
    std::fs::write(&f, b"x").unwrap();
    assert!(send_to(&name, std::slice::from_ref(&f)).is_err(), "nobody listens yet");
    let (tx, rx) = mpsc::channel();
    let _l = start_on(&name, move |files| tx.send(files).unwrap()).unwrap();
    assert!(start_on(&name, |_| {}).is_err(), "the pipe has one owner");
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f.clone()]);
    // A second launch right after the first still finds the pipe.
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f]);
}

#[test]
fn instance_names_key_on_the_user_and_the_data_folder() {
    #[cfg(windows)]
    {
        let a = pipe_name_for(Some(Path::new(r"C:\players\nevi\AppData\Roaming\osu-rs")), "nevi");
        let same_other_case = pipe_name_for(Some(Path::new(r"c:\PLAYERS\nevi\appdata\roaming\OSU-RS")), "nevi");
        let other_folder = pipe_name_for(Some(Path::new(r"C:\temp\trial\osu-rs")), "nevi");
        let other_user = pipe_name_for(Some(Path::new(r"C:\players\nevi\AppData\Roaming\osu-rs")), "someone");
        assert_eq!(a, same_other_case, "the same folder under another spelling is the same instance");
        assert_ne!(a, other_folder, "a trial copy on a temp data folder does not block the installed game");
        assert_ne!(a, other_user, "two users on one PC each get their own game");
        assert_eq!(pipe_name_for(None, "ne vi!"), pipe_name_for(None, "nevi"), "the user name is sanitized");
    }
    #[cfg(unix)]
    {
        let base = Path::new("/tmp");
        let a = socket_file(base, Some(Path::new("/home/nevi/.local/share/osu-rs")), "nevi");
        let other = socket_file(base, Some(Path::new("/tmp/trial/osu-rs")), "nevi");
        assert_ne!(a, other);
        assert_eq!(a, socket_file(base, Some(Path::new("/home/nevi/.local/share/osu-rs")), "nevi"));
    }
}

#[cfg(any(windows, unix))]
fn unique_name(tag: &str) -> String {
    // (each platform returns its own spelling below)
    #[cfg(windows)]
    return format!(r"\\.\pipe\osu-rs-test-{tag}-{}", std::process::id());
    #[cfg(unix)]
    return std::env::temp_dir().join(format!("osu-rs-test-{tag}-{}", std::process::id())).to_string_lossy().into_owned();
}

/// The whole claim on a dead name, a taken name, a bare launch and a dropped holder, on a name of its own.
#[cfg(any(windows, unix))]
#[test]
fn claim_takes_a_dead_name_hands_over_and_a_dropped_holder_frees_the_name() {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    let name = unique_name("claim");
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("sent.osz");
    std::fs::write(&f, b"x").unwrap();

    // Nobody there (a dead owner's name): this launch becomes the primary instance.
    let (tx, rx) = mpsc::channel();
    let primary = match claim_on(&name, &[], move |files| tx.send(files).unwrap()) {
        Claim::Primary(l) => l,
        Claim::HandedOver => panic!("no copy is running yet"),
        Claim::Unavailable => panic!("a free name is taken at once"),
    };
    // A second launch with a file hands it over and ends.
    match claim_on(&name, std::slice::from_ref(&f), |_| {}) {
        Claim::HandedOver => {}
        _ => panic!("the running copy takes the file"),
    }
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f.clone()]);
    // A bare second launch also hands over (with nothing) and ends; the running copy is not called.
    match claim_on(&name, &[], |_| {}) {
        Claim::HandedOver => {}
        _ => panic!("a bare second launch ends too"),
    }
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "a bare launch brings no files");

    // Dropping the holder frees the name: the next launch becomes primary again (the old thread is
    // woken asynchronously, so this allows it a moment).
    drop(primary);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut freed = None;
    while Instant::now() < deadline {
        if let Claim::Primary(l) = claim_on(&name, &[], |_| {}) {
            freed = Some(l);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(freed.is_some(), "the dropped holder's name is free again");
}

/// A file name with a line break travels intact now: the frame is length-prefixed, not one name per line.
/// Unix only: Windows refuses a line break in a file name, so no such file can exist there.
#[cfg(unix)]
#[test]
fn a_name_with_a_line_break_survives_the_handoff() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("line\nbreak.osz");
    std::fs::write(&f, b"x").unwrap();
    assert_eq!(parse(&encode(std::slice::from_ref(&f))), vec![f]);
}
