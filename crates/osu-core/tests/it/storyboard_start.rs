//! `osu_core::storyboard_start`: the storyboard's earliest event time, against lazer's rules read from the source.

use osu_core::storyboard_start::*;

fn osu(events: &str) -> Vec<u8> {
    format!("osu file format v14\n\n[General]\nAudioFilename: a.mp3\n\n[Events]\n{events}\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n").into_bytes()
}

fn earliest(events: &str) -> Option<f64> {
    earliest_event_time(&osu(events), None)
}

#[test]
fn no_events_means_none() {
    assert_eq!(earliest("//Background and Video events\n0,0,\"bg.jpg\",0,0\n2,100,200"), None);
}

#[test]
fn a_sprite_starts_at_its_first_command() {
    assert_eq!(earliest("Sprite,Background,Centre,\"a.png\",320,240\n F,0,-3000,-2000,0,1"), Some(-3000.0));
    assert_eq!(earliest("Sprite,0,1,\"a.png\",320,240\n S,0,500,,1\n F,0,700,800,1,0"), Some(500.0));
}

#[test]
fn a_visible_alpha_command_after_a_hidden_noop_sets_the_start() {
    // 0 -> 0 at -5000 is a no-op; the sprite first shows at 1000, even though a move starts at -4000.
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n F,0,-5000,-4500,0,0\n M,0,-4000,-3000,0,0,10,10\n F,0,1000,1500,0,1";
    assert_eq!(earliest(ev), Some(1000.0));
    // a first alpha that already shows at its start keeps the earliest command of any kind
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n F,0,2000,2500,1,0\n M,0,-4000,-3000,0,0,10,10";
    assert_eq!(earliest(ev), Some(-4000.0));
    // only no-op alphas: falls back to the earliest transform
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n F,0,-5000,-4500,0,0\n S,0,300,400,1";
    assert_eq!(earliest(ev), Some(-5000.0));
}

#[test]
fn loops_count_from_the_loop_start() {
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n L,-2000,3\n  S,0,500,600,1\n  F,0,100,200,0,1";
    // the visible fade starts at -2000 + 100
    assert_eq!(earliest(ev), Some(-1900.0));
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n L,-2000,3\n  S,0,500,600,1\n F,0,0,50,0,0\n F,0,10,50,1,0";
    // alpha: commands 0->0 at 0, 1->0 at 10 (visible); first alpha starts at 0 -> real alpha start 10
    assert_eq!(earliest(ev), Some(10.0));
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n L,-2000,3\n  S,0,500,600,1";
    assert_eq!(earliest(ev), Some(-1500.0));
}

#[test]
fn triggers_do_not_count() {
    let ev = "Sprite,Foreground,Centre,\"a.png\",0,0\n T,HitSound,-9000,9000\n  F,0,-8000,-7000,0,1\n F,0,300,400,0,1";
    assert_eq!(earliest(ev), Some(300.0));
}

#[test]
fn a_sample_counts_at_its_time() {
    assert_eq!(earliest("5,-1200,0,\"s.wav\",100"), Some(-1200.0));
    assert_eq!(earliest("Sample,-1200,Foreground,\"s.wav\"\nSprite,0,1,\"a.png\",0,0\n F,0,50,60,0,1"), Some(-1200.0));
}

#[test]
fn a_video_is_ignored_but_a_sprite_after_it_counts() {
    assert_eq!(earliest("Video,-3000,\"v.avi\"\n F,0,-3000,-2000,0,1"), None);
    assert_eq!(earliest("1,-3000,\"v.mp4\"\nSprite,0,1,\"a.png\",0,0\n F,0,500,600,0,1"), Some(500.0));
    // a "video" with an image extension is dropped, and its commands attach to nothing
    assert_eq!(earliest("Video,-3000,\"v.jpg\"\n F,0,-3000,-2000,0,1"), None);
}

#[test]
fn a_sprite_with_no_commands_has_no_useful_start() {
    let t = earliest("Sprite,Background,Centre,\"a.png\",320,240");
    assert_eq!(t, Some(f64::MAX));
    assert_eq!(with_storyboard(-1167.0, t), -1167.0);
    assert_eq!(earliest("Sprite,0,1,\"a.png\",0,0\nSprite,0,1,\"b.png\",0,0\n F,0,40,50,0,1"), Some(40.0));
}

#[test]
fn variables_are_substituted_in_events() {
    let bytes = b"[Variables]\n$t=-2500\n$f=F,0\n\n[Events]\nSprite,0,1,\"a.png\",0,0\n $f,$t,-2000,0,1\n";
    assert_eq!(earliest_event_time(bytes, None), Some(-2500.0));
}

#[test]
fn nesting_uses_spaces_or_underscores_and_a_deep_line_keeps_the_loop() {
    let ev = "Sprite,0,1,\"a.png\",0,0\n_L,-1000,2\n__F,0,0,10,0,1\n_F,0,5000,5100,0,1";
    assert_eq!(earliest(ev), Some(-1000.0));
}

#[test]
fn bad_lines_are_skipped_like_lazer() {
    // unknown event, bad number and unknown command do not stop later lines
    let ev = "Wobble,1,2\nSprite,0,1,\"a.png\",abc,0\n F,0,-9000,-8000,0,1\nSprite,0,1,\"b.png\",0,0\n Q,0,-7000,-6000,1\n F,0,100,200,0,1";
    // the broken sprite line leaves no sprite, so its command goes nowhere
    assert_eq!(earliest(ev), Some(100.0));
}

#[test]
fn the_osb_adds_to_the_difficulty_and_shares_variables() {
    let map = osu("Sprite,0,1,\"a.png\",0,0\n F,0,2000,2100,0,1\n$x=1");
    let osb = b"[Variables]\n$s=-4000\n[Events]\nSprite,0,1,\"b.png\",0,0\n F,0,$s,0,0,1\n";
    assert_eq!(earliest_event_time(&map, Some(osb)), Some(-4000.0));
    assert_eq!(earliest_event_time(&map, None), Some(2000.0));
}

#[test]
fn the_main_osb_name_follows_stable() {
    assert_eq!(main_storyboard_file_name("Sati Akura", "Chikatto: Chika?", "Mikan", "audio.mp3"), "Sati Akura - Chikatto_ Chika_ (Mikan).osb");
    assert_eq!(main_storyboard_file_name("", "T", "", "sub/song.v2.mp3"), "song.v2.osb");
}

#[test]
fn utf16_and_bom_files_decode() {
    let mut b = vec![0xEF, 0xBB, 0xBF];
    b.extend_from_slice(&osu("Sprite,0,1,\"a.png\",0,0\n F,0,-100,0,0,1"));
    assert_eq!(earliest_event_time(&b, None), Some(-100.0));
}
