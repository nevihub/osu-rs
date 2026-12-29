//! Tests on tiny skins built inside the test: no local data, no lazer assets.

use image::{ImageFormat, Rgba, RgbaImage};
use osu_skin::elements::{CircleKind, Judgement, JudgementKind, SpinnerStyle};
use osu_skin::{
    AnimationSpec, Colour, FileSet, Font, HitSample, Skin, SkinConfig, SkinOptions, SkinStack, DEFAULT_COMBO_COLOURS,
};
use std::io::Cursor;

fn png(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
    let img = RgbaImage::from_pixel(w, h, Rgba(px));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn wav(samples: usize) -> Vec<u8> {
    let data_len = samples * 2;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // pcm
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&44100u32.to_le_bytes());
    v.extend_from_slice(&88200u32.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_len as u32).to_le_bytes());
    v.extend(std::iter::repeat_n(0u8, data_len));
    v
}

fn skin_with(files: Vec<(&str, Vec<u8>)>) -> Skin {
    skin_opts(files, SkinOptions::default())
}

fn skin_opts(files: Vec<(&str, Vec<u8>)>, o: SkinOptions) -> Skin {
    let mut set = FileSet::new();
    for (n, b) in files {
        set.insert_memory(n, b);
    }
    Skin::from_files("test", set, o).unwrap()
}

fn classic() -> SkinOptions {
    SkinOptions { is_classic_default: true, ..SkinOptions::default() }
}

fn ini(text: &str) -> (&'static str, Vec<u8>) {
    ("skin.ini", text.as_bytes().to_vec())
}

fn px(v: u8) -> Vec<u8> {
    png(4, 4, [v, v, v, 255])
}

// ---- skin.ini ------------------------------------------------------------------------------------------------

#[test]
fn byte_order_mark_is_dropped() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(b"[General]\r\nName: With BOM\r\nCursorRotate: 0\r\n");
    let c = SkinConfig::parse(&bytes);
    assert_eq!(c.name.as_deref(), Some("With BOM"));
    assert_eq!(c.cursor_rotate(), Some(false));
    // The header on the first line must be seen as a header: a [Colours] first line would otherwise be a key.
    let c = SkinConfig::parse(&[&[0xEF, 0xBB, 0xBF][..], b"[Colours]\nCombo1: 1,2,3\n"].concat());
    assert_eq!(c.custom_combo_colours, vec![Colour::new(1, 2, 3, 255)]);
    // Without a BOM the same bytes give the same result.
    let c = SkinConfig::parse(b"[Colours]\nCombo1: 1,2,3\n");
    assert_eq!(c.custom_combo_colours, vec![Colour::new(1, 2, 3, 255)]);
}

#[test]
fn utf16_with_bom_is_read() {
    let text = "[General]\nName: Wide\n";
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(SkinConfig::parse(&bytes).name.as_deref(), Some("Wide"));
}

#[test]
fn duplicate_sections_merge_and_later_lines_win() {
    let c = SkinConfig::parse(
        b"[General]\nName: First\nCursorRotate: 0\nSliderStyle: 2\n\n[Fonts]\nHitCirclePrefix: num\n\n[General]\nName: Second\nCursorRotate: 1\n",
    );
    assert_eq!(c.name.as_deref(), Some("Second"));
    assert_eq!(c.cursor_rotate(), Some(true));
    // keys of the first [General] that the second does not repeat stay
    assert_eq!(c.get_i32("SliderStyle"), Some(2));
    assert_eq!(c.hit_circle_prefix(), Some("num"));
}

#[test]
fn version_rules() {
    // no Version line in an existing skin.ini: 1.0, not latest
    let c = SkinConfig::parse(b"[General]\nName: x\n");
    assert_eq!(c.version(), 1.0);
    assert!(!c.is_latest_version);
    // latest
    let c = SkinConfig::parse(b"[General]\nVersion: latest\n");
    assert_eq!(c.version(), 2.7);
    assert!(c.is_latest_version);
    // a number
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: 2.5\n").version(), 2.5);
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: 2\n").version(), 2.0);
    // unparsable text, a sign, "Latest" (wrong case): the version stays 1.0
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: Latest\n").version(), 1.0);
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: -2\n").version(), 1.0);
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: 2,5\n").version(), 1.0);
    // a later bad Version does not undo an earlier good one
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: 2.5\nVersion: oops\n").version(), 2.5);
    // Version never shows up in the generic dictionary
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: 2.5\n").get_string("Version"), None);
    // a skin with no skin.ini at all is latest
    let s = skin_with(vec![]);
    assert_eq!(s.config().version(), 2.7);
    assert!(s.config().is_latest_version);
    // ...and one with an empty skin.ini is 1.0
    let s = skin_with(vec![ini("")]);
    assert_eq!(s.config().version(), 1.0);
}

