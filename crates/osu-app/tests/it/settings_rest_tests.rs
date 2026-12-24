//! The settings panel is dropped for a play and built again by its next open: same settings, search, scroll, lists and pixels.
use super::*;
use osu_render::Renderer;

const WINDOW: [f32; 2] = [1280.0, 720.0];

fn with<R>(f: impl FnOnce(&mut LazerSettings) -> R) -> R {
    crate::hub::with(|h| f(h.lazer_options.as_mut().expect("a built panel")))
}

fn built() -> bool {
    crate::hub::with(|h| h.lazer_options.is_some())
}

/// Runs `n` frames of 17 ms.
fn run(n: usize) {
    with(|l| for _ in 0..n {
        l.manual_ms = Some(l.now() + 17.0);
        l.frame();
    });
}

/// Opens the panel (a new one starts its clock at 0) with nothing left to load and draws it once it has slid in.
fn open_and_shoot(host: &mut Renderer) -> Vec<u8> {
    assert!(ensure(WINDOW));
    with(|l| {
        l.manual_ms.get_or_insert(0.0);
        // no worker names a skin or a device of this computer into the picture
        l.skin_refresh = Some(mpsc::channel().1);
        l.device_refresh = Some(mpsc::channel().1);
    });
    assert!(toggle(WINDOW) && is_open());
    run(60);
    let mut scene = Scene::new();
    with(|l| l.draw(&mut scene));
    host.render(&scene).unwrap();
    host.read_pixels().unwrap().into_raw()
}

/// Pixels that differ, but for the rows of the wide buttons (their triangles are random in every build) and of the blinking caret.
fn changed(a: &[u8], b: &[u8], scroll: f64) -> usize {
    let (a, b): (Vec<_>, Vec<_>) = (a.chunks(1280 * 4).collect(), b.chunks(1280 * 4).collect());
    let purple: Vec<bool> = a.iter().map(|row| row.chunks(4).filter(|p| p[2].saturating_sub(p[1]) >= 25).count() > 150).collect();
    let caret = 98 - scroll.min(98.0) as usize; // the header scrolls away
    // two rows more on each side: the buttons' soft edges
    let rows: Vec<usize> = (0..720usize).filter(|y| !(caret..caret + 32).contains(y) && !purple[y.saturating_sub(2)..(y + 3).min(720)].contains(&true)).collect();
    assert!(rows.len() > 300, "enough of the panel is compared: {} rows", rows.len());
    let differ: Vec<_> = rows.iter().flat_map(|&y| (0..1280).map(move |x| (x, y))).filter(|&(x, y)| a[y][x * 4..x * 4 + 4] != b[y][x * 4..x * 4 + 4]).collect();
    println!("compared {} rows, differ: {:?}", rows.len(), &differ[..differ.len().min(20)]);
    differ.len()
}

fn close() {
    toggle(WINDOW);
    run(60);
    with(|l| assert!(!l.visible()));
}

#[derive(Debug, PartialEq)]
struct State {
    values: Vec<f64>,
    skin: Option<String>,
    skins: Vec<String>,
    devices: Vec<String>,
    keys: [String; 2],
    search: String,
    scroll: f64,
}

fn state() -> State {
    with(|l| {
        let m = &l.panel.model;

        State {
            values: vec![m.master.get(), m.music.get(), m.offset.get(), m.dim.get(), m.cursor_size.get(), m.window_mode.get() as f64, m.frame_limit.get() as f64, m.controls.get() as f64, f64::from(u8::from(m.hit_lighting.get()))],
            skin: m.skin.items().get(m.skin.get()).cloned(),
            skins: m.skin.items(),
            devices: m.output_device.items(),
            keys: [m.key_left.borrow().label.clone(), m.key_right.borrow().label.clone()],
            search: l.panel.search_text(),
            scroll: l.panel.scroll_position(),
        }
    })
}

#[test]
fn a_panel_dropped_for_a_play_opens_again_as_it_was() {
    let _lock = crate::scores::test_lock();
    if crate::skin::asset_dir().is_none() {
        eprintln!("SKIPPED: lazer's extracted resources are not here");
        return;
    }
    let mut host = pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    settings::update_live(|s| s.presentation = settings::Presentation::Lazer);
    SETTINGS_ASSETS.get_or_init(load_assets); // warmed, as in the app
    open_and_shoot(&mut host);
    // audio, graphics, gameplay and a key binding through the panel's own controls; then the skin list and a search
    with(|l| {
        let m = &l.panel.model;
        m.music.set(0.37);
        m.offset.set(-12.0);
        m.window_mode.set(1);
        m.dim.set(0.42);
        m.hit_lighting.set(true);
        m.push_key_change(true, KeyChoice { scan: 0x2f, label: "V".into() });
        l.refresh_skins(vec!["argon".into(), "Classic".into(), "Mine".into()]);
    });
    settings::update_live(|s| s.skin = Some("Mine".into()));
    run(2);
    rest();
    assert!(built(), "an open panel stays");

    close();
    let mut places = Vec::new();
    for (search, scroll) in [("", 0.0), ("", 700.0), ("vol", 0.0)] {
        with(|l| l.panel.restore_view(&mut l.tree, search, scroll));
        let set = settings::current();
        assert_eq!((set.music, set.offset_ms, set.dim, set.hit_lighting, set.skin.as_deref()), (0.37, -12.0, 0.42, true, Some("Mine")));
        // what the open shows with no drop in between
        let kept = open_and_shoot(&mut host);
        let before = state();
        assert_eq!((before.search.as_str(), before.scroll, before.skins.len(), before.keys[0].as_str()), (search, scroll, 3, "V"));
        close();

        for _ in 0..2 {
            rest();
            assert!(!built(), "the closed panel is gone in the play");
            prepare_panel((1280, 720));
            assert!(!built(), "the way back from a play does not wait for it");
            assert_eq!(settings::current(), set);
            let again = open_and_shoot(&mut host);
            assert_eq!(state(), before);
            assert_eq!(settings::current(), set);
            assert_eq!(changed(&kept, &again, scroll), 0, "changed pixels, search {search:?}, scroll {scroll}");
            close();
            places.push(osu_render::ui_places_taken());
        }
    }
    println!("atlas places after each rebuild: {places:?}");
    assert_eq!(places[1], places[0], "a rebuilt panel takes no new atlas places");
}
