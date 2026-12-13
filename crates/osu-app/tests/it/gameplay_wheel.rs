//! The global Alt handler and the play/pause listener against lazer's gameplay-wheel trace.
use crate::common::{golden, root};
use osu_app::{lazer_settings::apply_change, scroll_input, settings::Settings};
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::settings::model::SettingChange;
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_lazer::volume::{MeterKind, VolumeAction, VolumeGlyphs, VolumeOverlay};
use osu_ui::*;
use winit::{dpi::PhysicalPosition, event::MouseScrollDelta, keyboard::ModifiersState};

#[test]
fn wheel_over_play_matches_lazer_through_pause_disable_and_modifier_changes() {
    let Some(trace) = golden("reference/golden/overlays/gameplay-wheel.json") else { return };
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let size = v2(1920.0, 1080.0);
    let root = tree.root();
    tree.set_size(root, size);
    let content = scaling_content(&mut tree, root);
    set_scaling(&mut tree, content, size);
    let mut input = InputManager::new();
    let mut t = -400.0;
    let mut overlay = VolumeOverlay::new(&mut tree, &mut input, content, VolumeGlyphs::load(&assets), [0.8, 0.6, 0.4, 0.2], t);
    let mut settings = Settings::default();
    let snapshots = trace["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 22);
    for snap in snapshots {
        let time = snap["time"].as_f64().unwrap();
        while t < time {
            t += trace["step_ms"].as_f64().unwrap();
            tree.set_clock_time(ClockId(0), t);
            let event = &snap["input"];
            if t == time && !event.is_null() {
                let flag = |key: &str| event[key].as_bool().unwrap();
                apply_change(&mut settings, &SettingChange::Flag("mouse_disable_wheel", flag("disabled")), &[], &[]);
                let mut mods = ModifiersState::empty();
                mods.set(ModifiersState::SHIFT, flag("shift"));
                mods.set(ModifiersState::ALT, flag("alt"));
                mods.set(ModifiersState::SUPER, flag("super"));
                mods.set(ModifiersState::CONTROL, flag("ctrl"));
                let x = event["dx"].as_f64().unwrap();
                let y = event["dy"].as_f64().unwrap();
                let mut wheel = if flag("precise") {
                    let px = scroll_input::PIXELS_PER_NOTCH;
                    MouseScrollDelta::PixelDelta(PhysicalPosition::new(x * px, y * px))
                } else {
                    MouseScrollDelta::LineDelta(x as f32, y as f32)
                };
                scroll_input::apply_shift(&mut wheel, mods.shift_key());
                let (delta, precise) = scroll_input::from_winit(&wheel);
                // As in Game::window_event, the global handler gets first refusal.
                let adjusted = delta.y != 0.0 && scroll_input::alt_volume(mods)
                    && overlay.adjust(VolumeAction::IncreaseVolume, f64::from(delta.y), precise, t);
                if !adjusted && scroll_input::gameplay_volume(delta.y, flag("paused"), settings.mouse_disable_wheel) {
                    overlay.adjust(VolumeAction::IncreaseVolume, f64::from(delta.y), precise, t);
                }
            }
            // OverlaysVolumeCommand.step parks the pointer away from the meters at time zero.
            let initial = [Input::MouseMove(v2(1700.0, 100.0))];
            input.update(&mut tree, t, if t == 0.0 { &initial } else { &[] });
            overlay.update(&mut tree, &mut input, t);
            tree.update();
            let _ = overlay.take_events();
        }
        let want = &snap["probe"];
        for (key, meter) in [
            ("master", MeterKind::Master), ("music", MeterKind::Music),
            ("effect", MeterKind::Effect), ("hitsound", MeterKind::Hitsound),
        ] {
            let actual = overlay.value(meter);
            assert!((actual - want[key].as_f64().unwrap()).abs() < 1e-8, "{time} ms {key} {actual}, expected {want}");
        }
        assert_eq!(overlay.is_visible(), want["visible"], "visible at {time}");
        assert_eq!(overlay.is_muted(), want["muted"], "muted at {time}");
    }
}