#[test]
fn missing_values_default() {
    let s = skin_with(vec![]);
    let c = s.config();
    assert_eq!(c.cursor_rotate(), None);
    assert_eq!(c.hit_circle_overlay_above_number(), None);
    assert_eq!(c.combo_colours().unwrap(), &DEFAULT_COMBO_COLOURS[..]);
    assert_eq!(c.combo_colour(5), Some(DEFAULT_COMBO_COLOURS[1]));
    let stack = SkinStack::new(s, None);
    assert!(stack.cursor_rotate() && stack.cursor_expand() && stack.cursor_centre());
    assert_eq!(stack.font(Font::HitCircle).prefix, "default");
    assert_eq!(stack.font(Font::HitCircle).overlap, -2.0);
    assert_eq!(stack.font(Font::Score).prefix, "score");
    assert_eq!(stack.font(Font::Combo).prefix, "score");
    assert_eq!(stack.font(Font::Score).overlap, 0.0);
    assert_eq!(stack.font(Font::ScoreEntry).prefix, "scoreentry");
    assert_eq!(stack.font(Font::ScoreEntry).overlap, 1.0);
    assert_eq!(stack.slider_border(), Colour::WHITE);
    assert_eq!(stack.slider_track_override(), None);
    assert_eq!(stack.spinner_background(), Colour::new(100, 100, 100, 255));
    assert_eq!(stack.star_break_additive(), Colour::new(255, 182, 193, 255));
    assert_eq!(stack.combo_colour(0), DEFAULT_COMBO_COLOURS[0]);
}

#[test]
fn colours_and_combo_colours() {
    let c = SkinConfig::parse(
        b"[Colours]\nCombo1: 10, 20, 30    // purple\nCombo2:1,2,3,4\nCombo9: 9,9,9\nComboX: 8,8,8\nSliderBorder: 255,255,255\nSliderTrackOverride: 5, 5, 35\nBad: 300,1,1\nWorse: 1,2\nCombo3: 7,7,7\nCombo1: 11,11,11\n",
    );
    // Combo1 repeated appends again (file order); alpha is ignored outside [CatchTheBeat]
    assert_eq!(
        c.custom_combo_colours,
        vec![Colour::new(10, 20, 30, 255), Colour::new(1, 2, 3, 255), Colour::new(7, 7, 7, 255), Colour::new(11, 11, 11, 255)]
    );
    // Combo9 is out of range and is stored by key like any other colour
    assert_eq!(c.colour("Combo9"), Some(Colour::new(9, 9, 9, 255)));
    assert_eq!(c.colour("ComboX"), Some(Colour::new(8, 8, 8, 255)));
    assert_eq!(c.slider_border(), Some(Colour::WHITE));
    assert_eq!(c.slider_track_override(), Some(Colour::new(5, 5, 35, 255)));
    // a component over 255 or a missing component drops the whole line
    assert_eq!(c.colour("Bad"), None);
    assert_eq!(c.colour("Worse"), None);
    assert_eq!(c.combo_colour(5), Some(Colour::new(1, 2, 3, 255))); // 5 % 4 = 1
    // [CatchTheBeat] reads colours with alpha and feeds the same lists
    let c = SkinConfig::parse(b"[CatchTheBeat]\nHyperDash: 1,2,3,4\nCombo1: 9,9,9,9\n");
    assert_eq!(c.colour("HyperDash"), Some(Colour::new(1, 2, 3, 4)));
    assert_eq!(c.custom_combo_colours, vec![Colour::new(9, 9, 9, 9)]);
}

#[test]
fn comments_sections_and_unknown_keys() {
    let c = SkinConfig::parse(
        b"// comment\nCursorRotate: 0 // trailing\n[Unknown]\nFoo: bar\n[Metadata]\nTags: a // b\n[Fonts]\nScorePrefix: big\nScoreOverlap: 3.5\nweird line without colon\n: no key\n",
    );
    // an unknown section leaves the parser in [General]; every other section's keys share one dictionary
    assert_eq!(c.get_string("Foo"), Some("bar"));
    assert_eq!(c.cursor_rotate(), Some(false));
    // comments are kept in [Metadata]
    assert_eq!(c.get_string("Tags"), Some("a // b"));
    assert_eq!(c.score_prefix(), Some("big"));
    assert_eq!(c.score_overlap(), Some(3.5));
    // a line without ':' is a key with an empty value; a line with an empty key is dropped
    assert_eq!(c.get_string("weird line without colon"), Some(""));
    assert_eq!(c.get_string(""), None);
    // keys are case-sensitive
    assert_eq!(c.get_string("scoreprefix"), None);
    // a header must start with '[' and end with ']' with no leading space
    let c = SkinConfig::parse(b" [Colours]\nCombo1: 1,2,3\n");
    assert!(c.custom_combo_colours.is_empty());
}

#[test]
fn boolean_and_number_lookups_follow_lazer() {
    let c = SkinConfig::parse(
        b"[General]\nA: 1\nB: 0\nC: 2\nD: True\nE: false\nF: yes\nG: 1.0\nH: -1\nAnimationFramerate: 24\nI: 1,5\nJ:  .5\nK: 1e2\nL: abc\n",
    );
    assert_eq!(c.get_bool("A"), Some(true));
    assert_eq!(c.get_bool("B"), Some(false));
    assert_eq!(c.get_bool("C"), Some(true)); // "or in some cases 2"
    assert_eq!(c.get_bool("D"), Some(true));
    assert_eq!(c.get_bool("E"), Some(false));
    assert_eq!(c.get_bool("F"), None);
    assert_eq!(c.get_bool("G"), None);
    assert_eq!(c.get_bool("H"), Some(true));
    assert_eq!(c.animation_framerate(), Some(24));
    assert_eq!(c.get_f32("I"), Some(15.0)); // AllowThousands
    assert_eq!(c.get_f32("J"), Some(0.5));
    assert_eq!(c.get_f32("K"), Some(100.0));
    assert_eq!(c.get_f32("L"), None);
    assert_eq!(c.get_i32("G"), None);
}

