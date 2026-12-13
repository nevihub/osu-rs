//! The settings rows that were PORTED with spec-only proof (`docs/PORT-CHECKLIST.md`, demoted 2026-12-11), exercised through their actual
//! panel controls against the oracle goldens: `reference/golden/settings-a/settings-a.json` and `settings-b/settings-b.json` (captions,
//! defaults, ranges, precision, dropdown items) and the settled panel trees in `reference/golden/ui/settings/settings-sections.json`
//! (the slider value labels at the oracle host's values).
//!
//! Each test scrolls the real item into view, clicks/drags the real control (`FormCheckBox`, `FormDropdownHeader`/`DropdownMenuItem`,
//! `InnerSlider`, `SettingsRevertToDefaultButton`), and checks the bindable's value, the single `SettingChange` it reports to the host,
//! and the control's drawn state (switch width, header text, slider label, revert alpha). Expected values always come from the golden
//! being asserted against (default, range ends, item texts), never from the model's spec tables.
//!
//! The original-language setting also checks the text that song select actually displays against the framework's
//! localised bindables. The other rows still need effect-level checks in their respective hosts.

use osu_lazer::settings::model::{KeyChoice, SettingChange, SettingsModel};
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use osu_ui::{v2, Input, MouseButton, NodeId, Vec2};
use std::rc::Rc;
use crate::common::{golden_json, root};

const SKINS: &[&str] = &["Argon", "Argon Pro", "Triangles", "Classic", "Retro"];
const FRAME_LIMITS_ORACLE: &[&str] = &["VSync", "2x refresh rate", "4x refresh rate", "8x refresh rate", "Basically unlimited"];

fn fresh_model(frame_limits: &[&str]) -> Rc<SettingsModel> {
    Rc::new(SettingsModel::new(
        frame_limits,
        SKINS,
        (KeyChoice { scan: 0x2c, label: "Z".into() }, KeyChoice { scan: 0x2d, label: "X".into() }),
    ))
}

fn slice(model: Rc<SettingsModel>) -> Option<(SettingsSlice, f64)> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::Value::Null };
    let mut s = SettingsSlice::new(cfg, model);
    s.run(400.0);
    Some((s, 400.0))
}

/// Advances the stepped clock to `target` in 4 ms steps (the slice's step).
fn step_to(s: &mut SettingsSlice, now: &mut f64, target: f64) {
    while *now < target {
        *now += 4.0;
        s.step(*now);
    }
}

fn step_for(s: &mut SettingsSlice, now: &mut f64, ms: f64) {
    let target = *now + ms;
    step_to(s, now, target);
}

/// All texts of the subtree under `id`, joined with no separator (captions are one text node per word).
fn subtree_texts(s: &SettingsSlice, id: NodeId) -> String {
    fn walk(s: &SettingsSlice, id: NodeId, out: &mut String) {
        if let Some(t) = &s.tree.node(id).text {
            out.push_str(&t.text);
        }
        for c in &s.tree.node(id).children {
            walk(s, *c, out);
        }
    }
    let mut out = String::new();
    walk(s, id, &mut out);
    out
}

/// Every descendant (including `id` itself) with the given type name, in tree order.
fn find_all(s: &SettingsSlice, id: NodeId, type_name: &str) -> Vec<NodeId> {
    fn walk(s: &SettingsSlice, id: NodeId, type_name: &str, out: &mut Vec<NodeId>) {
        if s.tree.node(id).type_name == Some(type_name) {
            out.push(id);
        }
        for c in &s.tree.node(id).children {
            walk(s, *c, type_name, out);
        }
    }
    let mut out = Vec::new();
    walk(s, id, type_name, &mut out);
    out
}

/// Whether control `n` is the item whose caption is `caption`: the caption's own `FormFieldCaption` subtree holds
/// exactly it (so "Hitsound" does not match "Hitsound stereo separation"), whatever value texts follow it.
fn control_shows_caption(s: &SettingsSlice, n: NodeId, caption: &str) -> bool {
    find_all(s, n, "FormFieldCaption").first().is_some_and(|cap| subtree_texts(s, *cap) == caption)
}

/// The control node of type `type_name` whose subtree shows the golden caption `caption`.
fn control_with_caption(s: &SettingsSlice, type_name: &str, caption: &str) -> NodeId {
    find_all(s, s.panel.root, type_name)
        .into_iter()
        .find(|n| control_shows_caption(s, *n, caption))
        .unwrap_or_else(|| panic!("no {type_name} showing caption {caption:?}"))
}

