//! Small checks of the texture loader, the text layout and the event sink (what the oracle fixtures cover as a whole).

use crate::common;

use osu_ui::input::*;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

fn assets() -> std::path::PathBuf {
    crate::common::manifest_dir().join("../../.assets/lazer")
}

#[test]
fn the_texture_store_names_and_sizes_like_the_framework() {
    let mut store = TextureStore::new(assets(), "resources", 2.0);
    let Some(t) = store.get("Gameplay/osu/disc") else {
        skipped!(".assets/lazer has no textures");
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
        skipped!(".assets/lazer has no fonts");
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

// IME translation (STRONG: ported from framework `TextInputSource`/`SDLWindowTextInput` behaviour against winit's
// documented event sequences; the winit bytecursor and synthetic-empty-preedit rules are winit 0.30's contract).

#[test]
fn ime_translator_turns_winit_preedits_into_framework_compositions() {
    let mut t = ImeTranslator::new();
    assert_eq!(t.push(ImeEvent::Enabled), vec![ImeUpdate::Enabled]);
    assert!(!t.ime_active());
    // byte cursor (6, 9) into "にほんご" (3 bytes a character) is character selection (2, 3)
    assert_eq!(
        t.push(ImeEvent::Preedit { text: "にほんご".into(), cursor: Some((6, 9)) }),
        vec![ImeUpdate::Composition { text: "にほんご".into(), selection_start: 2, selection_length: 1 }]
    );
    assert!(t.ime_active());
    // no cursor range: the caret is at the end
    assert_eq!(
        t.push(ImeEvent::Preedit { text: "にほ".into(), cursor: None }),
        vec![ImeUpdate::Composition { text: "にほ".into(), selection_start: 2, selection_length: 0 }]
    );
}

#[test]
fn ime_translator_drops_the_synthetic_empty_preedit_before_a_commit() {
    let mut t = ImeTranslator::new();
    let _ = t.push(ImeEvent::Preedit { text: "にほ".into(), cursor: Some((6, 6)) });
    // winit clears the preedit right before the commit: held back, then dropped by the commit
    assert!(t.push(ImeEvent::Preedit { text: String::new(), cursor: None }).is_empty());
    assert_eq!(t.push(ImeEvent::Commit("にほ".into())), vec![ImeUpdate::Result("にほ".into())]);
    assert!(!t.ime_active());
    assert_eq!(t.push(ImeEvent::Disabled), vec![ImeUpdate::Disabled]);
}

#[test]
fn ime_translator_flushes_an_empty_preedit_as_a_cancellation() {
    let mut t = ImeTranslator::new();
    let _ = t.push(ImeEvent::Preedit { text: "にほ".into(), cursor: Some((6, 6)) });
    assert!(t.push(ImeEvent::Preedit { text: String::new(), cursor: None }).is_empty());
    // anything but a commit makes the held empty preedit a cancellation composition
    assert_eq!(
        t.push(ImeEvent::Disabled),
        vec![
            ImeUpdate::Composition { text: String::new(), selection_start: 0, selection_length: 0 },
            ImeUpdate::Disabled
        ]
    );
    // and a fresh preedit flushes it the same way
    let _ = t.push(ImeEvent::Preedit { text: "あ".into(), cursor: Some((3, 3)) });
    assert!(t.push(ImeEvent::Preedit { text: String::new(), cursor: None }).is_empty());
    assert_eq!(
        t.push(ImeEvent::Preedit { text: "い".into(), cursor: Some((3, 3)) }),
        vec![
            ImeUpdate::Composition { text: String::new(), selection_start: 0, selection_length: 0 },
            ImeUpdate::Composition { text: "い".into(), selection_start: 1, selection_length: 0 },
        ]
    );
}

#[test]
fn ime_events_reach_the_focused_drawable_through_the_input_manager() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 200.0));
    let b = tree.add(root, Kind::Box);
    tree.set_name(b, "box");
    tree.set_input(b, InputProps { accepts_focus: true, ..InputProps::DEFAULT });

    let seen: Rc<RefCell<Vec<String>>> = Rc::default();
    let mut manager = InputManager::new();
    let log = seen.clone();
    manager.set_handler(
        b,
        Box::new(move |_tree, _ctx, ev| {
            log.borrow_mut().push(match &ev.kind {
                EventKind::ImeComposition { text, selection_start, selection_length } => format!("composition:{text}:{selection_start}:{selection_length}"),
                EventKind::ImeResult { text } => format!("result:{text}"),
                other => format!("other:{}", other.name()),
            });
            true
        }),
    );
    tree.update();
    assert!(manager.change_focus(&mut tree, Some(b)));
    seen.borrow_mut().clear();

    assert!(manager.handle_ime(&mut tree, ImeEvent::Preedit { text: "に".into(), cursor: Some((3, 3)) }));
    assert!(manager.ime_active());
    // the synthetic empty preedit is held back (nothing offered yet)
    assert!(!manager.handle_ime(&mut tree, ImeEvent::Preedit { text: String::new(), cursor: None }));
    assert!(manager.handle_ime(&mut tree, ImeEvent::Commit("に".into())));
    assert!(!manager.ime_active());

    assert_eq!(seen.borrow().as_slice(), ["composition:に:1:0", "result:に"]);
}