#[test]
fn misspelled_overlay_key_is_accepted() {
    let c = SkinConfig::parse(b"[General]\nHitCircleOverlayAboveNumer: 0\n");
    assert_eq!(c.hit_circle_overlay_above_number(), Some(false));
    // the correct spelling wins over the typo
    let c = SkinConfig::parse(b"[General]\nHitCircleOverlayAboveNumer: 0\nHitCircleOverlayAboveNumber: 1\n");
    assert_eq!(c.hit_circle_overlay_above_number(), Some(true));
    // an unparsable correct key falls through to the typo
    let c = SkinConfig::parse(b"[General]\nHitCircleOverlayAboveNumber: maybe\nHitCircleOverlayAboveNumer: 0\n");
    assert_eq!(c.hit_circle_overlay_above_number(), Some(false));
    // through the stack, with the 'true' default
    let stack = SkinStack::new(skin_with(vec![ini("[General]\nHitCircleOverlayAboveNumer: 0\n"), ("hitcircle.png", px(1))]), None);
    assert!(!stack.circle(CircleKind::HitCircle).unwrap().unwrap().overlay_above_number);
    let stack = SkinStack::new(skin_with(vec![ini(""), ("hitcircle.png", px(1))]), None);
    assert!(stack.circle(CircleKind::HitCircle).unwrap().unwrap().overlay_above_number);
}

// ---- textures --------------------------------------------------------------------------------------------------

#[test]
fn lookup_is_case_insensitive_and_slash_agnostic() {
    let s = skin_with(vec![("HitCircle.PNG", png(8, 6, [255, 0, 0, 255])), ("Sub\\Dir/Thing.png", png(2, 2, [0, 255, 0, 255]))]);
    let t = s.texture("hitcircle").unwrap().unwrap();
    assert_eq!((t.width, t.height, t.scale), (8, 6, 1.0));
    assert_eq!(t.file, "HitCircle.PNG");
    assert_eq!(&t.rgba[0..4], &[255, 0, 0, 255]);
    assert!(s.texture("sub/dir/thing").unwrap().is_some());
    assert!(s.texture("SUB\\DIR\\THING").unwrap().is_some());
    assert!(s.texture("nothing").unwrap().is_none());
    assert!(s.texture("").unwrap().is_none());
}

#[test]
fn two_x_file_wins_and_halves_the_display_size() {
    let s = skin_with(vec![
        ("hitcircle.png", png(10, 10, [1, 1, 1, 255])),
        ("hitcircle@2x.png", png(20, 20, [2, 2, 2, 255])),
        ("only1x.png", png(10, 10, [3, 3, 3, 255])),
        ("only2x@2x.png", png(40, 30, [4, 4, 4, 255])),
    ]);
    let t = s.texture("hitcircle").unwrap().unwrap();
    assert_eq!((t.width, t.scale, t.file.as_str()), (20, 2.0, "hitcircle@2x.png"));
    assert_eq!((t.display_width(), t.display_height()), (10.0, 10.0));
    let t = s.texture("only1x").unwrap().unwrap();
    assert_eq!((t.width, t.scale), (10, 1.0));
    let t = s.texture("only2x").unwrap().unwrap();
    assert_eq!((t.width, t.height, t.scale), (40, 30, 2.0));
    assert_eq!((t.display_width(), t.display_height()), (20.0, 15.0));
    // a name that carries @2x is stripped first, then looked up the same way
    assert_eq!(s.texture("hitcircle@2x").unwrap().unwrap().scale, 2.0);
    // a beatmap-skin style source ignores @2x files entirely
    let s = skin_opts(
        vec![("hitcircle.png", png(10, 10, [1, 1, 1, 255])), ("hitcircle@2x.png", png(20, 20, [2, 2, 2, 255]))],
        SkinOptions { allow_high_resolution_sprites: false, ..SkinOptions::default() },
    );
    assert_eq!(s.texture("hitcircle").unwrap().unwrap().width, 10);
}

#[test]
fn png_then_jpg_and_a_broken_file_hides_the_next_candidate() {
    let mut jpg = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 5, Rgba([200, 100, 50, 255])))
        .to_rgb8()
        .write_to(&mut jpg, ImageFormat::Jpeg)
        .unwrap();
    let s = skin_with(vec![
        ("pic.jpg", jpg.into_inner()),
        ("both.png", png(3, 3, [9, 9, 9, 255])),
        ("both.jpg", png(7, 7, [8, 8, 8, 255])), // the png candidate comes first
        ("broken.png", vec![1, 2, 3]),
        ("broken.jpg", png(2, 2, [1, 1, 1, 255])),
    ]);
    let t = s.texture("pic").unwrap().unwrap();
    assert_eq!((t.width, t.height), (5, 5));
    assert_eq!(s.texture("both").unwrap().unwrap().width, 3);
    // lazer stops at the first existing file; if it does not decode there is no texture
    assert!(s.texture("broken").unwrap().is_none());
    assert_eq!(s.problems().len(), 1);
}

#[test]
fn alpha_is_straight() {
    let s = skin_with(vec![("a.png", png(1, 1, [200, 100, 50, 128]))]);
    let t = s.texture("a").unwrap().unwrap();
    assert_eq!(&t.rgba[..], &[200, 100, 50, 128]);
    assert!(t.is_placeholder());
}