/// As [`control_with_caption`], trying each type name in order (the panel's dropdowns are `FormEnumDropdown`
/// or `FormDropdown` depending on the row).
fn control_with_caption_any(s: &SettingsSlice, type_names: &[&str], caption: &str) -> NodeId {
    for t in type_names {
        if let Some(n) = find_all(s, s.panel.root, t).into_iter().find(|n| control_shows_caption(s, *n, caption)) {
            return n;
        }
    }
    panic!("no {type_names:?} showing caption {caption:?}")
}

/// Scrolls `node` into view (as `SettingsOverlay.ShowAtControl` does), settles, and returns its screen centre.
fn centre_after_scroll(s: &mut SettingsSlice, now: &mut f64, node: NodeId) -> Vec2 {
    s.panel.scroll_to_control(&mut s.tree, node);
    // The scroll animates; a click while it is still moving lands on whatever is under the pointer then.
    // Wait until the scroll position stands still (bounded), then a little more for layout.
    let mut last = s.panel.scroll_position();
    for _ in 0..600 {
        step_for(s, now, 4.0);
        let cur = s.panel.scroll_position();
        if (cur - last).abs() < 0.01 {
            break;
        }
        last = cur;
    }
    step_for(s, now, 120.0);
    s.tree.update();
    let q = s.tree.screen_space_draw_quad(node);
    let centre = v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    assert!(
        (0.0..1920.0).contains(&centre.x) && (0.0..1080.0).contains(&centre.y),
        "control centre {centre:?} is on screen (quad {:?}..{:?})",
        q.tl,
        q.br
    );
    centre
}

/// Clicks `node`'s centre, retrying once at the recomputed centre when the click had no effect: a click on a
/// section that is not the current one only scrolls to it (the panel's dim takes that click, as in lazer), so an
/// item near a section boundary needs the second click to reach the control.
fn click_control(s: &mut SettingsSlice, now: &mut f64, node: NodeId, mut changed: impl FnMut(&SettingsSlice) -> bool) {
    for _ in 0..3 {
        let centre = centre_after_scroll(s, now, node);
        click(s, now, centre);
        step_for(s, now, 300.0);
        if changed(s) {
            return;
        }
    }
}

fn click(s: &mut SettingsSlice, now: &mut f64, at: Vec2) {
    s.input.update(&mut s.tree, *now, &[Input::MouseMove(at)]);
    s.step(*now);
    s.input.update(&mut s.tree, *now + 4.0, &[Input::MouseButton(MouseButton::Left, true)]);
    *now += 4.0;
    s.step(*now);
    s.input.update(&mut s.tree, *now + 4.0, &[Input::MouseButton(MouseButton::Left, false)]);
    *now += 4.0;
    s.step(*now);
    step_for(s, now, 12.0);
}

/// Presses at `from`, drags to `to` in steps, and releases (the input manager synthesises the drag events).
fn drag(s: &mut SettingsSlice, now: &mut f64, from: Vec2, to: Vec2) {
    s.input.update(&mut s.tree, *now, &[Input::MouseMove(from)]);
    s.step(*now);
    s.input.update(&mut s.tree, *now + 4.0, &[Input::MouseButton(MouseButton::Left, true)]);
    *now += 4.0;
    s.step(*now);
    for i in 1..=12 {
        let f = i as f32 / 12.0;
        let at = v2(from.x + (to.x - from.x) * f, from.y + (to.y - from.y) * f);
        s.input.update(&mut s.tree, *now + 4.0, &[Input::MouseMove(at)]);
        *now += 4.0;
        s.step(*now);
    }
    s.input.update(&mut s.tree, *now + 4.0, &[Input::MouseButton(MouseButton::Left, false)]);
    *now += 4.0;
    s.step(*now);
    step_for(s, now, 12.0);
}

/// The drawn width of a check box's switch content as a fraction of the switch (`SwitchButton` on = 1, off = 3/4:
/// lazer `SwitchButton.FinishTransforms`, see `form.rs`).
fn switch_fraction(s: &SettingsSlice, checkbox: NodeId) -> f32 {
    let sw = find_all(s, checkbox, "SwitchButton").into_iter().next().expect("switch");
    let content = s.tree.node(sw).children[0];
    let wq = s.tree.screen_space_draw_quad(sw);
    let cq = s.tree.screen_space_draw_quad(content);
    (cq.br.x - cq.tl.x) / (wq.br.x - wq.tl.x).max(1.0)
}

/// The text of the `TruncatingSpriteText` under `root` (a slider's value label, a dropdown header's value).
fn truncated_text(s: &SettingsSlice, root: NodeId) -> String {
    find_all(s, root, "TruncatingSpriteText")
        .into_iter()
        .find_map(|n| s.tree.node(n).text.as_ref().map(|t| t.text.clone()))
        .unwrap_or_default()
}

