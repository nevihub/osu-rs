//! Exercise the live results host and the same file overlay used by song select.
//! No process-global settings or actual library files are touched.
use crate::common::root;
use osu_app::lazer_flow::{Flow, ResultsAction};
use osu_app::own_collections::{applied, apply_change_to, load_deleted_from, load_own_from};
use osu_lazer::results::{screen::ScreenConfig, slice::oracle_score};
use osu_lazer::song_select::data::CollectionInfo;
use osu_ui::MouseButton;

#[test]
fn result_clicks_survive_a_reload_without_changing_the_lazer_index() {
    let assets = root().join(".assets/lazer");
    if !assets.exists() { skipped!("needs lazer assets"); return }
    let lib = ["Favourites", "Practice", "To farm"].into_iter().enumerate().map(|(i, name)| CollectionInfo {
        id: i.to_string(), name: name.to_owned(),
        md5s: if i == 0 { vec!["other".into(), "played".into()] } else { vec!["other".into()] },
    }).collect::<Vec<_>>();
    let mut flow = Flow::new(Some(assets));
    flow.begin_results_with([1280.0, 720.0], oracle_score(), vec![], Default::default(), ScreenConfig::default()).unwrap();
    let run = flow.results.as_mut().unwrap();
    run.set_collections("played", &lib);
    let scratch = tempfile::tempdir().unwrap();
    let file = scratch.path().join("collections.json");
    let mut edits = Vec::new();
    // Pointer coordinates from the results-collections oracle at 1280x720.
    for t in (0..=4200).step_by(20) {
        run.set_manual_clock(t as f64);
        match t {
            1500 => run.mouse_move(745.46875, 696.5625),
            2100 => run.mouse_move(739.0, 586.0),
            3100 => run.mouse_move(739.0, 610.0),
            _ => {}
        }
        if matches!(t, 1500 | 2200 | 3200) {
            run.mouse_button(MouseButton::Left, true);
            run.mouse_button(MouseButton::Left, false);
        }
        for action in run.frame() {
            match action {
                ResultsAction::CollectionsChanged(change) => {
                    apply_change_to(&file, change).unwrap();
                    edits.push(t);
                }
                ResultsAction::Sound(_) => {}
                other => panic!("unexpected results action {other:?}"),
            }
        }
    }
    assert_eq!(edits, [2200, 3200]);
    let reloaded = applied(&lib, &load_own_from(&file), &load_deleted_from(&file));
    assert_eq!(reloaded[0].md5s, ["other"]);
    assert_eq!(reloaded[1].md5s, ["other", "played"]);
    assert_eq!(reloaded[2], lib[2]);
    assert_eq!(lib[0].md5s, ["other", "played"]);
    assert_eq!(lib[1].md5s, ["other"]);
}