#[test]
fn max_size_crops_the_centre() {
    let s = skin_with(vec![("big.png", png(300, 100, [5, 5, 5, 255]))]);
    let t = s.texture("big").unwrap().unwrap();
    let c = t.with_max_size((128.0, 128.0));
    assert_eq!((c.width, c.height), (128, 100));
    let fits = t.with_max_size((400.0, 400.0));
    assert_eq!((fits.width, fits.height), (300, 100));
    // @2x: the cap is in display units, so 2x pixels
    let s = skin_with(vec![("big@2x.png", png(600, 100, [5, 5, 5, 255]))]);
    let c = s.texture("big").unwrap().unwrap().with_max_size((128.0, 128.0));
    assert_eq!((c.width, c.height, c.scale), (256, 100, 2.0));
}

#[test]
fn evicting_a_decode_drops_it_and_the_next_lookup_decodes_again() {
    let stack = stack_of(vec![
        ("a.png".into(), png(4, 4, [255, 0, 0, 255])),
        ("b.png".into(), png(6, 2, [0, 255, 0, 255])),
    ]);
    let a = stack.texture("a").unwrap().unwrap().value;
    let _b = stack.texture("b").unwrap().unwrap().value;
    assert_eq!(stack.cache_stats(), (2, 4 * 4 * 4 + 6 * 2 * 4));
    // Evicting one decode leaves the other's entry (a holder outside the cache keeps its pixels).
    stack.evict_texture(&a);
    assert_eq!(stack.cache_stats(), (1, 6 * 2 * 4));
    assert_eq!(&a.rgba[0..4], &[255, 0, 0, 255]);
    // The next lookup decodes again: the same pixels, a fresh allocation.
    let a2 = stack.texture("a").unwrap().unwrap().value;
    assert!(!std::sync::Arc::ptr_eq(&a, &a2));
    assert_eq!(&a2.rgba[..], &a.rgba[..]);
    // Clearing drops every layer's decodes; lookups still answer.
    stack.clear_cache();
    assert_eq!(stack.cache_stats(), (0, 0));
    assert_eq!(stack.texture("b").unwrap().unwrap().value.rgba.len(), 6 * 2 * 4);
}

// ---- animations --------------------------------------------------------------------------------------------------

fn stack_of(files: Vec<(String, Vec<u8>)>) -> SkinStack {
    let mut set = FileSet::new();
    for (n, b) in files {
        set.insert_memory(&n, b);
    }
    SkinStack::new(Skin::from_files("t", set, SkinOptions::default()).unwrap(), None)
}

fn frames(n: usize, ini_text: &str) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = (0..n).map(|i| (format!("followpoint-{i}.png"), px(i as u8))).collect();
    v.push(("skin.ini".into(), ini_text.as_bytes().to_vec()));
    v
}

#[test]
fn animation_frames_and_frame_rate() {
    // 4 frames, no AnimationFramerate: followpoint applies the config rate, so the whole animation takes 1 s
    let a = stack_of(frames(4, "[General]\n")).follow_point().unwrap().unwrap();
    assert_eq!(a.frames.len(), 4);
    assert_eq!(a.frame_length_ms, Some(250.0));
    assert!(a.looping);
    // with AnimationFramerate
    let a = stack_of(frames(4, "[General]\nAnimationFramerate: 20\n")).follow_point().unwrap().unwrap();
    assert_eq!(a.frame_length_ms, Some(50.0));
    // zero falls back to count
    let a = stack_of(frames(2, "[General]\nAnimationFramerate: 0\n")).follow_point().unwrap().unwrap();
    assert_eq!(a.frame_length_ms, Some(500.0));
    // a judgement does not apply the config rate: 60 fps
    let stack = stack_of(vec![
        ("hit300-0.png".into(), px(1)),
        ("hit300-1.png".into(), px(2)),
        ("skin.ini".into(), b"[General]\nAnimationFramerate: 20\n".to_vec()),
    ]);
    let Judgement::Animation { animation, particle } = stack.judgement(JudgementKind::Great).unwrap().unwrap().value else {
        panic!()
    };
    assert_eq!(animation.frames.len(), 2);
    assert!((animation.frame_length_ms.unwrap() - 1000.0 / 60.0).abs() < 1e-9);
    assert!(particle.is_none());
    assert_eq!(animation.frame_length_ms, Some(1000.0 / 60.0));
}

#[test]
fn animation_frame_length_precision_and_defaults_match_lazer() {
    // `LegacySkinExtensions.getFrameLength(applyConfigFrameRate: true)`: `1000f / textureCount` and
    // `1000f / iniRate.Value` are float divisions widened to double; without apply the default is `1000 / 60d`.
    let a = stack_of(frames(3, "[General]\n")).follow_point().unwrap().unwrap();
    assert_eq!(a.frame_length_ms, Some(f64::from(1000.0f32 / 3.0)));
    assert_ne!(a.frame_length_ms, Some(1000.0 / 3.0));
    let a = stack_of(frames(4, "[General]\nAnimationFramerate: 60\n")).follow_point().unwrap().unwrap();
    assert_eq!(a.frame_length_ms, Some(f64::from(1000.0f32 / 60.0f32)));
    assert_ne!(a.frame_length_ms, Some(1000.0 / 60.0));
    let a = stack_of(frames(2, "[General]\nAnimationFramerate: -24\n")).follow_point().unwrap().unwrap();
    assert_eq!(a.frame_length_ms, Some(500.0));
    // scorebar-colour applies the config rate too, on the layer that supplies scorebar-bg.
    let stack = stack_of(vec![
        ("scorebar-bg.png".into(), px(1)),
        ("scorebar-colour-0.png".into(), px(1)),
        ("scorebar-colour-1.png".into(), px(2)),
        ("scorebar-colour-2.png".into(), px(3)),
    ]);
    assert_eq!(stack.health_bar().unwrap().unwrap().fill.unwrap().frame_length_ms, Some(f64::from(1000.0f32 / 3.0)));
}