fn golden_row<'a>(g: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    g["settings"]
        .as_array()
        .expect("settings")
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("golden has no row {id}"))
}

fn a_items(row: &serde_json::Value) -> Vec<String> {
    row["options"].as_array().expect("options").iter().map(|o| o["text"].as_str().expect("option text").to_string()).collect()
}

fn a_default_index(row: &serde_json::Value) -> usize {
    let default = row["default"].as_str().expect("dropdown default");
    row["options"]
        .as_array()
        .expect("options")
        .iter()
        .position(|o| o["value"] == default)
        .unwrap_or_else(|| panic!("default {default} not among the golden options"))
}

fn b_items(row: &serde_json::Value) -> Vec<String> {
    row["items"].as_array().expect("items").iter().map(|i| i.as_str().expect("item").to_string()).collect()
}

/// (id, which golden, the change a toggle to `v` reports). The captions and defaults come from the golden rows themselves.
type FlagRow = (&'static str, char, Box<dyn Fn(bool) -> SettingChange>);

fn checkboxes() -> Vec<FlagRow> {
    vec![
        ("beatmap_skins", 'a', Box::new(|v| SettingChange::Flag("beatmap_skins", v))),
        ("beatmap_colours", 'a', Box::new(|v| SettingChange::Flag("beatmap_colours", v))),
        ("beatmap_hitsounds", 'a', Box::new(|v| SettingChange::Flag("beatmap_hitsounds", v))),
        ("song_select_blur", 'a', Box::new(|v| SettingChange::Flag("song_select_blur", v))),
        ("win_key", 'a', Box::new(|v| SettingChange::Flag("win_key", v))),
        ("mouse_disable_wheel", 'a', Box::new(|v| SettingChange::Flag("mouse_disable_wheel", v))),
        ("hw_video", 'a', Box::new(|v| SettingChange::Flag("hw_video", v))),
        ("raw_input", 'a', Box::new(SettingChange::HighPrecisionMouse)),
        ("disable_buttons", 'a', Box::new(SettingChange::DisableMouseButtons)),
        ("screenshot_cursor", 'b', Box::new(|v| SettingChange::Flag("screenshot_cursor", v))),
        ("menu_voice", 'b', Box::new(|v| SettingChange::Flag("menu_voice", v))),
        ("show_unicode", 'b', Box::new(|v| SettingChange::Flag("show_unicode", v))),
    ]
}

#[test]
fn checkboxes_toggle_from_the_oracle_default_with_one_change() {
    let ga = golden_json(&root().join("reference/golden/settings-a/settings-a.json"));
    let gb = golden_json(&root().join("reference/golden/settings-b/settings-b.json"));
    let (Some(ga), Some(gb)) = (ga, gb) else { return };
    let model = fresh_model(FRAME_LIMITS_ORACLE);
    let flag_of = |id: &str| -> Rc<osu_lazer::player_loader::widgets::Flag> {
        match id {
            "raw_input" => model.raw_input.clone(),
            "disable_buttons" => model.disable_buttons.clone(),
            _ => model.flag(id),
        }
    };
    let Some((mut s, mut now)) = slice(model.clone()) else { return };
    assert!(model.take_changes().is_empty(), "building the panel changes nothing");

    for (id, which, make_change) in checkboxes() {
        let row = golden_row(if which == 'a' { &ga } else { &gb }, id);
        let caption = row["caption"].as_str().expect("caption");
        let golden_default = row["default"].as_bool().unwrap_or_else(|| panic!("{id} default"));
        let flag = flag_of(id);
        assert_eq!(flag.get(), golden_default, "{id}: starts at the golden default");
        let box_node = control_with_caption(&s, "FormCheckBox", caption);
        let frac0 = switch_fraction(&s, box_node);
        assert!(
            (frac0 - if golden_default { 1.0 } else { 0.75 }).abs() < 0.03,
            "{id}: drawn switch starts at the golden default ({frac0})"
        );

        let before = flag.get();
        click_control(&mut s, &mut now, box_node, |s| {
            let _ = s;
            flag.get() != before
        });
        step_for(&mut s, &mut now, 100.0);
        assert_eq!(flag.get(), !golden_default, "{id}: one click toggles the value");
        assert_eq!(model.take_changes(), vec![make_change(!golden_default)], "{id}: exactly one change is reported");
        let frac1 = switch_fraction(&s, box_node);
        assert!(
            (frac1 - if golden_default { 0.75 } else { 1.0 }).abs() < 0.03,
            "{id}: drawn switch follows the toggle ({frac1})"
        );

        let before = flag.get();
        click_control(&mut s, &mut now, box_node, |s| {
            let _ = s;
            flag.get() != before
        });
        step_for(&mut s, &mut now, 100.0);
        assert_eq!(flag.get(), golden_default, "{id}: a second click toggles back");
        assert_eq!(model.take_changes(), vec![make_change(golden_default)], "{id}: the way back is reported too");
    }
}

/// (id, golden, choice accessor, the change a selection of index `k` reports, the items the model is built with).
#[test]
fn dropdowns_open_with_the_oracle_items_and_select_with_one_change() {
    let ga = golden_json(&root().join("reference/golden/settings-a/settings-a.json"));
    let gb = golden_json(&root().join("reference/golden/settings-b/settings-b.json"));
    let (Some(ga), Some(gb)) = (ga, gb) else { return };

    // The frame limiter's item list is the host's (osu-rs shows fps caps where lazer shows refresh-rate multiples,
    // `docs/DECISIONS.md`); this test builds the model with lazers own list from the golden so the menu can be
    // compared item by item. The default index is the golden's (a fresh install's saved value).
    let fl_row = golden_row(&ga, "frame_limit");
    let fl_items = a_items(fl_row);
    let fl_items_ref: Vec<&str> = fl_items.iter().map(|s| s.as_str()).collect();
    let model = fresh_model(&fl_items_ref);
    model.frame_limit.set_default_index(a_default_index(fl_row));
    model.frame_limit.set_silent(a_default_index(fl_row));

type Row = (&'static str, char, Rc<osu_lazer::settings::model::Choice>, Box<dyn Fn(usize) -> SettingChange>, Vec<String>, usize);
    let rows: Vec<Row> = vec![
        ("background_source", 'a', model.choice("background_source"), Box::new(|k| SettingChange::Choice("background_source", k)), a_items(golden_row(&ga, "background_source")), a_default_index(golden_row(&ga, "background_source"))),
        ("seasonal", 'b', model.choice("seasonal"), Box::new(|k| SettingChange::Choice("seasonal", k)), b_items(golden_row(&gb, "seasonal")), golden_row(&gb, "seasonal")["default_index"].as_u64().expect("default_index") as usize),
        ("random_algorithm", 'b', model.choice("random_algorithm"), Box::new(|k| SettingChange::Choice("random_algorithm", k)), b_items(golden_row(&gb, "random_algorithm")), golden_row(&gb, "random_algorithm")["default_index"].as_u64().expect("default_index") as usize),
        ("confine_mouse", 'a', model.choice("confine_mouse"), Box::new(|k| SettingChange::Choice("confine_mouse", k)), a_items(golden_row(&ga, "confine_mouse")), a_default_index(golden_row(&ga, "confine_mouse"))),
        ("screenshot_format", 'b', model.choice("screenshot_format"), Box::new(|k| SettingChange::Choice("screenshot_format", k)), b_items(golden_row(&gb, "screenshot_format")), golden_row(&gb, "screenshot_format")["default_index"].as_u64().expect("default_index") as usize),
        ("window_mode", 'a', model.window_mode.clone(), Box::new(SettingChange::WindowMode), a_items(golden_row(&ga, "window_mode")), a_default_index(golden_row(&ga, "window_mode"))),
        ("frame_limit", 'a', model.frame_limit.clone(), Box::new(SettingChange::FrameLimit), fl_items.clone(), a_default_index(fl_row)),
    ];

    let Some((mut s, mut now)) = slice(model.clone()) else { return };
    assert!(model.take_changes().is_empty(), "building the panel changes nothing");

    for (id, which, choice, make_change, items, default_idx) in rows {
        let row = golden_row(if which == 'a' { &ga } else { &gb }, id);
        let caption = row["caption"].as_str().expect("caption");
        assert_eq!(choice.get(), default_idx, "{id}: starts at the golden default index");
        let control = control_with_caption_any(&s, &["FormEnumDropdown", "FormDropdown"], caption);
        let header = find_all(&s, control, "FormDropdownHeader").into_iter().next().expect("dropdown header");
        assert_eq!(truncated_text(&s, header), items[default_idx], "{id}: header shows the golden default");

        // open the menu: the rows are the golden's items, in order
        let click_node = find_all(&s, header, "ClickHandler").into_iter().next().expect("dropdown click handler");
        click_control(&mut s, &mut now, click_node, |_| choice.is_menu_open());
        assert!(choice.is_menu_open(), "{id}: clicking the header opens the menu");
        let menu_rows = find_all(&s, control, "DropdownMenuItem");
        let menu_texts: Vec<String> = menu_rows.iter().map(|n| subtree_texts(&s, *n)).collect();
        assert_eq!(menu_texts, items, "{id}: menu rows are the golden items in order");

        // pick the next item after the default
        let target = (default_idx + 1) % items.len();
        click_control(&mut s, &mut now, menu_rows[target], |_| !choice.is_menu_open());
        step_for(&mut s, &mut now, 100.0);
        assert_eq!(choice.get(), target, "{id}: the menu selection sets the value");
        assert_eq!(model.take_changes(), vec![make_change(target)], "{id}: exactly one change is reported");
        assert!(!choice.is_menu_open(), "{id}: a selection closes the menu");
        assert_eq!(truncated_text(&s, header), items[target], "{id}: header follows the selection");

        // picking the already-selected item again reports nothing
        click_control(&mut s, &mut now, click_node, |_| choice.is_menu_open());
        assert!(choice.is_menu_open(), "{id}: the menu reopens");
        let menu_rows = find_all(&s, control, "DropdownMenuItem");
        click_control(&mut s, &mut now, menu_rows[target], |_| !choice.is_menu_open());
        step_for(&mut s, &mut now, 100.0);
        assert!(model.take_changes().is_empty(), "{id}: re-picking the same item reports no change");
        assert_eq!(choice.get(), target, "{id}: value unchanged");

        // back to the default for the next row's independence (silent: the host filling the saved value)
        choice.set_silent(default_idx);
        step_for(&mut s, &mut now, 100.0);
        model.take_changes();
    }

    // The output device: the host's list has only Default here; the golden's shape is one empty item shown as
    // "Default" at index 0 (real device names are this machine's, compared in `settings_oracle_b`).
    let row = golden_row(&gb, "output_device");
    let first_text = row["first_item_text"].as_str().expect("first_item_text").to_string();
    let choice = model.output_device.clone();
    let control = control_with_caption(&s, "DeviceDropdown", row["caption"].as_str().expect("caption"));
    let header = find_all(&s, control, "FormDropdownHeader").into_iter().next().expect("dropdown header");
    assert_eq!(truncated_text(&s, header), first_text, "output device starts on the golden's Default entry");
    let click_node = find_all(&s, header, "ClickHandler").into_iter().next().expect("dropdown click handler");
    click_control(&mut s, &mut now, click_node, |_| choice.is_menu_open());
    assert!(choice.is_menu_open(), "output device menu opens");
    let menu_texts: Vec<String> = find_all(&s, control, "DropdownMenuItem").iter().map(|n| subtree_texts(&s, *n)).collect();
    assert_eq!(menu_texts, vec![first_text], "output device menu shows the golden's first entry");
    let row_node = find_all(&s, control, "DropdownMenuItem")[0];
    click_control(&mut s, &mut now, row_node, |_| !choice.is_menu_open());
    step_for(&mut s, &mut now, 100.0);
    assert_eq!(choice.get(), 0, "output device stays on Default");
    assert!(model.take_changes().is_empty(), "picking Default again reports no change");
}

/// The dump path of `node` under the panel root (the index path `SettingsSlice::dump` writes).
fn dump_path(s: &SettingsSlice, node: NodeId) -> String {
    let mut segs = Vec::new();
    let mut n = node;
    while n != s.panel.root {
        let parent = s.tree.node(n).parent.expect("ancestor below the panel root");
        let idx = s.tree.node(parent).children.iter().position(|c| *c == n).expect("child index");
        segs.push(idx.to_string());
        n = parent;
    }
    segs.reverse();
    // The dump writes the panel root itself as segment "0".
    let mut out = String::from("0");
    for seg in segs {
        out.push('.');
        out.push_str(&seg);
    }
    out
}

/// The slider value label the oracle's settled panel shows for `caption` (snapshot 1 of `settings-sections.json`):
/// the `TruncatingSpriteText` under the `FormSliderBar` showing that caption, with a percent or `ms` value.
fn oracle_slider_label(golden: &serde_json::Value, caption: &str) -> Option<String> {
    let nodes = golden["snapshots"][1]["nodes"].as_array()?;
    let bar = nodes.iter().find(|n| n["type"] == "FormSliderBar" && {
        let path = n["path"].as_str().expect("path");
        let joined: String = nodes
            .iter()
            .filter(|m| {
                let p = m["path"].as_str().expect("path");
                p == path || p.starts_with(&format!("{path}."))
            })
            .filter_map(|m| m["text"].as_str())
            .collect();
        // The caption is the bar's first text and its value label follows with no separator, so the caption
        // must be followed by a digit (not by " stereo separation" of the positional slider).
        joined.starts_with(caption)
            && joined[caption.len()..].chars().next().is_some_and(|c| c.is_ascii_digit() || c == '-')
    })?;
    let path = bar["path"].as_str().expect("path");
    nodes
        .iter()
        .filter(|m| m["type"] == "TruncatingSpriteText")
        .filter(|m| m["path"].as_str().expect("path").starts_with(&format!("{path}.")))
        .filter_map(|m| m["text"].as_str())
        .find(|t| t.ends_with('%') || t.ends_with(" ms"))
        .map(str::to_string)
}

#[test]
fn volume_offset_and_blur_sliders_reach_the_oracle_ends() {
    let Some(ga) = golden_json(&root().join("reference/golden/settings-a/settings-a.json")) else { return };
    let gb = golden_json(&root().join("reference/golden/settings-b/settings-b.json"));
    let settled = golden_json(&root().join("reference/golden/ui/settings/settings-sections.json"));
    let (Some(gb), Some(settled)) = (gb, settled) else { return };
    let model = oracle_model();
    let num_of = |id: &str| -> Rc<osu_lazer::player_loader::widgets::Num> {
        match id {
            "master_volume" => model.master.clone(),
            "inactive_volume" => model.inactive_volume.clone(),
            "music_volume" => model.music.clone(),
            "effect_volume" => model.effects.clone(),
            "hitsound_volume" => model.hitsound.clone(),
            "audio_offset" => model.offset.clone(),
            "blur" => model.num("blur"),
            other => panic!("unexpected slider {other}"),
        }
    };
    let change_of = |id: &str, v: f64| -> SettingChange {
        match id {
            "master_volume" => SettingChange::MasterVolume(v),
            "inactive_volume" => SettingChange::InactiveVolume(v),
            "music_volume" => SettingChange::MusicVolume(v),
            "effect_volume" => SettingChange::EffectVolume(v),
            "hitsound_volume" => SettingChange::HitsoundVolume(v),
            "audio_offset" => SettingChange::AudioOffset(v),
            "blur" => SettingChange::Num("blur", v),
            other => panic!("unexpected slider {other}"),
        }
    };
    let Some((mut s, mut now)) = slice(model.clone()) else { return };
    assert!(model.take_changes().is_empty(), "building the panel changes nothing");

    for id in ["master_volume", "inactive_volume", "music_volume", "effect_volume", "hitsound_volume", "audio_offset", "blur"] {
        let row = golden_row(if id == "blur" { &ga } else { &gb }, id);
        let caption = row["caption"].as_str().expect("caption");
        let (min, max) = (row["min"].as_f64().expect("min"), row["max"].as_f64().expect("max"));
        let num = num_of(id);
        let slider_root = control_with_caption(&s, "FormSliderBar", caption);
        let inner = find_all(&s, slider_root, "InnerSlider").into_iter().next().expect("inner slider");
        let nub = find_all(&s, slider_root, "InnerSliderNub").into_iter().next().expect("slider nub");

        let oracle_label = oracle_slider_label(&settled, caption)
            .unwrap_or_else(|| panic!("settled golden has no {id} label"));
        assert_eq!(truncated_text(&s, slider_root), oracle_label, "{id}: label starts at the oracle host's value");

        let end_label = |v: f64| -> String {
            if id == "audio_offset" {
                format!("{} ms", v as i64)
            } else {
                format!("{}%", (v * 100.0).round() as i64)
            }
        };

        // Drag the nub to each end in turn (a click at the bar's right end would land on the item's revert
        // button, which overlays that corner as in lazer). Each drag clamps at the golden bound.
        let order = if (num.get() - max).abs() < (num.get() - min).abs() { [false, true] } else { [true, false] };
        for far_right in order {
            centre_after_scroll(&mut s, &mut now, inner);
            s.tree.update();
            let iq = s.tree.screen_space_draw_quad(inner);
            let nq = s.tree.screen_space_draw_quad(nub);
            let from = v2((nq.tl.x + nq.br.x) / 2.0, (iq.tl.y + iq.br.y) / 2.0);
            let to = if far_right { v2(iq.br.x + 40.0, from.y) } else { v2(iq.tl.x - 40.0, from.y) };
            drag(&mut s, &mut now, from, to);
            step_for(&mut s, &mut now, 500.0);
            let (want, want_label) = if far_right { (max, end_label(max)) } else { (min, end_label(min)) };
            assert_eq!(num.get(), want, "{id}: dragging to the end reaches the golden bound");
            assert_eq!(truncated_text(&s, slider_root), want_label, "{id}: label at the bound");
            let changes = model.take_changes();
            assert!(changes.contains(&change_of(id, want)), "{id}: reaching the bound is reported ({changes:?})");
        }
    }
}

#[test]
fn revert_button_restores_the_oracle_default() {
    let gb = golden_json(&root().join("reference/golden/settings-b/settings-b.json"));
    let Some(gb) = gb else { return };
    let model = oracle_model();
    // The oracle host's music slider stands off its default (0.8 against the game's 0.6): the settled golden
    // panel shows the revert button there; ours must too, and clicking it must restore 0.6.
    let Some((mut s, mut now)) = slice(model.clone()) else { return };
    let row = golden_row(&gb, "music_volume");
    let slider_root = control_with_caption(&s, "FormSliderBar", row["caption"].as_str().expect("caption"));
    let item = {
        let mut n = slider_root;
        while s.tree.node(n).type_name != Some("SettingsItemV2") {
            n = s.tree.node(n).parent.expect("item ancestor");
        }
        n
    };
    let revert = find_all(&s, item, "SettingsRevertToDefaultButton").into_iter().next().expect("revert button");
    step_for(&mut s, &mut now, 400.0);
    assert!(model.music.get() != model.music.default_value(), "music starts off its default");
    let revert_path = dump_path(&s, revert);
    let alpha_of = |s: &SettingsSlice| -> f64 {
        s.dump()
            .iter()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find(|n| n["path"] == revert_path.as_str())
            .and_then(|n| n["alpha"].as_f64())
            .unwrap_or(0.0)
    };
    let shown_alpha = alpha_of(&s);
    assert!(shown_alpha > 0.99, "revert button is shown for a non-default value (alpha {shown_alpha} at {revert_path})");

    let centre = centre_after_scroll(&mut s, &mut now, revert);
    click(&mut s, &mut now, centre);
    step_for(&mut s, &mut now, 500.0);
    assert_eq!(model.music.get(), model.music.default_value(), "revert restores the default");
    assert_eq!(model.music.get(), row["default"].as_f64().expect("default"), "the default is the golden's");
    assert_eq!(
        model.take_changes(),
        vec![SettingChange::MusicVolume(model.music.default_value())],
        "exactly the restore is reported"
    );
    assert_eq!(truncated_text(&s, slider_root), "60%", "label follows the restore");
    assert!(alpha_of(&s) < 0.01, "revert button hides at the default");
}

#[test]
fn resolution_row_follows_the_golden_sizes_and_greys_in_borderless() {
    let ga = golden_json(&root().join("reference/golden/settings-a/settings-a.json"));
    let Some(ga) = ga else { return };
    let windowed = golden_row(&ga, "resolution_windowed")["default"].as_array().expect("windowed size");
    let fullscreen = golden_row(&ga, "resolution_fullscreen")["default"].as_array().expect("fullscreen size");
    let size_of = |a: &[serde_json::Value]| [a[0].as_u64().expect("w") as u32, a[1].as_u64().expect("h") as u32];
    let (win_size, fs_size) = (size_of(windowed), size_of(fullscreen));
    // The host lists the fullscreen "Default" entry (9999x9999) first, then the windowed size (lazer's
    // `ResolutionDropdown.GenerateItemText`: 9999x9999 shows as "Default", others as "{w}x{h}").
    let labels = vec!["Default".to_string(), format!("{}x{}", win_size[0], win_size[1])];
    let model = fresh_model(FRAME_LIMITS_ORACLE);
    model.set_resolution_items(vec![fs_size, win_size], labels.clone(), 0);
    let Some((mut s, mut now)) = slice(model.clone()) else { return };
    assert!(model.take_changes().is_empty(), "building the panel changes nothing");

    let control = control_with_caption(&s, "FormDropdown", "Resolution");
    let header = find_all(&s, control, "FormDropdownHeader").into_iter().next().expect("resolution header");
    assert_eq!(truncated_text(&s, header), labels[0], "starts on the golden's fullscreen default entry");

    let click_node = find_all(&s, header, "ClickHandler").into_iter().next().expect("click handler");
    click_control(&mut s, &mut now, click_node, |_| model.resolution.is_menu_open());
    assert!(model.resolution.is_menu_open(), "resolution menu opens");
    let menu_texts: Vec<String> = find_all(&s, control, "DropdownMenuItem").iter().map(|n| subtree_texts(&s, *n)).collect();
    assert_eq!(menu_texts, labels, "menu lists the sizes as lazer labels them");

    let row_node = find_all(&s, control, "DropdownMenuItem")[1];
    click_control(&mut s, &mut now, row_node, |_| !model.resolution.is_menu_open());
    step_for(&mut s, &mut now, 100.0);
    assert_eq!(model.take_changes(), vec![SettingChange::Resolution(win_size)], "the pick reports the golden's windowed size");

    // In Borderless the row is greyed where lazer hides it: the header no longer opens the menu.
    model.window_mode.set_silent(1);
    step_for(&mut s, &mut now, 200.0);
    assert!(model.resolution.disabled.get(), "borderless greys the resolution row");
    let centre = centre_after_scroll(&mut s, &mut now, click_node);
    click(&mut s, &mut now, centre);
    step_for(&mut s, &mut now, 100.0);
    assert!(!model.resolution.is_menu_open(), "a greyed row does not open");
    assert!(model.take_changes().is_empty(), "a greyed row reports nothing");

    model.window_mode.set_silent(0);
    step_for(&mut s, &mut now, 200.0);
    assert!(!model.resolution.disabled.get(), "windowed frees the row again");
}

/// Drive the real checkbox through the same sequence as the oracle and inspect the text in the live carousel.
#[test]
fn original_language_checkbox_changes_song_select_like_lazer() {
    use osu_lazer::song_select::{data::{DifficultyInfo, SetInfo}, host::SongSelectHost};
    use osu_render::FontStore;

    let dir = root().join("reference/golden");
    let Some(golden) = golden_json(&dir.join("metadata-language/metadata-language.json")) else { return };
    let Some(settings) = golden_json(&dir.join("settings-b/settings-b.json")) else { return };
    let model = fresh_model(FRAME_LIMITS_ORACLE);
    let Some((mut panel, mut now)) = slice(model.clone()) else { return };
    let caption = golden_row(&settings, "show_unicode")["caption"].as_str().unwrap();
    let checkbox = control_with_caption(&panel, "FormCheckBox", caption);
    let flag = model.flag("show_unicode");
    assert_eq!(Some(flag.get()), golden["default_show_unicode"].as_bool());
    let cases = golden["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 8);
    for case in cases {
        let input = |field: &str| case["input"][field].as_str().unwrap_or_default();
        let mut set = SetInfo::new(1, input("title"), input("artist"), "mapper");
        set.title_unicode = input("title_unicode").into();
        set.artist_unicode = input("artist_unicode").into();
        set.difficulties.push(DifficultyInfo { name: "Hard".into(), star_rating: 3.0, ..Default::default() });
        let mut host = SongSelectHost::new(FontStore::new(100.0), &root().join(".assets/lazer"), [1366.0, 768.0], vec![set]);
        host.screen.set_global_beatmap(&mut host.tree, Some((0, 0)));
        host.frame(0.0);
        host.frame(100.0);
        let states = case["states"].as_array().unwrap();
        assert_eq!(states.len(), 3);
        for (i, state) in states.iter().enumerate() {
            if i > 0 {
                let before = flag.get();
                click_control(&mut panel, &mut now, checkbox, |_| flag.get() != before);
                step_for(&mut panel, &mut now, 100.0);
                assert_eq!(model.take_changes(), [SettingChange::Flag("show_unicode", !before)]);
            }
            assert_eq!(Some(flag.get()), state["show_unicode"].as_bool());
            host.set_prefer_unicode(flag.get());
            host.frame(200.0 + 100.0 * i as f64);
            assert_eq!(host.screen.selected, Some((0, 0)));
            let mut stack = vec![host.screen.root];
            let mut texts = Vec::new();
            while let Some(id) = stack.pop() {
                let node = host.tree.node(id);
                if let Some(text) = &node.text {
                    texts.push(text.text.as_str());
                }
                stack.extend(node.children.iter().copied());
            }
            for (field, original) in [("title", "title_unicode"), ("artist", "artist_unicode")] {
                let want = state[field].as_str().unwrap();
                assert!(texts.contains(&want), "{} state {i} missing {want:?} in {texts:?}", case["name"]);
                for other in [input(field), input(original)] {
                    if !other.is_empty() && other != want {
                        assert!(!texts.contains(&other), "{} state {i} kept {other:?}", case["name"]);
                    }
                }
            }
        }
    }
}

#[test]
fn losing_and_regaining_focus_follows_lazers_master_volume_fade() {
    let Some(g) = golden_json(&root().join("reference/golden/inactive-volume/inactive-volume.json")) else { return };
    let m = oracle_model();
    let mut audio = osu_lazer::track_audio::TrackAudio::default();
    assert_eq!(audio.master_factor(0.0), 1.0, "no focus binding in headless mode");
    assert_eq!(m.inactive_volume.get(), g["default_value"].as_f64().unwrap());
    let samples = g["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 18);
    for point in samples {
        let t = point["time_ms"].as_f64().unwrap();
        if let Some(active) = point["active"].as_bool() {
            m.inactive_volume.set(point["volume"].as_f64().unwrap());
            audio.active_changed(t, active, m.inactive_volume.get());
        }
        let actual = audio.master_factor(t);
        let want = point["master_factor"].as_f64().unwrap();
        assert!((actual - want).abs() < 1e-12, "{t}ms {actual} vs {want}");
    }
}
