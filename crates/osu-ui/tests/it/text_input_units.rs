//! Small checks of the texture loader, the text layout and the event sink (what the oracle fixtures cover as a whole).

use crate::common;

use osu_ui::input::*;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

fn assets() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer")
}

#[test]
fn the_texture_store_names_and_sizes_like_the_framework() {
    let mut store = TextureStore::new(assets(), "resources", 2.0);
    let Some(t) = store.get("Gameplay/osu/disc") else {
        eprintln!("SKIPPED: .assets/lazer has no textures");
        return;
    };
    // a store with ScaleAdjust 2 shows a texture at half its pixel size
    assert_eq!((t.name(), t.store()), ("Gameplay/osu/disc", "resources"));
    assert_eq!((t.display_width(), t.display_height()), (t.width() as f32 / 2.0, t.height() as f32 / 2.0));
    assert!(store.get("Gameplay/osu/does-not-exist").is_none());
    // the same name gives the same image
    assert_eq!(store.get("Gameplay/osu/disc"), Some(t));
}

#[test]
fn text_lays_out_wraps_and_truncates() {
    let Some(fonts) = common::fonts() else {
        eprintln!("SKIPPED: .assets/lazer has no fonts");
        return;
    };
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let root = tree.root();
    let t = tree.add(root, Kind::Text);
    tree.set_font(t, OsuFont::get_font(Typeface::Torus, 20.0, FontWeight::Regular, false, false));
    tree.set_text(t, "one two three four five six");
    tree.update();
    let single = tree.node(t).size;
    assert!(single.x > 100.0 && single.y >= 20.0, "{single:?}");

    // multiline with a width narrower than the line: more lines, same width limit
    tree.set_allow_multiline(t, true);
    tree.set_width(t, 80.0);
    tree.update();
    let wrapped = tree.node(t).size;
    assert_eq!(wrapped.x, 80.0);
    assert!(wrapped.y > single.y * 2.0, "{wrapped:?} vs {single:?}");

    // truncating: one line, shorter than the box, ends in the ellipsis
    tree.set_allow_multiline(t, false);
    tree.set_truncate(t, true);
    tree.update();
    let truncated = tree.node(t).size;
    assert_eq!((truncated.x, truncated.y), (80.0, single.y));

    // an empty text is not present (SpriteText.IsPresent)
    tree.set_text(t, "");
    tree.update();
    assert!(!tree.node(t).is_present());
}

#[test]
fn the_sink_sees_events_and_what_a_screen_reports() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 200.0));
    let b = tree.add(root, Kind::Box);
    tree.set_name(b, "button");
    tree.set_position(b, v2(50.0, 50.0));
    tree.set_size(b, v2(80.0, 80.0));
    tree.set_input(b, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });

    let mut manager = InputManager::new();
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = log.clone();
    manager.set_sink(move |t| sink.borrow_mut().push(format!("{}:{}:{}:{}", t.kind, t.event, t.target, t.handled)));
    manager.set_handler(
        b,
        Box::new(|_tree, ctx, ev| match ev.kind {
            EventKind::Click { .. } => {
                // what a lazer button does: plays its click sample and runs its action
                ctx.report("sample", "Click", &[("sample", "\"UI/button-select\"".to_string())]);
                ctx.report("action", "Select", &[]);
                true
            }
            EventKind::Hover => true,
            _ => false,
        }),
    );

    tree.update();
    manager.update(&mut tree, 0.0, &[]);
    tree.update();
    manager.update(&mut tree, 16.0, &[Input::MouseMove(v2(60.0, 60.0))]);
    tree.update();
    manager.update(&mut tree, 32.0, &[Input::MouseButton(MouseButton::Left, true), Input::MouseButton(MouseButton::Left, false)]);

    let names = log.borrow();
    // hover (handled), mouse events the closure ignores, then the click and what it reported (reports come before the event's own entry)
    assert!(names.contains(&"event:Hover:button:true".to_string()), "{names:?}");
    let sample = names.iter().position(|n| n == "sample:Click:button:true").expect("the sample is reported");
    let action = names.iter().position(|n| n == "action:Select:button:true").expect("the action is reported");
    let click = names.iter().position(|n| n == "event:Click:button:true").expect("the click is traced");
    assert!(sample < action && action < click, "{names:?}");

    // a screen can also report on its own
    drop(names);
    manager.report(&tree, Some(b), "sample", "Hover", &[]);
}