#[test]
fn single_image_gap_and_priority() {
    // a single image is a sprite, not an animation
    let a = stack_of(vec![("followpoint.png".into(), px(1))]).follow_point().unwrap().unwrap();
    assert_eq!((a.frames.len(), a.frame_length_ms), (1, None));
    // a gap ends the frame list
    let stack = stack_of(vec![("followpoint-0.png".into(), px(1)), ("followpoint-2.png".into(), px(1))]);
    assert_eq!(stack.follow_point().unwrap().unwrap().frames.len(), 1);
    // `name-0` wins over plain `name`
    let stack = stack_of(vec![("followpoint.png".into(), png(9, 9, [1, 1, 1, 255])), ("followpoint-0.png".into(), px(1))]);
    assert_eq!(stack.follow_point().unwrap().unwrap().frames[0].width, 4);
    // capped at 128x64 display units
    let stack = stack_of(vec![("followpoint.png".into(), png(500, 500, [1, 1, 1, 255]))]);
    let f = &stack.follow_point().unwrap().unwrap().frames[0];
    assert_eq!((f.width, f.height), (128, 64));
}

#[test]
fn slider_ball_frames_have_no_separator_and_come_from_one_layer() {
    let user = skin_with(vec![
        ("sliderb0.png", px(1)),
        ("sliderb1.png", px(2)),
        ini("[Colours]\nSliderBall: 9,8,7\n[General]\nAllowSliderBallTint: 1\n"),
    ]);
    let fallback = skin_opts(vec![("sliderb-nd.png", px(1)), ("sliderb0.png", px(0))], classic());
    let stack = SkinStack::new(user, Some(fallback));
    let b = stack.slider_ball().unwrap().unwrap();
    assert_eq!(b.layer, 0);
    assert_eq!(b.frames.len(), 2);
    assert!(b.nd.is_none(), "sliderb-nd is read from the providing layer only");
    assert_eq!(b.colour, Colour::new(9, 8, 7, 255));
    assert!(b.allow_tint);
    // no sliderb in the user skin: the fallback provides all of it, with the classic defaults
    let stack = SkinStack::new(skin_with(vec![]), Some(skin_opts(vec![("sliderb0.png", px(0))], classic())));
    let b = stack.slider_ball().unwrap().unwrap();
    assert_eq!(b.layer, 1);
    assert_eq!(b.colour, Colour::new(2, 170, 255, 255));
    assert!(b.allow_tint);
}

// ---- fallback chain --------------------------------------------------------------------------------------------

#[test]
fn fallback_is_used_for_missing_elements_but_a_placeholder_counts_as_found() {
    let user = skin_with(vec![("hit300.png", png(1, 1, [0, 0, 0, 0])), ("hitcircle.png", px(1))]);
    let fb = skin_opts(
        vec![
            ("hit300.png", px(2)),
            ("hit100.png", px(3)),
            ("hitcircle.png", px(4)),
            ("hitcircleoverlay.png", px(5)),
        ],
        classic(),
    );
    let stack = SkinStack::new(user, Some(fb));
    let g = stack.judgement(JudgementKind::Great).unwrap().unwrap();
    assert_eq!(g.layer, 0);
    let Judgement::Animation { animation, .. } = g.value else { panic!() };
    assert!(animation.frames[0].is_placeholder());
    let o = stack.judgement(JudgementKind::Ok).unwrap().unwrap();
    assert_eq!(o.layer, 1);
    // the hit circle is the user's, its missing overlay comes from the fallback (chain lookup)
    let c = stack.circle(CircleKind::HitCircle).unwrap().unwrap();
    assert_eq!(c.circle.as_ref().unwrap().layer, 0);
    assert_eq!(c.overlay.as_ref().unwrap().layer, 1);
    // no skin has the image
    assert!(stack.texture("approachcircle").unwrap().is_none());
    assert!(stack.judgement(JudgementKind::Miss).unwrap().is_none());
}

#[test]
fn slider_circle_prefix_rule() {
    // user has hitcircle + sliderstartcircle but no sliderstartcircleoverlay; fallback has hitcircleoverlay only
    let user = skin_with(vec![("hitcircle.png", px(1)), ("sliderstartcircle.png", px(2))]);
    let fb = skin_with(vec![("hitcircleoverlay.png", px(3))]);
    let stack = SkinStack::new(user, Some(fb));
    let head = stack.circle(CircleKind::SliderHead).unwrap().unwrap();
    assert_eq!(head.circle_name, "sliderstartcircle");
    assert!(head.overlay.is_none(), "a prefixed circle never falls back to hitcircleoverlay");
    let plain = stack.circle(CircleKind::HitCircle).unwrap().unwrap();
    assert_eq!(plain.circle_name, "hitcircle");
    assert!(plain.overlay.is_some());
    let tail = stack.circle(CircleKind::SliderTail).unwrap().unwrap();
    assert_eq!(tail.circle_name, "hitcircle", "no sliderendcircle in the providing layer");
    assert!(!tail.has_number);
    // the prefixed image counts only in the layer that has hitcircle
    let user = skin_with(vec![("hitcircle.png", px(1))]);
    let fb = skin_with(vec![("sliderstartcircle.png", px(2))]);
    let stack = SkinStack::new(user, Some(fb));
    assert_eq!(stack.circle(CircleKind::SliderHead).unwrap().unwrap().circle_name, "hitcircle");
    // nobody has hitcircle: no legacy circle at all
    let stack = SkinStack::new(skin_with(vec![]), None);
    assert!(stack.circle(CircleKind::HitCircle).unwrap().is_none());
}

