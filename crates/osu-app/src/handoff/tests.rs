use super::*;

#[test]
fn encode_then_parse_round_trips_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a b.osz");
    let b = dir.path().join("skin.OSK");
    std::fs::write(&a, b"x").unwrap();
    std::fs::write(&b, b"x").unwrap();
    assert_eq!(parse(&encode(&[a.clone(), b.clone()])), vec![a, b]);
}

#[test]
fn parse_drops_everything_that_is_not_an_importable_absolute_file() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("ok.osz");
    let other = dir.path().join("note.txt");
    std::fs::write(&ok, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    let msg = format!("{}\r\n\nmissing.osz\n{}\n{}\n", ok.display(), other.display(), dir.path().join("gone.osk").display());
    assert_eq!(parse(&msg), vec![ok]);
    assert!(parse("").is_empty());
}

#[test]
fn launch_words_are_importable_only_when_all_are_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.osz");
    std::fs::write(&a, b"x").unwrap();
    let a = a.to_string_lossy().into_owned();
    assert!(all_importable(std::slice::from_ref(&a)));
    assert!(!all_importable(&[]));
    assert!(!all_importable(&[a, "map.osu".into()]));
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