#[test]
fn spinner_style_choice() {
    let new_style = skin_with(vec![("spinner-top.png", px(1))]);
    let s = SkinStack::new(new_style, None).spinner().unwrap().unwrap();
    assert_eq!(s.style, SpinnerStyle::NewStyle);
    assert!(s.approach_circle);
    let old_style = skin_with(vec![("spinner-top.png", px(1)), ("spinner-background.png", px(1))]);
    assert_eq!(SkinStack::new(old_style, None).spinner().unwrap().unwrap().style, SpinnerStyle::OldStyle);
    // classic fallback supplies spinner-top: new style, and no approach circle
    let stack = SkinStack::new(skin_with(vec![]), Some(skin_opts(vec![("spinner-top.png", px(1))], classic())));
    let s = stack.spinner().unwrap().unwrap();
    assert_eq!(s.gate_layer, 1);
    assert!(!s.approach_circle);
    assert!(SkinStack::new(skin_with(vec![]), None).spinner().unwrap().is_none());
}

#[test]
fn old_skins_use_sliderpoint_images() {
    let old = skin_with(vec![ini("[General]\nVersion: 1\n"), ("sliderpoint30.png", px(1))]);
    let stack = SkinStack::new(old, None);
    assert!(matches!(stack.judgement(JudgementKind::LargeTickHit).unwrap().unwrap().value, Judgement::SliderPoint(_)));
    assert!(stack.judgement(JudgementKind::SliderTailHit).unwrap().is_none()); // no sliderpoint10
    // a missing miss image does not fall to the next layer when the skin has the hit image
    let stack = SkinStack::new(
        skin_with(vec![ini("[General]\nVersion: 1\n"), ("sliderpoint30.png", px(1))]),
        Some(skin_with(vec![("slidertickmiss.png", px(1))])),
    );
    assert!(matches!(stack.judgement(JudgementKind::LargeTickMiss).unwrap().unwrap().value, Judgement::Nothing));
    // a newer skin ignores sliderpoint images
    let new = skin_with(vec![ini("[General]\nVersion: 2.5\n"), ("sliderpoint30.png", px(1))]);
    assert!(SkinStack::new(new, None).judgement(JudgementKind::LargeTickHit).unwrap().is_none());
}

#[test]
fn hit_circle_number_font_gate() {
    let user = skin_with(vec![ini("[Fonts]\nHitCirclePrefix: mine\nHitCircleOverlap: 7\n")]);
    let fb = skin_with(vec![("default-0.png", px(1)), ("default-5.png", px(1))]);
    let stack = SkinStack::new(user, Some(fb));
    // layer 1 has its own `default-0`, so the text is skinned...
    let n = stack.hit_circle_number().unwrap().unwrap();
    assert_eq!(n.provider_layer, 1);
    // ...but the glyphs are looked up with the user's prefix, which has no images
    assert_eq!(n.spec.prefix, "mine");
    assert_eq!(n.spec.overlap, 7.0);
    assert!(stack.glyph("mine", '5', None).unwrap().is_none());
    assert!(stack.glyph("default", '5', None).unwrap().is_some());
    assert!(stack.glyph("default", '7', None).unwrap().is_none());
}

#[test]
fn glyph_names() {
    let s = skin_with(vec![
        ("score-comma.png", px(1)),
        ("score-dot.png", px(1)),
        ("score-percent.png", px(1)),
        ("score-x.png", px(1)),
        ("score-0.png", px(1)),
    ]);
    let stack = SkinStack::new(s, None);
    for c in [',', '.', '%', 'x', '0'] {
        assert!(stack.glyph("score", c, None).unwrap().is_some(), "{c}");
    }
    assert!(stack.glyph("score", '1', None).unwrap().is_none());
    assert!(stack.has_font(Font::Score).unwrap());
}

// ---- sounds ------------------------------------------------------------------------------------------------------

#[test]
fn silent_samples() {
    // a header-only wav (44 bytes), an empty file, a real one
    let header_only = wav(0);
    assert_eq!(header_only.len(), 44);
    let s = skin_with(vec![
        ("normal-hitclap.wav", header_only),
        ("normal-hitnormal.wav", Vec::new()),
        ("normal-hitwhistle.wav", wav(100)),
    ]);
    let clap = s.sample(&["Gameplay/normal-hitclap"]).unwrap().unwrap();
    assert!(clap.silent);
    assert_eq!(clap.file.as_deref(), Some("normal-hitclap.wav"));
    assert!(s.sample(&["normal-hitnormal"]).unwrap().unwrap().silent);
    let w = s.sample(&["normal-hitwhistle"]).unwrap().unwrap();
    assert!(!w.silent);
    assert_eq!(w.bytes.len(), 44 + 200);
    // is_silent on its own
    assert!(osu_skin::is_silent(&[]));
    assert!(!osu_skin::is_silent(b"ID3 an mp3"));
}

#[test]
fn silent_sample_ends_the_search() {
    let user = skin_with(vec![("normal-hitnormal.wav", wav(0))]);
    let fb = skin_with(vec![("normal-hitnormal.wav", wav(50))]);
    let stack = SkinStack::new(user, Some(fb));
    let got = stack.hit_sample(&HitSample::new("normal", "hitnormal")).unwrap().unwrap();
    assert_eq!(got.layer, 0);
    assert!(got.value.silent);
}

#[test]
fn sample_extension_order_and_universal_name() {
    let s = skin_with(vec![
        ("soft-hitnormal.ogg", vec![1]),
        ("soft-hitnormal.mp3", vec![2]),
        ("soft-hitnormal.wav", wav(5)),
        ("drum-hitfinish.ogg", vec![3]),
        ("drum-hitfinish.mp3", vec![4]),
        ("hitclap.wav", wav(5)),
        ("SubDir/Thing.WAV", wav(5)),
    ]);
    // wav, then mp3, then ogg
    assert_eq!(s.hit_sample(&HitSample::new("soft", "hitnormal")).unwrap().unwrap().file.as_deref(), Some("soft-hitnormal.wav"));
    assert_eq!(s.hit_sample(&HitSample::new("drum", "hitfinish")).unwrap().unwrap().file.as_deref(), Some("drum-hitfinish.mp3"));
    // the bank-less "universal" sample is the last resort
    let got = s.hit_sample(&HitSample::new("normal", "hitclap")).unwrap().unwrap();
    assert_eq!(got.file.as_deref(), Some("hitclap.wav"));
    assert_eq!(got.lookup, "hitclap");
    assert!(s.hit_sample(&HitSample::new("normal", "hitwhistle")).unwrap().is_none());
    // a lookup name with a folder is tried whole, then by its last piece; the extension case does not matter
    assert!(s.sample(&["Skins/SubDir/Thing"]).unwrap().is_none());
    assert!(s.sample(&["SubDir/Thing"]).unwrap().is_some());
    assert!(s.sample(&["Gameplay/Thing"]).unwrap().is_none());
    assert!(s.sample(&["Gameplay/SubDir/Thing"]).unwrap().is_none());
}

#[test]
fn sample_set_suffix_rules() {
    let files = vec![("normal-hitnormal.wav", wav(1)), ("normal-hitnormal2.wav", wav(2)), ("normal-hitnormal3.wav", wav(3))];
    let mut set = HitSample::new("normal", "hitnormal");
    set.suffix = Some("2".into());
    // a user skin cannot use custom banks: the suffixed file is ignored
    let user = skin_with(files.clone());
    assert_eq!(user.hit_sample(&set).unwrap().unwrap().file.as_deref(), Some("normal-hitnormal.wav"));
    // a beatmap skin MUST use the suffix
    let beatmap = skin_opts(files, SkinOptions { use_custom_sample_banks: true, ..SkinOptions::default() });
    assert_eq!(beatmap.hit_sample(&set).unwrap().unwrap().file.as_deref(), Some("normal-hitnormal2.wav"));
    // and finds nothing when it has no suffixed file (not the plain one)
    let beatmap = skin_opts(vec![("normal-hitnormal.wav", wav(1))], SkinOptions { use_custom_sample_banks: true, ..SkinOptions::default() });
    assert!(beatmap.hit_sample(&set).unwrap().is_none());
    let names = set.legacy_lookup_names(false);
    assert_eq!(names, vec!["Gameplay/normal-hitnormal", "normal-hitnormal", "Gameplay/hitnormal", "hitnormal", "hitnormal"]);
}

#[test]
fn layered_hit_sounds_switch() {
    let user = skin_with(vec![ini("[General]\nLayeredHitSounds: 0\n"), ("normal-hitnormal.wav", wav(5))]);
    let mut layered = HitSample::new("normal", "hitnormal");
    layered.is_layered = true;
    let s = user.hit_sample_with_layering(&layered).unwrap().unwrap();
    assert!(s.silent && s.file.is_none());
    // a non-layered sample is unaffected
    assert!(!user.hit_sample_with_layering(&HitSample::new("normal", "hitnormal")).unwrap().unwrap().silent);
}

#[test]
fn animation_spec_defaults() {
    let spec = AnimationSpec::new("x", true, false);
    assert_eq!((spec.separator, spec.apply_config_frame_rate, spec.max_size), ("-", false, None));
}

#[test]
fn skin_ini_is_found_without_regard_to_case_but_only_in_the_root() {
    let s = skin_with(vec![("SKIN.INI", b"[General]\nName: Upper\n".to_vec())]);
    assert_eq!(s.config().name.as_deref(), Some("Upper"));
    let s = skin_with(vec![("sub/skin.ini", b"[General]\nName: Nested\n".to_vec())]);
    assert_eq!(s.config().name, None);
    assert_eq!(s.config().version(), 2.7);
}

/// Every lookup that reads the skin's `Version`, at 1.0, 2.0, 2.5 and latest (2.7):
/// - lazer: OsuLegacySkinTransformer.getSliderPointTexture: `sliderpointNN` only below 2.0;
/// - lazer: LegacyReverseArrow: rotates at 1.0 and below;
#[test]
fn version_gates_at_1_2_2_5_latest() {
    for (text, v, old_points, rotates) in [("1.0", 1.0, true, true), ("2.0", 2.0, false, false), ("2.5", 2.5, false, false), ("latest", 2.7, false, false)] {
        let skin = skin_with(vec![
            ini(&format!("[General]\nVersion: {text}\n")),
            ("sliderpoint30.png", px(1)),
            ("hitcircle.png", px(1)),
            ("reversearrow.png", px(1)),
        ]);
        let stack = SkinStack::new(skin, None);
        assert_eq!(stack.version(), v, "{text}");
        let tick = stack.judgement(JudgementKind::LargeTickHit).unwrap();
        assert_eq!(tick.is_some(), old_points, "{text}: sliderpoint30");
        assert_eq!(stack.reverse_arrow().unwrap().unwrap().rotates, rotates, "{text}: arrow");
    }
    // no Version line in an existing skin.ini: 1.0; no skin.ini at all: latest
    let stack = SkinStack::new(skin_with(vec![ini("[General]\nName: x\n")]), None);
    assert_eq!(stack.version(), 1.0);
    assert_eq!(SkinStack::new(skin_with(vec![]), None).version(), 2.7);
}

/// lazer: LegacyNewStyleSpinner loads glow, bottom, top, middle2, middle and (unless the classic skin supplies
/// `spinner-top`) the approach circle; LegacyJudgementPieceNew needs the layer's own particle image.
#[test]
fn new_style_spinner_parts_and_particle_judgement() {
    let names = ["spinner-glow", "spinner-bottom", "spinner-top", "spinner-middle2", "spinner-middle", "spinner-approachcircle"];
    let files: Vec<(String, Vec<u8>)> = names.iter().map(|n| (format!("{n}.png"), px(1))).collect();
    let skin = skin_with(files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect());
    let s = SkinStack::new(skin, None).spinner().unwrap().unwrap();
    assert_eq!(s.style, SpinnerStyle::NewStyle);
    for n in names {
        assert!(s.parts.iter().any(|(p, t)| p == n && t.is_some()), "{n} missing from the parts");
    }
    let hits = skin_with(vec![("hit300.png", px(1)), ("particle300.png", px(2)), ("hit100.png", px(1))]);
    let stack = SkinStack::new(hits, None);
    let great = stack.judgement(JudgementKind::Great).unwrap().unwrap().value;
    assert!(matches!(great, Judgement::Animation { particle: Some(_), .. }));
    // `hit100` has no `particle100`: the old piece
    let ok = stack.judgement(JudgementKind::Ok).unwrap().unwrap().value;
    assert!(matches!(ok, Judgement::Animation { particle: None, .. }));
}

// ---- the map's own skin (BeatmapSkinProvidingContainer) -------------------------------------------------------------

fn map_skin(files: Vec<(&str, Vec<u8>)>) -> Skin {
    skin_opts(files, SkinOptions { use_custom_sample_banks: true, allow_high_resolution_sprites: false, allow_default_combo_colours: false, ..SkinOptions::default() })
}

#[test]
fn the_maps_pictures_come_first_only_with_beatmap_skins_on() {
    let user = || skin_with(vec![ini("[General]\nVersion: 2.5\n"), ("hitcircle.png", px(1)), ("cursor.png", px(1))]);
    let map = || map_skin(vec![ini("[General]\nVersion: 1.0\n"), ("hitcircle.png", px(9)), ("hitcircle@2x.png", px(8))]);
    let on = SkinStack::new(user(), None).with_beatmap(map(), true, true);
    let t = on.texture("hitcircle").unwrap().unwrap();
    assert_eq!(t.layer, 0, "the map's picture answers first");
    assert_eq!(t.value.scale, 1.0, "no @2x in a beatmap skin");
    assert_eq!(on.texture("cursor").unwrap().unwrap().layer, 1, "what the map lacks falls to the user's skin");
    assert_eq!(on.user_layer(), 1);
    assert_eq!(on.version(), 2.5, "the map's version is never used");
    // BeatmapSkins off: nothing of the map's pictures, drawables or fonts answers
    let off = SkinStack::new(user(), None).with_beatmap(map(), false, true);
    assert_eq!(off.texture("hitcircle").unwrap().unwrap().layer, 1);
    assert!(off.animation_in_layer(0, &AnimationSpec::new("hitcircle", false, false)).unwrap().is_none());
    // both off: the stack is the user's alone
    let none = SkinStack::new(user(), None).with_beatmap(map(), false, false);
    assert_eq!((none.layers().len(), none.user_layer()), (1, 0));
}

#[test]
fn the_maps_colours_are_gated_by_beatmap_colours_not_beatmap_skins() {
    let user = || skin_with(vec![ini("[Colours]\nSliderBorder: 1,2,3\n")]);
    let map = || map_skin(vec![ini("[Colours]\nSliderBorder: 9,8,7\n")]);
    let colours_only = SkinStack::new(user(), None).with_beatmap(map(), false, true);
    assert_eq!(colours_only.slider_border(), Colour::new(9, 8, 7, 255));
    let skins_only = SkinStack::new(user(), None).with_beatmap(map(), true, false);
    assert_eq!(skins_only.slider_border(), Colour::new(1, 2, 3, 255), "BeatmapColours off keeps the map's colours out");
}
