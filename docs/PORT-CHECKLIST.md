# osu-rs port checklist

**Counts (in scope, PROVEN + PORTED + PARTIAL + MISSING):** PROVEN 152, PORTED 101, PARTIAL 0, MISSING 0 (253 rows); OUT 31 rows, not counted.

**PROVEN share of in-scope rows:** 60.1 % (152 of 253). Recount: `python -I tools/checklist_count.py`.

**How this list was made:** read-only pass on 2026-12-07 over `docs/LAZER-PORT.md` (scope), `docs/LAZER-INDEX.md` (lazer file to port, from `// lazer:` marks), the golden folders in `reference/golden` (paths checked on disk), the test files in `crates/*/tests` (each one's golden path read by grep), `// shortcut:` notes in `crates/osu-lazer/src` and `crates/osu-app/src`, and lazer's source under `reference/upstream/osu`. Rows name what a player sees. A row is PROVEN only when a test file reads a golden in `reference/golden` and compares our output with it; tests that skip when a golden or `.assets/lazer` is missing were not run in this pass, so PROVEN means "the test exists and reads an oracle golden on disk", not "passed today". First made 2026-12-07 by a read-only pass and spot-checked by the orchestrator; keep it current with each merge (move a row to PROVEN when its oracle test lands). Limits: some rows group several lazer classes, and the statuses for mods and settings rows are judged from the names and notes, not from each code path.

Status meanings: PROVEN = oracle golden compare; PORTED = `// lazer:` mark, no oracle compare; PARTIAL = ported with a `shortcut:` that changes what the player sees or how play works (quoted); MISSING = no port found (lazer file named); OUT = in lazer, out of scope (only the big ones are listed).

## Main menu and intro

| Item | Status | Evidence |
|---|---|---|
| Intro: welcome triangles | PROVEN | `intro_pixels.rs` (golden `ui/intro-px`, `intro-px-late`) |
| Intro: circles phase | PROVEN | `intro_slice.rs` (`intro-circles-a.json`) |
| Intro: ruleset icons | PROVEN | `RulesetFlow` holds one icon per available ruleset; osu! only here, the oracle's own case: `intro_slice.rs` (tree golden, `RulesetOsu`), `lazer_menu.rs` `intro_ruleset_flow_holds_the_osu_icon_only` (the app passes the same one) |
| Intro: skip and sound timing | PORTED | `lazer_menu.rs` (`IntroScreen`) |
| Main menu: logo | PROVEN | `main_menu_slice.rs` (`ui/mm-a`, `ui/events`) |
| Main menu: logo beat visualisation | PROVEN | `main_menu_slice.rs` `visualiser_amplitudes_match_the_oracle`: 200 bars at every snapshot of `ui/mm-vis/main-menu-vis.json` within 1e-5 (a decay constant of 0.0025 for 0.0024 fails it) |
| Main menu: Play (solo) button | PROVEN | `main_menu_slice.rs` |
| Main menu: Options button | PROVEN | `main_menu_slice.rs` |
| Main menu: Exit button | PROVEN | `main_menu_slice.rs` `scripted_exit_button_click_matches_the_oracle` (golden `ui/events/main-menu-exit.json`: tree at 8 times to 5.6 s, the trace with Exit state, `screen exit`, same-frame `hover_lost`; a 2.9 s fade for 3 s fails it); the hover flash of a click on Exit survives the `State = Exit` of the same click (found by this test) |
| Main menu: online buttons (multiplayer, daily challenge) | PORTED | `main_menu/button_system.rs`: offline the daily challenge button stays contracted as lazer's `DailyChallengeButton.UpdateState` does with no info; multiplayer and playlists greyed; test `the_buttons_this_client_cannot_serve_are_greyed_and_do_nothing` |
| Main menu: button hover and click sounds | PORTED | `main_menu/button.rs`, `hover.rs` |
| Main menu: button hover and fade animation | PROVEN | `main_menu_slice.rs` `scripted_events_match_the_oracle` (`ui/events/main-menu-events.json`, hovers at 2.4 / 2.6 / 2.8 s, tree at 2.7 s) and the exit golden (click flash 0.9 fading over 800 ms OutExpo); a hover width of 1.4x for 1.5x fails both |
| Main menu: side flashes | PORTED | `main_menu/misc.rs` (`MenuSideFlashes`). Timing, side, colour and fade-out match `ui/events/main-menu-events.json` (a 60 ms fade-in for 65 ms fails `scripted_events_match_the_oracle`); the amplitude-to-alpha part is not compared: the oracle's menu track gives 0 amplitude, so every flash sits on the 0.1 floor |
| Main menu: hold-to-exit overlay | PROVEN | `hold_oracle.rs` (golden `hold-button`) |
| Main menu: background dim and blur | PORTED | same `Background` path, blur sigma matches lazer at 1366x768 and 1920x1080: `lazer_select.rs` `the_background_matches_lazers_blurred_background` against `ui/background-blur-{768,big}`; the main menu screen itself is not compared |
| Main menu: kiai fountains | PORTED | `main_menu/screen.rs`: the sounds play only while the window is active (`host.IsActive` in `KiaiMenuFountains`); test `fountain_sounds_skip_when_window_is_inactive` |
| Main menu: online banner and supporter display | OUT | online (not ported) |
| Main menu: keyboard navigation | PROVEN | `main_menu_slice.rs` `scripted_keyboard_navigation_matches_the_oracle` (golden `ui/events/main-menu-keys.json`: any key on the logo, E, P, Q hotkeys, Escape back, Enter = Select; states, samples, screen, overlay and Back/Select actions compared in full, trees at the logo and top-level states; hotkey Q changed to W fails it). LEAD: the right-most buttons (off screen, fading) stop updating one frame earlier than lazer's in the play/edit states, up to 8 px of width; the golden holds those frames (3640..4000, 5600) but the test leaves them out; `osu-ui` `mask.rs` is the place to look |
| Main menu: menu cursor size and rotation | PORTED | `lazer_menu.rs`, `lazer_flow.rs` (`CursorRotation`); no oracle target dumps `MenuCursorContainer` (it lives in `OsuGame`, outside the screen), so a new `ui-tree` target with mouse-down scripts is needed |

## Song select

| Item | Status | Evidence |
|---|---|---|
| Carousel: scroll and drag | PROVEN | `song_select_drag.rs` (`ui/events/song-select-drag.json`) |
| Carousel: beatmap set and difficulty panels | PROVEN | `song_select_panels.rs`: the carousel subtree node by node against the oracle after a click, keys, expansion, a drag, each filter and each filter-control change (`ui/events/song-select-filter.json`, `song-select-filter-controls.json`, the older drag and click scripts). Planted fault `mapped  by` in `panel_beatmap.rs` fails 4 of the 5 tests. Difficulty author is per difficulty (`DifficultyInfo.author`; the library carries only the set creator, `shortcut:` in `data.rs`). The standalone panel is the next row |
| Carousel: standalone beatmap panel (sort by difficulty) | PROVEN | `panel_standalone.rs` (`PanelBeatmapStandalone` with its `SpreadDisplay`), chosen by `CarouselView::make_panel` when the carousel is not grouped by set; a change of sort between the two modes expires every panel (`BeatmapCarousel.Filter resetDisplay`). `song_select_panels.rs` `standalone_panels_when_sorted_by_difficulty` compares the carousel subtree node by node against `ui/events/song-select-sort-difficulty.json` (sort picked by typing, a click, the selected panel's spread hovered, a second click, Up, Up, Down, the wheel; 7 frames, no allowed differences). Planted fault: the artist line's top padding -2 to -1 fails it (the other five panel tests still pass). Cut from the compare: the children of a `SpreadDisplay` at alpha 0 (a one-difficulty set: lazer never lays them out). Shortcuts: a click on the spread does not scope the carousel to the set (no scoped set in the screen); the difficulty's status is the set's; osu!standard difficulties only. Also fixed here: the star text floors to 2 places (`FormatStarRating`), it rounded before |
| Carousel: grouping | PROVEN | `song_select/grouping.rs`: the group title tie-break is ICU's root collation (`icu_collator`, tertiary), the comparer .NET uses for `Comparer<string>.Default`. `grouping_collation.rs` compares every pair of 397 strings (accents, symbols, digits, kana, CJK, full width, mixed case, real titles) with the oracle's `string-compare` (`string-compare/string-compare.json`, two byte-identical runs): 0 of 157609 pairs differ (the old hand table differed in 18180). The oracle's own runtimeconfig turns globalization off (ordinal compares), so the stage runs it with a copy that leaves it on. Left: a system culture with its own tailoring (shortcut note) |
| Carousel: filter runs at once | PROVEN | `song_select_panels.rs` `panels_after_each_filter_settles` against `ui/events/song-select-filter.json` (text, star, creator filters; the oracle's background filter lands in wall time, so the script uses the new `sleep` event). Planted fault `is_some` to `is_none` on the substring search in `filter.rs` fails it |
| Search box | PROVEN | `song_select_search.rs` (`ui/events/song-select-search.json`) |
| Search keys (text box editing) | PROVEN | `song_select_search_keys.rs` (`text-box-keys/events/song-select-search-keys.json`) |
| Search query syntax | PROVEN | `song_select_query.rs`: 222 queries run through lazer's `FilterQueryParser.ApplyQueries` by `filter-query` (`filter-query/filter-query.json`), ranges, text filters, status and tags equal ours (0 differ). Planted fault `stars` value + 0.5 in `criteria.rs` fails it. Month and year "ago" dates are not in the set (the oracle's output depends on the clock) |
| Filter controls (star rating, mode, sort) | PROVEN | `song_select_panels.rs` `filter_controls_after_each_change` (FilterControl subtree) and `panels_after_the_filter_controls_change` against `ui/events/song-select-filter-controls.json`: slider nub hover and drag, range change, show-converts click, dropdown header hover, sort. Planted fault: toggle hover lighten 0.2 to 0.1 fails the bar test |
| Sort and group dropdown | PROVEN | `song_select_dropdown.rs` (`ui/events/song-select-dropdown.json`) |
| Collections filter | PORTED | `song_select/filter_control.rs`: saved by collection ID (`SongSelectCollectionFilter`), restored on start, a removed one falls back to All beatmaps; host test `song_select_collections.rs`, no oracle reopen scenario yet |
| Details: beatmap metadata (genre, language) | PORTED | `song_select/details_metadata.rs`: a set with an online ID shows lazer's loading spinners until the offline lookup answers "-"; a local set shows "-" at once; test `offline_lookup_shows_spinner_then_dash_for_online_id_and_dash_at_once_for_local` |
| Details: beatmap statistics (stars, BPM, length) | PROVEN | `song_select_details.rs` (`ui/events/song-select-details.json`) |
| Details: personal best bar and row fade-in | PORTED | rows fade in (`details.rs` `rebuild_rows`); the bar never shows offline (STRONG: `LeaderboardManager` Local passes a null `UserScore`); no oracle timing capture yet |
| Details: leaderboard scope dropdown | PORTED | matches lazer offline: the online scopes are listed and show nothing, only Local has scores (`song_select/details.rs:11`); user agreed 2026-12-08 |
| Details: score rows | PROVEN | `song_select_score_rows.rs` (`ui/events/song-select-scores.json`) |
| Score menu (right click on a score) | PROVEN | `song_select_menu_open.rs` (`ui/events/song-select-score-menu.json`) |
| Context menu on a panel | PORTED | `context_menu.rs` creates the empty closed sub menu after a 100 ms hover (`Menu.openSubmenuFor`); no oracle capture yet |
| Options popover | PROVEN | `song_select_options.rs` (`ui/song-select-options/options.json`) |
| Footer: back, mods, random, options buttons | PROVEN | `song_select_footer.rs` (`ui/song-select-footer`) |
| Footer: random button, Shift "Rewind" text | PORTED | `footer.rs` `flash_random_text`, `rewind_action`; host wires Shift, click, right-click, F2; no oracle capture yet |
| Footer: mod display expansion on hover | PORTED | nothing to expand: `ExpansionMode.AlwaysContracted` makes `ModDisplay.expand` a no-op (STRONG) |
| Wedge: title marquee | PROVEN | `song_select_marquee.rs` (golden `song-select-marquee/oracle.json`, map `long-title.osu`: title and artist marquee boxes at 800 to 8000 ms within 0.5 px) |
| Beatmap background | PROVEN | blur sigma matches lazer at 1366x768 and 1920x1080: `lazer_select.rs` `the_background_matches_lazers_blurred_background` against `ui/background-blur-{768,big}` |
| Beatmap pulse box (beat sync) | PORTED | `song_select/slice.rs` (`PulsatingBox`) |
| No-results placeholder | PORTED | `song_select/placeholder.rs`: lazer's text and links with hover colours; local links change the criteria, "searching online" does nothing offline; test `offline_suggestions_dispatch_only_their_own_action` |
| Preview music after selection rests | PORTED | lazer path: no rest of its own, the screen's 150 ms `SELECTION_DEBOUNCE` (300 ms with a key held) is it, then `MusicController.changeBeatmap` (source read; `menu_screen/tests.rs` `lazer_preview_starts_without_a_second_rest`). Stable menu keeps its unmeasured 150 ms (`shortcut:` in `menu_screen.rs`) |
| Clear scores dialog | PORTED | index: `BeatmapClearScoresDialog.cs` to `menu_screen.rs` |
| Collections screen | PORTED | `song_select_collections.rs` (no golden) |
| Start a play from select | PORTED | `lazer_flow.rs` |

## Mod select

| Item | Status | Evidence |
|---|---|---|
| Overlay open, close and layout | PROVEN | `mod_select.rs` (`ui/mod-select`) |
| Text search | PROVEN | `mod_select_textbox.rs` (`mod-select-textbox/textbox.json`); `mod_select.rs` (`mod-select-search/search.json`) |
| Setting dropdown | PROVEN | `mod_select_dropdown.rs` (`mod-select-dropdown/dropdown.json`) |
| Mod panels and incompatibility dimming | PROVEN | `mod_select_panels.rs` (`mod-select-panels/panels.json`, script `mod-select-panels.json`): every node under every mod panel at 16 times while hotkeys select Half Time, Double Time, Hard Rock, Easy, Autoplay (active, incompatible and unavailable looks, the extended text of a changed rate). Found and fixed: the active switch colour is mixed in linear space; the panel kept no `ExtendedIconInformation` |
| Mod settings rows | PROVEN | `mod_select_text.rs` (`mod-select-text/text.json`, oracle `mod-text`): `Mod.SettingDescription` of all 48 mods with each setting changed alone and all together. Found and fixed: `BindableDouble`/`BindableFloat` print `0.0###` ("480.0", "1.3"), floats no longer print the f64 expansion. Known gap: the oracle prints the accuracy challenge percent in the invariant culture ("90.3 %"); the English game prints "90.3%" and the test normalises it |
| Preset column | PROVEN | `mod_select_preset_oracle.rs` (`mod-select-presets/presets.json`, script `mod-select-presets.json`, `ORACLE_MOD_PRESETS=1` with `ORACLE_MOD_IMPORT=1` and `ORACLE_MOD_TOOLTIPS=1`): every node of `ModPresetColumn` (panels, the `+` `AddPresetButton`, search filter, active colours, the panel under an open menu), of `ModPresetTooltip` and of the `OsuContextMenu` at 26 times, with three seeded realm presets (one hovered, filtered by typing `zen` and clearing it, clicked, a new one saved, edited, another menu opened); the selected mods after each click match the oracle's. Found and fixed: the `+` button was a bare box (now `ShearedButton`, own file `sheared_button.rs`), `ModPresetRow` is a `FillFlow` (was nested wrong), tooltip texts are `SpriteText`, the preset panels share the overlay's context menu (was a second one), a closed menu leaves the input queues, and a menu keeps its items after a reload. Shortcuts (`// shortcut:` in the code): the caret beat runs only while the box has focus and the caret loads transparent. Host tests stay in `mod_select_presets.rs`. Not covered: the tooltip of a mod panel under the cursor (`IncompatibilityDisplayingTooltip`, the script selects Hard Rock by key so it never shows) |
| Add preset popover | PROVEN | `mod_select_preset_oracle.rs`: every node of `AddPresetPopover` (name and description `LabelledTextBox`, carets, `Add preset` button) and of `EditPresetPopover` (with `Use current mods`, `Save`) at the same 26 times while a name and description are typed, Tab moves the focus, the preset is saved, then "Edit..." is chosen, a character is deleted and typed and the current mods are used. Found and fixed: the popover container is the main area's (was a second one 98 px off), a same-frame mouse down no longer closes a popover as it opens, `LabelledTextBox` uses the overlay's colour provider, `OsuTextBox` font is 20 and re-lays out on a size change, the buttons are `ShearedButton`s that load in their final state. Shortcut: the name box takes focus two frames after the popover shows (the oracle's first caret fade starts 4 ms later) |
| Footer: rate and star rating counters | PROVEN | `mod_select/footer.rs`: the CS/AR/OD/HP counters (value, 250 ms OutQuad roll, colour) are PROVEN by `mod_select_panels.rs` (rolls at 15800 to 16000 ms; found and fixed: the colour belongs to the `EffectCounter`, not its text). The star rating and BPM counters are PROVEN by `mod_select_footer_map.rs` (`mod-select-map/stars.json`, oracle run with `ORACLE_MOD_IMPORT=1`: the map is imported into the scratch realm, so `BeatmapInfo` has its BPM (152) and the difficulty cache rates it: 3.40 stars, 5.52 with Double Time, 6.79 at 1.79x; the BPM counter rolls 152, 228, 272): the whole `BeatmapAttributesDisplay` at 16 times, node by node. The star rating of each set of mods is read from the golden (the test proves the display: the animation, colour, width and the BPM rate maths, not the calculator). Found and fixed: a bindable only fires when its value changes (the footer restarted the star tween on every mod change); the cache hands a rating over 100 ms after a setting changed plus a frame. Planted faults: BPM without the rate fails 45 nodes at 4600 ms, a star roll of 90 ms per star fails at 15900 ms |
| Attributes tooltip (rate) | PROVEN | `mod_select/model.rs` `rate_of`: the rate is PROVEN against `ModUtils.CalculateRateWithMods` (`mod_select_text.rs`, 12 sets of mods incl. WU, WD and two rate mods). The tooltip drawables (`BeatmapAttributeTooltip`, and the `OsuTooltip` of the rate slider) are PROVEN by `mod_select_footer_map.rs` `attributes_tooltip_matches_the_oracle` (`mod-select-map/tooltip.json`, oracle run with `ORACLE_MOD_IMPORT=1 ORACLE_MOD_TOOLTIPS=1`, an `OsuTooltipContainer` over the overlay): its tree, sizes, colours and positions at 9 times while the pointer rests over the rate slider and then two attribute displays. Found and fixed: the metrics grid has an `Empty()` cell between name and value, and its sprites are mixed in linear colour space (`Interpolation.ValueAt<Colour4>`); `MultiplierSettingsSlider` tooltips end in `x`; `OsuTooltip` text is a plain `SpriteText`; `metricsGrid` and `adjustedByModsText` always exist. The snapshot of the creation frame (17000 ms) is not compared (`shortcut:` in the test: lazer lays the text out and makes the grid cells one update later) |
| Mod hotkeys | PROVEN | `mod_select_panels.rs`: Sequential keys (`mod-select-panels.json`) and Classic keys with Shift (`mod-select-hotkeys-classic.json`, oracle run with `ORACLE_MOD_HOTKEYS=classic`) select the same mods as lazer at the same times, and the panels look the same after each key. Also `overlay::hotkey_tests`, `mod_select_hotkeys.rs`. Known gap: the oracle swaps a cycled mod in two `SelectedMods` changes, ours in one (not compared); a letter key pressed with the focused search box and no text input reaches the hotkeys in lazer, here the box takes it |
| Mod select: Automatically focus search box | PROVEN | on: `mod_select.rs` (search golden types without a Tab); off: `mod_select_panels.rs` `search_box_not_focused_at_start_matches_the_oracle` (`mod-select-panels/no-focus.json`, oracle run with `ORACLE_MOD_SEARCH_FOCUS=off`): hotkeys work at once, Tab gives the box the focus, typing filters. Known gap: the caret of a box that never had the focus is not compared. The setting in the settings panel: `settings/sections.rs` |

## Mods (osu!standard, lazer's `Mods/` folder)

| Item | Status | Evidence |
|---|---|---|
| Mod: Easy | PROVEN | `reference/golden/*.EZ.objects.json` checked by `osu-core/tests/it/golden.rs` (`objects_json`) |
| Mod: Hard Rock | PROVEN | `golden.rs` (`*.HR.objects.json`) |
| Mod: Hidden | PROVEN | `mods_playfield.rs` (`ui/mods-hd`) |
| Mod: Double Time | PROVEN | `golden.rs` (`*.DT.objects.json`) |
| Mod: Half Time | PROVEN | `osu-judge/tests/it/golden_judge.rs` (`every_judge_file_matches_lazer`: every judgement, time offset, score and health against the oracle, `mods-proof/{stacks,repeat_sliders,spinner_heavy}.HT.{auto,mixed}`, 6 files, two identical oracle runs each; the `EZ+HT` objects golden in `golden.rs` covers the objects). A replay played back at a rate is judged on generated passes that are not rate aware (`shortcut:` in the test) |
| Mod: Nightcore | PROVEN | judge files `mods-proof/*.NC.{auto,mixed}` (rate 1.5, same test as Half Time) and the drum beats: `osu-core/tests/it/mod_goldens.rs` `nightcore_beats_match_lazer` against `mods-proof/ui-nc/{linear,multi_bpm,long_hard}.json` (oracle `ui-tree player --mods NC --trace`; 201 beats, worst 6 ms = one host frame). Fix found: lazer skips a beat whose index equals the last played one (the first beat of a timing point that follows one beat of the old point), ours played it (`beat_sync.rs`). The hat (tick rate a multiple of 2) is not covered: no reference map has one |
| Mod: Daycore | PROVEN | judge files `mods-proof/*.DC.{auto,mixed}` (rate 0.75; the oracle needed `DC` added to `SUPPORTED_MODS`), `golden_judge.rs` |
| Mod: Mirror | PROVEN | `golden.rs` (`*.MR_Reflection=*.objects.json`) |
| Mod: Random | PROVEN | stars and pp match lazer with every other mod, Hard Rock and Mirror flips included: `pp_mods_golden.rs` 1710 mod sets, 5130 scores (largest relative difference 1.1e-16 stars, 8.1e-14 pp), objects goldens at 1e-9 (the 1e-7 of commit 24c32d7 was fixed in 76a669d: lazer's `PathControlPoint` setter keeps a -0 as 0) |
| Mod: Difficulty Adjust | PROVEN | `golden.rs` (`DA_ApproachRate` objects goldens) |
| Mod: Traceable | OUT | Fun mod, out of scope for a practice client |
| Mod: Flashlight | PROVEN | `mods_playfield.rs` (`ui/mods-fl-break` family) and `lazer_flashlight.rs` (no golden) |
| Mod: Blinds | PROVEN | `osu-lazer/tests/it/mods_playfield.rs` `blinds_panels_match_lazer` (the four `ModBlindsPanel` quads at 7 snapshots of golden `ui/mods-bl`, health from the judge golden, worst 0.45 px: the shortcut in `blinds.rs` about the ease start is that difference); score multiplier 1.24 (also with Hidden) by `mods-proof/stacks.BL.*` and `stacks.HD+BL.*` judge files. Fix found: the Blinds score multiplier was missing |
| Mod: Classic | PROVEN | `classic_skin_compare.rs` (`ui/mods-cl-classic/linear.json`) |
| Mod: Autoplay | PROVEN | `appfix.rs` (`*.NM.autoplay.json`) |
| Mod: Relax | PROVEN | `golden_judge.rs` against `*.RX.{auto,aim,sliders,spinners,mixed}` and `HR+RX` (4 maps); pp by `pp-mods` |
| Mod: Autopilot | PROVEN | `golden_judge.rs` against `*.AP.{auto,timing,notelock,mixed}` and `AP+HR`; pp by `pp-mods` |
| Mod: Cinema | PROVEN | judgements and score: `golden_judge.rs` against `mods-proof/stacks.CN.{auto,mixed}`; hidden playfield and HUD: `frame.rs` test `cinema_hides_playfield_and_hud_like_the_oracle_and_leaves_the_picture_undimmed` reads `mods-proof/ui-cn/linear.json` (`DrawableOsuRuleset` and every `HUDComponentsContainer` at alpha 0, no background in the Player tree) and checks ours draws only the picture, as bright as the picture gets whatever the dim. The undimmed picture itself is STRONG (`ModCinema.ApplyToPlayer` `IgnoreUserSettings`): the oracle's tree has no background node |
| Mod: Target Practice | PROVEN | objects and judge goldens `TP_Seed=*`, `HR+TP`, `HD+TP` (`golden.rs`, `golden_judge.rs`), the playfield `mods_playfield.rs` `target_practice_matches_lazer` (golden `ui/mods-tp`); pp by `pp-mods` |
| Mod: Accuracy Challenge | PROVEN | `golden_judge.rs` against `*.AC.*`, `AC-std97`, `AC-max999` (`stacks`, `repeat_sliders`; auto, aim, mixed) |
| Mod: Perfect | PROVEN | `golden_judge.rs` against `mods-proof/{stacks,repeat_sliders,spinner_heavy}.PF.{auto,mixed}` (judgements, score, health and the `would_fail` judgement and time) |
| Mod: No Fail | PROVEN | `golden_judge.rs` against `mods-proof/*.NF.{auto,mixed}`. Fix found: the score multiplier 0.5 was missing (lazer 500000, ours 1000000 on the auto play); `osu_core::Mods` now carries `no_fail` and `blinds` for it and the app sets them from its extras |
| Mod: Sudden Death | PROVEN | judgements and `would_fail`: `golden_judge.rs` against `mods-proof/*.SD.*` and `*.SDT.*` (`SD:FailOnSliderTail=true`, ported in `health.rs`); the mod screen sets Fail on slider tail (`lazer_mods.rs` test `sudden_death_slider_tail_setting_reaches_play_and_round_trips`) |
| Mod: Spun Out | PROVEN | `golden_judge.rs` against `*.SO.{auto,spinners,mixed}` (`spinner_heavy`, `stacks`, `catmull`) |
| Mod: Strict Tracking | PROVEN | `golden_judge.rs` against `*.ST.{auto,sliders,aim,mixed}` and `HD+ST` (4 maps) |
| Mod: Single Tap | PROVEN | `golden_judge.rs` against `*.SG.{auto,timing,notelock,mixed}` |
| Mod: Alternate | PROVEN | `golden_judge.rs` against `*.AL.{auto,timing,notelock,mixed}` |
| Mod: Magnetised | OUT | Fun mod, out of scope for a practice client |
| Mod: Deflate | OUT | Fun mod, out of scope for a practice client |
| Mod: Muted | OUT | Fun mod, out of scope for a practice client |
| Mod: Freeze Frame | OUT | Fun mod, out of scope for a practice client |
| Mod: Touch Device | OUT | touch input is not used by this client (mouse and tablet only); the mod can still be picked by hand and its pp is PROVEN by `pp-mods`; user decision 2026-12-08 |
| Mod: Approach Different | OUT | Fun mod, out of scope for a practice client |
| Mod: Barrel Roll | OUT | Fun mod, out of scope for a practice client |
| Mod: Bloom | OUT | Fun mod, out of scope for a practice client |
| Mod: Bubbles | OUT | Fun mod, out of scope for a practice client |
| Mod: Depth | OUT | Fun mod, out of scope for a practice client |
| Mod: Grow | OUT | Fun mod, out of scope for a practice client |
| Mod: Repel | OUT | Fun mod, out of scope for a practice client |
| Mod: Spin In | OUT | Fun mod, out of scope for a practice client |
| Mod: Synesthesia | OUT | Fun mod, out of scope for a practice client |
| Mod: Transform | OUT | Fun mod, out of scope for a practice client |
| Mod: Wiggle | OUT | Fun mod, out of scope for a practice client |
| Mod: Object Scale Tween | OUT | Fun mod, out of scope for a practice client |

## Playfield and objects

| Item | Status | Evidence |
|---|---|---|
| Hit circle: Argon appearance and approach | PROVEN | `argon_playfield.rs` (`ui/argon-playfield`, 28 dumps) |
| Hit circle: Triangles (default skin) | PROVEN | `triangles_playfield.rs` (`ui/triangles-playfield`) |
| Hit circle: legacy skin | PROVEN | `legacy_playfield.rs` (`ui/legacy-playfield`) |
| Hit circle: miss and hit states | PROVEN | `play_states.rs` `missed_and_late_hit_objects_with_ball_and_follow_circle_match_lazer` (golden `ui/play-states/mixed.json`: lazer's own `Player` playing the perturbed replay `repeat_sliders.NM.mixed`, 17 snapshots with missed circles and slider heads, Meh and Ok hits; geometry 0.5 px, colour and alpha 1/255). One exception, an ignored test with the numbers: 10 ms after an Ok on a slider head the head's two `CircularContainer` corner radii are 0.83 and 0.69 px off (quad and alpha equal; lazer's value lies between our two steps, so its draw read a size from a time between ours: LEAD, not the feed's step and not the replay handler's important-section rule, which lazer leaves off (`FrameAccuratePlayback` is false outside its own tests); the slider-head animation itself is on lazer's timing everywhere else); `circle_states.rs` keeps the STRONG source checks |
| Hit circle: stacking | PROVEN | Stack heights and stacked positions: `osu-core` `golden.rs` against every `*.objects.json` (stack_height and stacked_x/y, exact and 1e-3; 1,154 stacked objects over 16 maps with NM, more with mods). Paint order of objects on one start time: `osu-lazer/tests/it/hit_order.rs` against `ui/hit-order/ties.json` (oracle `ui-tree player` on a made-up map `ties.osu` with three circles on one time, a stacked pair, a slider and two circles on one time; `check/capture_hit_order.sh`, two identical runs; the tree check reads every hit object subtree in paint order); planted fault: the tie-break `y_child_id.cmp(&x_child_id)` flipped fails it. `hit_object_order.rs` unit tests stay (`HitObjectContainer.Compare`) |
| Hit circle: hidden approach (Hidden) | PROVEN | `mods_playfield.rs` (`ui/mods-hd`) |
| Slider: body | PROVEN | `slider_meshes.rs` (`bezier_heavy.NM.autoplay.json`); `argon_playfield.rs` |
| Slider: snaking in and out | PROVEN | `settings_effects.rs` (`snaking-off.json`) |
| Slider: ball | PROVEN | `ArgonSliderBall` / `DrawableSliderBall` nodes in `argon_playfield.rs` (autoplay) and `play_states.rs` (dropped sliders, same compare) |
| Slider: head, tail, ticks, repeat arrows | PROVEN | `settings_effects.rs` (repeat arrow fade-in in the commit) and `argon_playfield.rs` |
| Slider: legacy body | PROVEN | `osu-lazer/tests/it/legacy_pixels.rs` `legacy_{linear,repeat,ticks}_pixels_match_lazer`: oracle `ui-tree player --skin classic --pixels --playfield-only` (`reference/golden/ui/legacy-pixels-a`, `check/capture_legacy_pixels.sh`, two identical oracle runs), 22 snapshots, whole frame but the replay overlay and the judgement burst: region mean <= 2/255, edge-tolerant max <= 24/255 (measured 21). Planted fault: the colour ramp read analytically (hard border edge) fails at 77 to 125/255. Needed lazer's 1D path texture in `osu-render` `slider.wgsl` (`legacy_texel_colour`, proposal for osu-render) |
| Slider: legacy skin missing piece fallback | PROVEN | `legacy_pixels.rs` `legacy_missing_slider_pieces_fall_back_like_lazer`: a user skin without `sliderb*` and `sliderfollowcircle` (`check/make_test_skins.py`) in front of the classic skin, played by lazer through the oracle's new `--skin-folder` (`legacy-user-skin-a/nopieces`, two identical runs); our chain (`FolderSkinStack`) takes the pieces from the classic layer and matches the pictures as above. Evidence is the pixel match only: no planted-fault run |
| Slider: follow circle | PROVEN | `ArgonFollowCircle` nodes in `argon_playfield.rs` (press, tracking) and `play_states.rs` (release on a dropped slider; planted 150 to 120 ms release makes it fail by 1.33 px) |
| Reverse arrow | PROVEN | `settings_effects.rs` (repeat arrow fade-in) |
| Spinner: glow and disc (Argon) | PROVEN | `spinner_glow_pixels.rs` (`ui/spinner-glow-argon-a`, `spinner-glow-triangles-a`) |
| Spinner: objects and timing | PROVEN | `spinner_pool.rs` (`*.NM.autoplay.json`) |
| Spinner: rotation and spm | PROVEN | `spinner_display.rs` `spinner_rotation_and_spm_match_lazer`: `PlayMode` fed the auto player in the oracle's 4 ms steps against `ui/spinner-argon.json` at 3 snapshots (spinner_heavy, 119 spm while the rate climbs, then 477): the disc's tick ring to 0.001 degrees (-199.001, -2138.770, -4144.063), the `SpinnerRotationTracker.Rotation` of the same pass (-207.936, -2150.290, -4155.585) and `SpinsPerMinute` truncated to the `119`, `477`, `477` the oracle shows; planted fault: tracker damp 0.99 to 0.98 fails at -283.9 vs -199.0. No code change needed |
| Spinner: legacy blinking bar | PROVEN | `RNG.NextBool(chance)` is `NextDouble() < chance` on the oracle-seeded framework RNG. `legacy_pixels.rs` `legacy_old_style_spinner_matches_lazer` (no longer ignored) matches all 16 snapshots of `legacy-user-skin-a/oldspin` (two identical oracle runs, skin `old-spinner`). The stream index now equals lazer's: the oracle's `ORACLE_RNG_LOG` run lists the draws before the spinner (10 from the file skin's `SmokeSegment`s at load, the cursor's break particles (4 per particle; the capture never told the playfield `IsBreakTime`, and the spewer's `Active` reset must come before the frame's first mouse move), 4 from the skip overlay's triangles after the first particle, 28800 from 192 judgement bursts); the spinner's first draw is number 29062 in both, and the draw count matches the oracle's at every pass time up to 44304 ms. Two more fixes the compare needed: the metre only updates while the spinner is present (`FadeInFromZero` starts at `StartTime - TimeFadeIn`, no draw before), and a file-skin capture's snapshot comes after the whole host frame (a replay-frame pass and the frame's own pass share a time). Left: the argon captures still stop after the first pass of the frame (shortcut in `playfield/capture.rs`: lazer's cursor seems to update once per host frame) |
| Follow points | PROVEN | `FollowPointRenderer` subtrees in `argon_playfield.rs` and `play_states.rs` `follow_points_match_lazer_in_a_missed_play` (planted 400 to 380 ms fade fails by 0.04 alpha) |
| Judgement pieces (Great, Ok, Meh, Miss) | PROVEN | Great: `argon_playfield.rs`; Ok, Meh, Miss: `play_states.rs` `judgement_pieces_ok_meh_miss_match_lazer` (the `JudgementContainer` subtree: position, rotation, scale, alpha through their 800 ms drift; planted miss rotation 40 to 30 fails) |
| Combo colours | PROVEN | `settings_effects.rs` (`combo-norm-80.json`) |
| Kiai flash (legacy) | PROVEN | `legacy_playfield.rs` `kiai_flash_matches_lazer`: every node of the hit objects (alpha 0.3 on each kiai beat, the fade over beat length - 80 ms, the flash colour) against `legacy-pixels-a/kiai` (oracle, linear.osu kiai from 58516, `StarFountains=off`, 5 snapshots, two identical runs); planted fault: flash alpha 0.2 fails. `legacy_pixels.rs` `legacy_kiai_flash_pixels_match_lazer` agrees in pixels (it cannot tell the flash alone). Found and fixed on the way: the flash colour's `add` used wrapped byte casts where lazer uses `int` casts. Wired through `BeatSynced` from the playfield (`Playfield::beat_source`); the Argon and Triangles `KiaiFlash` are still not driven |
| Break overlay (arrows, counters) | PROVEN | `mods_playfield.rs` (`ui/break-fl`, `break-fl-pixels`) |
| Break: lighten playfield | PROVEN | Lazer presentation: `break_dim.rs` against lazer's own `DimmableBackground` (oracle target `break-dim`, `reference/golden/break-dim/dim-05.json`, `dim-02.json`, `dim-off.json`, two identical runs each): `osu-app/tests/it/break_dim_oracle.rs` compares the container colour at 12 times to 1e-4 (the first 800 ms OutQuint fade from white, the break's 0.3 lightening retargeting it at 1500 ms, a dim of 0.2 that has only 0.2 to give, the setting off). Fix found: the framework mixes a colour fade through linear space (0.8078 at 100 ms where ours read 0.7565); `BreakDim` now does for the lazer presentation. Planted sRGB mix and `BREAK_LIGHTEN_AMOUNT` 0.25 each fail it. The stable presentation keeps its measured curve (`break_dim.rs` shortcut, needs stable measurements at other dims) |
| Break: timing | PROVEN | `break_time.rs` `break_time_matches_lazer_on_every_probe`: oracle `breaks` (lazer's decoder, `BreakPeriod.HasEffect`, `BreakOverlay.BREAK_FADE_DURATION`, `PeriodTracker.IsInAny`, `DrawableOsuRuleset.GameplayStartTime`) on ten maps, `golden/<map>.breaks.json`, two identical runs: the gameplay start, the 32 periods lazer keeps and 11,232 probe times (period edges at +-1, +-0.5, 0 ms and a 250 ms sweep, 1,057 inside a break) all agree; planted fault: fade duration 325 to 300 fails. The third term (`ScoreProcessor.HasCompleted`) needs a play: STRONG (`is_break_time` takes `t >= end_ms`, covered by `the_score_completing_is_break_time`), and the glue of `BreakTracker.updateBreakTime` is read from the source in the oracle, not run |
| Playfield: fade to red at low health | PROVEN | `osu-lazer/tests/it/failing_layer.rs` `the_failing_layer_matches_lazer_frame_by_frame`: oracle `ui-tree fail` (no input, health drains; `check/capture_failing_layer.sh`, `reference/golden/fail-layer/fail.json`, two runs identical but `wall_ms`), 17 consecutive 4 ms frames (host 7104 to 7168) around the moment health falls under 0.2; every node of the `FailingLayer` subtree (container alpha lerped one frame at a time, 0.001289 at the first frame under 0.2, `Red`, additive blending, the two gradient boxes, quads at the 1.40625 UI scale) through `ui_compare.py tree`, fed the layer's own `Current` and `ElapsedFrameTime` the oracle read. Planted faults: lerp factor 0.01 to 0.02 fails; health + 0.01 fails (`a_layer_fed_the_wrong_health_fails_the_compare`). The oracle's `player` probe now carries `health` and `failing_layer`. No code change needed. Not compared: the 400 ms fade of the layer's own alpha (`FadePlayfieldWhenHealthLow` toggled; unit test only) |
| Playfield: blinds | PROVEN | Same evidence as "Mod: Blinds": `mods_playfield.rs` `blinds_panels_match_lazer` (four `ModBlindsPanel` quads at 7 snapshots of `ui/mods-bl`, health from the judge golden, worst 0.45 px against a 0.5 px limit). Planted fault: `LENIENCY` 0.1 to 0.15 fails it (panel at 297.6, lazer 326.4 at t=2744). Not covered by any capture: the opening in a break (`enterBreak`/`leaveBreak`, the map has none) stays STRONG |
| Playfield: flashlight | PROVEN | `playfield/flashlight.rs`: size, break/combo resize, seek follow lazer; position over autoplay against `ui/break-fl` and `ui/mods-fl` (`mods_playfield.rs`, 2 events per replay pass by fit). The host now hands the field every mouse move of the frame (`LazerField::push_cursor_move` from `feed_events`, before the judge's 0.5 ms merge, and 2 per replay pass): `lazer_flashlight.rs` `every_mouse_move_of_a_frame_steers_the_light` checks the field gives what a standalone light fed the same events gives. Live mouse = 1 event per OS move is STRONG, not compared; Auto (not a replay) still gives one move per frame (`shortcut`) |
| Playfield: star fountains | PROVEN | `star_fountain.rs` (`fountains/linear-argon-1080.json`) |
| Playfield: fountain sounds | PORTED | `fountain_audio.rs`: user skin, then fallback skin, then lazer resources; loaded at skin load or change, cache keyed by content hash (test `two_skins_with_different_fountain_shoot_bytes_give_different_samples`) |
| Playfield: particles | PORTED | `playfield/particles.rs`. Not PROVEN: the tree dump holds no particle quads, and a new oracle run of the classic skin's kiai section (`--setting StarFountains=off`, linear.osu gameplay 58816 to 59856, two identical runs) shows stars at 59016 ms where ours differ from lazer's (596 pixels over 24 in the cursor box; with particle drawing off 846), while at the other times neither side draws a visible star, so those frames do not test the spewer (a planted `GRAVITY` 120, `KIAI_PER_SECOND` 50 and `PARTICLE_DURATION_MAX` 800 left them unchanged). Lead: one mouse move per host pass (`capture.rs` `set_input`) against lazer's per-event `OnMouseMove` changes `cursorVelocity` | **Update 2026-12-08**: the lead is half right. A moved cursor gets two mouse events per 4 ms pass in lazer (the flashlight's fit), so `capture.rs` now feeds the spewer two (`Cursor::set_input_events`); at 59116 ms the cursor box falls from 4186 to 1012 pixels over 24, at 59016 it stays at ~600 (608). New golden `legacy-pixels-a/kiai-stars` (8 times 58816 to 59556, two identical runs, `legacy_pixels.rs` `legacy_kiai_stars_match_lazer`, ignored until it passes): planted `GRAVITY` 120 and `KIAI_PER_SECOND` 50 now change the counts (595/2557/1528/2692), so these frames do test the spewer. What is left in the box is mostly the cursor trail's stars and the judgement burst, not told apart from the spewer yet. Stays PORTED |

## Cursor and input

| Item | Status | Evidence |
|---|---|---|
| Playfield cursor | PROVEN | `playfield/cursor.rs`; index `OsuCursor.cs`. The `OsuCursorContainer` subtree (cursor, trail, expand) is in the tree compares against lazer's own `Player`: `argon_playfield.rs`, `settings_effects.rs` (`cursor_ripples_on_match_lazer`, with autoplay's key presses), `legacy_playfield.rs` (`legacy_cursor_rotation_and_expansion_match_lazer`, the cursor alone). Planted `PRESSED_SCALE` 1.25 fails the Argon compares (geometry 1.8 px), `LEGACY_PRESSED_SCALE` 1.35 the classic one |
| Cursor rotation | PROVEN | `playfield/cursor.rs`: a real `RotateTo(0).RotateTo(360, d).Loop(0)` transform (osu-ui keeps a removed instant transform in its sequence so `Loop` re-adds it); osu-ui test `a_spin_keeps_turning_after_its_instant_start_was_removed`. Against lazer's classic cursor: `legacy_playfield.rs` `legacy_cursor_rotation_and_expansion_match_lazer` (the spinning sprite at 201.6 degrees at 5600 ms gameplay, 36 a second, 8 snapshots of `ui/legacy-playfield/linear.json`); planted `LEGACY_REVOLUTION_DURATION` 9000 fails it (geometry 28.7 px) |
| Cursor trail | PROVEN | `settings_effects.rs` (`cursor-trail-off.json`) |
| Cursor ripples | PROVEN | `settings_effects.rs` `cursor_ripples_on_match_lazer` (`cursor-ripples/ripples-on.json`); `no_alloc` `clicking_ripples_do_not_allocate_in_steady_state`; shortcut: a file skin's `cursor-ripple` is not drawn |
| Cursor size (gameplay and auto) | PORTED | `settings/sections.rs` |
| Hold-to-menu button | PROVEN | `hold_oracle.rs` (`hold-button`) |
| Click-to-resume cursor (pause) | PORTED | `osu-lazer/src/resume.rs` (OsuResumeOverlay: hit keys and mouse buttons resume, held keys released first, break resumes at once, focus loss or settings cancel back to the pause menu); tests `resume_overlay.rs`, `resume_input.rs`, `app/resume_tests.rs`, no oracle golden |
| Gameplay keys (hit keys) | PORTED | both settings panels rebind the two hit keys (commit 736c49b, `settings/keys.rs`); the raw and winit input paths read the shared binding |
| Hit policy (start-time ordering) | PROVEN | `golden_judge.rs` `start_time_ordered_hit_policy_matches_lazer`: the 9 plain-mod `notelock` and `mixed` judge files (replays that press a later circle while an earlier one waits) match lazer judgement for judgement; 20 later hits in them miss an earlier circle in the same pass (`HandleHit`), and the same replays judged with the Classic note lock disagree with lazer in 6 of the files, so the files tell the two policies apart. Planted fault: `check_hittable` always taking the legacy branch fails it |
| Mouse-wheel volume adjust | PORTED | Alt+wheel and the overlay: `lazer_volume.rs`; main menu and loader: `ScrollAdjustsVolume` nodes; song select: `song_select/screen.rs` (`song_select_volume.rs`); gameplay: `GameplayScrollWheelHandling` in `app.rs` `window_event` (STRONG: `ScrollAdjustsVolume.cs`, `GameplayScrollWheelHandling.cs`; no oracle volume probe) |

## HUD

| Item | Status | Evidence |
|---|---|---|
| Score counter (Argon) | PROVEN | `hud_pixels.rs` (`ui/hud/linear-argon-1080.json`) |
| Accuracy counter | PROVEN | `hud_pixels.rs` |
| Combo counter | PROVEN | `hud_pixels.rs` |
| Health bar (Argon) | PROVEN | `hud_pixels.rs`; `hud_score_health.rs` |
| Health bar (Triangles) | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` `triangles_hud_tree_matches_oracle` (every node, the glow edge effect included, at 8 snapshots of `ui/hud/linear-triangles-1080.json`) and `triangles_hud_regions_match_oracle` (the two bars as pixel regions `health_bg`, `health_fill` at 8 snapshots of `ui/hud-only/linear-triangles-1080`, mean <= 0.02/255). The glow's flash at t=6700 (0.7996) agrees too: the gap that was listed here came from the feed (see Rolling counters), not from the flash's start time (`DefaultHealthDisplay.Flash` starts in the host frame the judgement was applied in) |
| Song progress (Argon) | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` `argon_hud_tree_matches_oracle` (8 snapshots) and `argon_song_progress_matches_oracle` (pixels, t=30000) |
| Song progress (graph) | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` `triangles_hud_tree_matches_oracle` (the graph's ~1800 nodes at 8 snapshots) and `triangles_hud_regions_match_oracle` (region `progress`, mean 0.001/255 at all 8). `hud/default_progress.rs` (shortcut: columns appear 1052 ms after first frame; the oracle agrees at every snapshot) |
| Key counter | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` region `keys` of `argon_hud_regions_match_oracle_when_settled`, `triangles_hud_regions_match_oracle` and `classic_hud_regions_match_oracle_when_settled`; counts and nodes in the three tree tests |
| Hit error meter (bar) | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` regions `herr_l`, `herr_r` (Argon and Triangles, 8 snapshots) and the tree tests (`hud/hit_error.rs`). The autoplay's hits are all near offset 0, so the ticks are checked at one position; other offsets are checked by the judge goldens, not here |
| Hit error meter (legacy bar) | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` region `herr` of `classic_hud_regions_match_oracle_when_settled` and `classic_hud_tree_matches_oracle` (same autoplay limit as the bar meter) |
| Mod display | PROVEN | `osu-lazer/tests/it/hud_pixels.rs` the Argon `mods` region, the Triangles `mod_shape` and `mod_icon` regions and the three tree tests, with one mod (Autoplay); a second mod is not in the fixture (`hud/mods.rs` shortcut: second change scheduled differently, so that case stays unchecked) |
| Rolling counters | PROVEN | `hud_anim.rs` for the settled values, and the oracle compares `osu-lazer/tests/it/hud_pixels.rs` `argon_hud_tree_matches_oracle`, `triangles_hud_tree_matches_oracle`, `classic_hud_tree_matches_oracle` (every node, the score, accuracy and combo texts at t=6700 and t=9000, mid-roll, included; no node excluded but the host-scripted pp text) and the pixel regions at all 8 snapshots (`argon_hud_regions_match_oracle_when_settled`, `triangles_hud_regions_match_oracle`, `classic_hud_regions_match_oracle_when_settled`). Also the Triangles score text at each of 58 oracle frames (every 8 ms from gameplay 5992 to 6448, 1000 ms rolls, five overlapping rolls): all 58 equal (`hud_check --golden <series>`; the series is not kept as a golden). The cause of the old 1 to 18 point misfit was the check's feed, not the roll: `hud_check` judged the replay at 16 ms host steps (`run_replay_observed`) while the oracle's `player` target steps 4 ms, so a time-based result (a slider tick) reached the HUD one host frame late (oracle: the 5100 total at host frame 6280, ours at 6284). lazer: `RollingCounter.TransformCount` -> `Transformable.TransformTo`, start = `TransformStartTime` = `Clock.CurrentTime` of the counter in the frame the bindable changed (`TargetGroupingTransformTracker.UpdateTransforms` reads the start value at that start, `u.Apply(t.StartTime)`), exactly what `hud::overlay::pre_update` did |
| HUD visibility mode | PORTED | `settings/sections.rs` ("HUD overlay visibility mode") |
| Gameplay leaderboard | PORTED | `hud/leaderboard.rs` follows `OsuSetting.GameplayLeaderboard`; collapses during active play and expands in breaks, pause, fail, replays and while Control is held (`CollapseDuringGameplay`, lazer 500 ms transitions); its transitions run on the gameplay clock, so they hold while paused (lazer's HUD sits in `GameplayClockContainer`, STRONG) |
| Performance feed | PROVEN | live pp counter (lazer `PerformancePointsCounter`) in `osu-app/src/lazer_hud.rs` `PpFeed`: `lazer_hud.rs` test `live_pp_matches_lazer_per_judgement_around_slider_head_tick_tail` compares all 1711 values with golden `repeat_sliders.NM.mixed.pp-replay.json` |
| Spectator list | OUT | online |
| HUD fade-in | PROVEN | `hud/overlay.rs` `update_entry_fade` (`HUDOverlay.FADE_DURATION` 300 ms OutQuint on `mainComponents`, `rulesetComponents`, `TopRightElements`, `TopLeftElements`; hidden first, the fade starts when the Player loads). `hud_pixels.rs` `hud_fade_in_matches_oracle` compares the four targets' alpha against `ui/hud-skip/linear-argon-1080.json`, whose first two snapshots (gameplay 47 and 165 ms) are mid-fade: 0.5818 and 0.9835, to 1/255; `examples/hud_check.rs` now feeds the fade from the HUD's load. Planted OutQuad instead of OutQuint fails it (0.2944 vs 0.5818). The components inside the targets have fades of their own (song progress 0.396 at 47 ms, health bar, avatar, spectator list) that are not compared. Not modelled: `HUDVisibilityMode` Never, ToggleInGameInterface, hold-for-HUD (listed in the `overlay.rs` header) |
| Legacy HUD (classic) | PROVEN | `hud_pixels.rs` (`ui/hud/linear-classic-1080.json`) |
| Legacy progress pie | PORTED | `hud/legacy/progress.rs` (`LegacySongProgress`: pie, intro run backwards in green, 0.92 holder) in the lazer HUD, placed by the legacy layout; `osu-app/src/legacy/hud.rs` `song_progress` draws it in the stable-look HUD. Tree compared in `hud_pixels.rs` `classic_hud_tree_matches_oracle` (`ui/hud/linear-classic-1080.json`, 8 snapshots). The "plain strip" the old note meant is `practice_strip`: osu-rs's own loop-point display for practice, not a replacement of the pie, kept on purpose |
| Failing health state | PROVEN | `hud/failing.rs` is the `FailingLayer`: proven with "Playfield: fade to red at low health" (`failing_layer.rs`, `reference/golden/fail-layer`) |
| Skip button | PROVEN | `hud/skip.rs`. Tree PROVEN at six snapshots (`hud_pixels.rs` `skip_overlay_matches_oracle_while_it_fades`: the `ButtonContainer`'s 300 ms fade-in, the `FadeContainer`'s hide at 996 ms, the remaining-time bar). Pixels PROVEN: `skip_button_pixels_match_oracle` compares the whole overlay against the oracle's `--hud-only --pixels` frame at host 1000 ms, region mean 2/255 (was 444 pixels over 8). Two causes: the `TrianglesV2` outline drew from the wrong place in the framework `RNG` stream (the oracle's `ORACLE_RNG_LOG` run: draws 0 to 9 are the cursor's `SmokeSegment`s, the skip button's triangle takes 10 to 13, so `hud_check` reseeds and skips ten), and `SpriteIcon.Shadow` was not drawn (now `Tree::set_sprite_icon_shadow`, the shadow quad of `SpriteIconDrawNode`). Planted faults: no chevron shadow and nine predraws instead of ten both fail |

## Break, fail, pause, retry

| Item | Status | Evidence |
|---|---|---|
| Pause overlay: events and layout | PROVEN | `no_alloc/pause_slice.rs` (`tools/lazer-oracle/scripts/pause-events.json`) |
| Pause overlay: click the orange cursor to resume (`OsuResumeOverlay`) | PROVEN | `resume.rs` (lazer's osu! ruleset has no countdown, it asks for a click on the orange cursor; `DelayedResumeOverlay` is only used with Autopilot and Touch Device). Oracle target `resume` (`check/capture_resume.sh`, `reference/golden/resume/resume.json`, two identical runs, script `tools/lazer-oracle/scripts/resume-events.json`: pause at 4500, click Continue at 5000, click the orange cursor at 6800). PROVEN: `resume_oracle.rs` `the_resume_overlay_fades_and_its_message_match_lazer` (root fade 500 ms OutQuint, message) and `the_whole_resume_overlay_matches_lazer` (the whole subtree at 12 times: the orange cursor is a bare `OsuCursor` under `scaleTransitionContainer`, `Appear` runs one update late like lazer's `Schedule` (colour white until then, scale 4 then 1 over 1000 ms OutQuint), the local `OsuCursorContainer` stays at the origin for its first updates, circles' corner radius from the second update; hosted in `OsuPlayfieldAdjustmentContainer` in `lazer_play.rs`, scale 2.25 at 1080p); planted `appear_in` 1 instead of 2 fails it (geometry 576 px at 5004 ms). Left as the host's part: the press that resumes is swallowed by the host (`resume.rs:8`) |
| Fail: screen animation | PROVEN | `osu-app/tests/it/lazer_field.rs` `fail_animation_matches_lazer` against `ui/fail.json`: at 392 ms (read from the red flash layer's alpha `FadeOutFromOne(1000)`) and at the end the `Content` scale 0.926 and 0.85, rotation 0.4945 and 1 degree, colour 0.9439 and 0.502 (`FadeColour(Gray)`), screen quad to 0.02 px and flash alpha. Fix found: the grey fade was linear in sRGB; the framework interpolates colours through linear space (0.9439 at 392 ms where ours read 0.9219), now `osu_ui::colour::lerp_color4`. Planted fault: the old fade fails it. The objects' drop, shrink and fade (`fail_drop.rs`) is still STRONG: the oracle's track slows with the fail so a tree compare needs the audio clock |
| Fail: fail sound | PORTED | `osu-audio/src/fail.rs` |
| Fail: retry hotkey overlay | PORTED | `app.rs` (`HotkeyRetryOverlay`) |
| Gameplay menu overlay (Esc) | PORTED | `app.rs` (`GameplayMenuOverlay`). Layout and events PROVEN (`pause_slice.rs`). Esc glue against the oracle (`esc-pause.json`, `esc-fail.json`, `check/capture_esc.sh`, goldens in `reference/golden/ui/events`, two runs identical but `wall_ms`; `osu-app` `esc_play.rs`): Esc pauses (PauseOverlay visible at the key, clock stopped), Esc on it chooses Continue, Esc on the FailOverlay quits (screen exits at the key), all matched through `route_overlay_key`. Fixed: Esc during the fail animation showed nothing in ours; lazer shows the FailOverlay at once (`OverlayKeyAction::ShowFailNow`, planted fault fails). DIVERGENCE found, not changed (needs a decision): in four oracle runs Esc on the pause overlay resumes at once with no orange cursor (`OsuResumeOverlay.PopIn` sees the gameplay cursor hidden under the pause overlay), only a click on Continue showed it (`resume` golden); ours shows the orange cursor after Esc when the pointer is in the playfield, and `resume_input.rs` `rebound_pause_key_works_twice_for_continue` and `keyboard_continue_with_pointer_parked_on_target_resumes_with_z` encode that. Not proven: Esc while the resume overlay is up (the oracle never showed it with the keyboard). Kept different on purpose (user, 2026-12-08): Esc on the pause overlay shows the orange cursor to click, where lazer resumes at once |
| Skip intro button | PROVEN | `hud/skip.rs`. Pixels: see "Skip button". The click: oracle script `skip-click.json` (`check/capture_skip_click.sh`, `reference/golden/ui/events/skip-click.json`, two runs identical but `wall_ms`): a click at host 700 jumps the play from 440.098 to 3016 ms (gameplay start 4016 minus a second); a click at host 1500, after the skip period, does nothing (no `mouse_down` reaches the `Button`). `osu-app` `skip_click.rs` `the_click_skips_to_the_second_before_the_gameplay_start_and_only_once`: `play_keys::skip_target` gives 3016 from 440.098 and `None` at 3808, and `SkipOverlay::hit` takes the click at the oracle's pointer only inside the skip period. Planted `MINIMUM_SKIP_MS` 1500 fails |

## Player loader

| Item | Status | Evidence |
|---|---|---|
| Loader: background, title and metadata | PROVEN | `player_loader_pixels.rs` (`ui/player-loader/*`); `player_loader_slice.rs` (`player-loader.json`) |
| Loader: inactive state | PROVEN | `player_loader_inactive_pixels.rs` (`loader-inactive`) |
| Loader: settings pane (offset, volume) | PORTED | `player_loader/settings.rs`: "adjust the global offset" link hovers, clicks and opens settings at Audio offset (`ShowAtControl`); tests `player_loader_slice`, `settings_slice`; shortcut: handlers on the word nodes, no `DrawableLinkCompiler` node |
| Loader: wheel scroll on pane | PROVEN | `player_loader_scroll.rs` (golden `loader-scroll/player-loader.json`, script `player-loader-scroll.json`: the content's top edge through the overscroll and spring back, within 1 px) |
| Loader: track preview and sounds | PORTED | `player_loader/` (no golden) |

## Results

| Item | Status | Evidence |
|---|---|---|
| Results: layout and timing | PROVEN | `results_slice.rs` (`results-flair/a/results.json`); `results_pixels.rs` (`results-px/a`) |
| Results: accuracy circle | PROVEN | `HideAlphaDiscrepancies` true as in lazer; `results_pixels::rank_badge_arrival_pixels_match_the_oracle` (golden `results-px/c`, two runs); planted false fails it |
| Results: rank badge and tick sounds | PROVEN | `results_sounds.rs` (golden `results-sounds/results-flair-trace.json`: every swoosh, dink, tick and impact with its time, volume and frequency; the applause time is wall-clock in the oracle and is not compared) |
| Results: statistics panel | PROVEN | `osu-lazer/tests/it/results_stats.rs` `the_statistics_panel_and_the_timing_graph_match_the_oracle`: oracle `ui-tree results --hit-events` on catmull (`check/capture_results_stats.sh`, `reference/golden/results-stats/catmull.json`); the whole `StatisticsPanel` subtree (4,341 nodes: item containers and headers, chart, graph, average hit error, unstable rate, heatmap) at 1900, 2000, 2400 and 5000 ms through `ui_compare.py tree` (`check/type_subset.py` cuts it; two oracle runs agree on the subtree, the raw files differ in the avatar and in trace times). Fixes found: a slider repeat has `HitWindows.Empty`, so the graph, average hit error and unstable rate leave it out (ours counted it: average -0.28 ms early vs 0.07, UR 176.72 vs 176.17); `Color4.Transparent` is white with no alpha (the item container's cover box was black). Planted faults: `MINIMUM_HEIGHT` 0.02 to 0.03 fails, ignoring the windows rule fails. Not covered: the panel's own fade-in before 1900 ms (wall time in the oracle) |
| Results: statistics unranked mods | PROVEN | `results_slice::performance_statistic_is_dimmed_by_unranked_mods_only` (golden `results-flair/m` RX, `h` HD, two runs each); mod settings still assumed default |
| Results: hit error distribution graph | PROVEN | The `HitEventTimingDistributionGraph` subtree is inside the statistics compare above (`results_stats.rs`): 101 bars, their heights and result stacks, the axis, with the oracle's own events; the bar fill-in animation (`BAR_DURATION` 300 ms) finishes before the first stable snapshot (planted 300 to 250 passes), so its timing stays STRONG |
| Results: heatmap | PROVEN | `results/heatmap.rs`: an unhit point is not present (`GridPoint.IsPresent => Count > 0`, osu-ui `set_presence_override`); `results_slice.rs` `the_heatmap_and_the_chart_match_the_oracle` compares the present points with the oracle |
| Results: replay download button | PORTED | `NotAvailable` is oracle-compared (results dump); `LocallyAvailable` (tooltip "watch replay", green, icon -8, check mark 13, click = watch) follows `ReplayDownloadButton`/`DownloadButton` source, tested in `results_slice.rs` `the_replay_button_follows_the_local_replay`. Export is a hotkey in lazer, not ported |
| Results: pp chart | PORTED | `results/perf_chart.rs` (`PerfChart`): the chart is built with its spinner shown and `set_performance` is `computePerformance`'s continuation (spinner hides over 500 ms, content fades in over 200 ms); a score with no breakdown yet and `breakdown_pending` keeps the spinner. The app calculates the played score's chart on a worker thread (`results_comparisons::spawn_played_breakdown`, `ResultsRun::set_performance`) and the heatmap's circle size at once (`osu_pp::circle_size`). Values: the pp numbers are PROVEN (`pp_mods_golden.rs`, every attribute of the score and the perfect play); the chart's own tree is compared with the oracle only for its made-up play (0 pp, no rows, `ui-tree results`); no golden of a chart with real pp exists (the oracle's results target has no calculated play). A failed calculation leaves the spinner as lazer's does; a score with no calculation at all shows an empty chart (shortcut note in `data.rs`) |
| Results: retry and back buttons | PORTED | `lazer_flow.rs` |
| Results: expanded panel | PORTED | index `PanelState.cs` to `panel.rs`; `results/` |
| Results: fetch scores (online leaderboard) | OUT | `results/screen.rs:5`: "`FetchScores` / `FetchNextPage` are online leaderboard fetches" |

## Settings overlay

| Item | Status | Evidence |
|---|---|---|
| Settings overlay: layout and sidebar | PROVEN | `settings_slice.rs` (`ui/settings`); `settings_pixels.rs` (`settings-iso/1080`) |
| Setting: Hit lighting | PROVEN | `settings_effects.rs` (`hit-lighting-off.json`); osu-rs on purpose: off also leaves out classic skins' judgement particles (lazer keeps them), player's choice 2026-12-07 |
| Setting: Snaking in sliders | PROVEN | `settings_effects.rs` (`snaking-off.json`) |
| Setting: Snaking out sliders | PROVEN | `settings_effects.rs` (`snaking-off.json`) |
| Setting: Hit animations | PROVEN | `settings_effects.rs` (`hit-animations-off.json`) |
| Setting: Cursor trail | PROVEN | `settings_effects.rs` (`cursor-trail-off.json`) |
| Setting: Combo colour normalisation | PROVEN | `settings_effects.rs` (`combo-norm-80.json`) |
| Setting: Increase first object visibility | PROVEN | `settings_effects.rs` (`first-object-vis-off.json`) |
| Setting: Cursor ripples | PROVEN | `settings_effects.rs` `cursor_ripples_on_match_lazer` (`cursor-ripples/ripples-on.json`) |
| Setting: Always show key overlay | PORTED | `settings/sections.rs` |
| Setting: Always show gameplay leaderboard | PORTED | settings slice compares it against the oracle (`settings_slice.rs`) |
| Setting: Always show hold for menu button | PORTED | `settings/sections.rs` |
| Setting: Require holding key to pause gameplay | PORTED | `settings/sections.rs` |
| Setting: Show replay settings overlay | PORTED | `settings/sections.rs` |
| Setting: Show FPS | PORTED | `settings/sections.rs`; `diag.rs` |
| Setting: Score display mode | PORTED | `settings/sections.rs`; `lazer_hud.rs` |
| Setting: Fade playfield to red at low health | PORTED | `settings/sections.rs`; `lazer_field.rs` |
| Setting: Lighten playfield during breaks | PORTED | `settings/sections.rs`; `break_dim.rs` |
| Setting: Star fountains | PORTED | `settings/sections.rs`; `lazer_field.rs` |
| Setting: Always play first combo break sound | PORTED | `settings/sections.rs` |
| Setting: Beatmap colours, hitsounds, skins | PORTED | `settings/sections.rs` |
| Setting: Background dim | PORTED | `settings/sections.rs`; `lazer_menu.rs` |
| Setting: Background blur | PORTED | the blur it turns on is PROVEN; sigma matches lazer at 1366x768 and 1920x1080: `lazer_select.rs` `the_background_matches_lazers_blurred_background` against `ui/background-blur-{768,big}` |
| Setting: Background source | PORTED | `main_menu/background.rs`, `osu-app/src/menu_bg.rs` (`BackgroundScreenDefault`): skin or beatmap picture, 500 ms change delay, 800 ms fade; with storyboard = beatmap (storyboards out of scope); tests `menu_bg.rs` |
| Setting: Gameplay cursor size | PORTED | `settings/sections.rs` |
| Setting: Show gameplay cursor during touch input | OUT | touch input is not used by this client; user decision 2026-12-08 |
| Setting: Adjust gameplay cursor size automatically | PORTED | `settings/sections.rs` |
| Setting: Disable Windows key during gameplay | PORTED | `settings/sections.rs` |
| Setting: Disable clicks during gameplay | PORTED | `settings/sections.rs` |
| Setting: Disable mouse wheel volume adjust | PORTED | `settings.rs` (`mouse_disable_wheel`), `lazer_settings.rs`, rule in `app.rs` `window_event` (STRONG: `GameplayScrollWheelHandling.cs`: swallowed while the clock runs, Alt and a paused clock still adjust) |
| Setting: High precision mouse | PORTED | raw input in `crates/osu-app/src/app.rs` (`raw_input`); no oracle compare |
| Setting: Confine mouse cursor to window | PORTED | `settings/sections.rs` |
| Setting: Rotate cursor when dragging | PORTED | `settings/sections.rs` |
| Setting: Cursor sensitivity | PORTED | `settings/sections.rs` |
| Setting: Tablet area and aspect ratio | OUT | the tablet's own driver sets the area (lazer drives the tablet through OpenTabletDriver); shown greyed out; user decision 2026-12-08 |
| Setting: Hold-to-confirm activation time | PORTED | `settings/sections.rs` |
| Setting: Intro sequence | PORTED | `settings/sections.rs`; `lazer_menu.rs` |
| Setting: Menu cursor size | PORTED | `settings/sections.rs` |
| Setting: Mod select hotkey style | PORTED | `settings/sections.rs` |
| Setting: Automatically focus search box in mod select | PORTED | `settings/sections.rs` |
| Setting: Frame limiter | PORTED | `settings/sections.rs`; `app.rs` |
| Setting: Threading mode | OUT | kept different on purpose: drawing on its own thread is off by default (decision 2026-12-06), the setting is a label only; user decision 2026-12-08 |
| Setting: Render thread | PORTED | `settings/sections.rs` |
| Setting: Use hardware acceleration | PORTED | `settings/sections.rs` |
| Setting: Screen mode | PORTED | `settings/sections.rs` dropdown (Windowed, Borderless, Fullscreen) -> `SettingChange::WindowMode` -> `Settings.display` (`lazer_settings.rs` `apply_change` test) -> `sync_settings` calls `set_fullscreen` when it changes (`game.rs` `display_changed`, `fullscreen_on` mapping tests); exclusive fullscreen with no video mode falls back to borderless. Not opened in a window. Not ported: lazer's resolution / display dropdowns and `FullscreenCapability` note |
| Setting: Resolution and aspect ratio | PORTED | `settings/sections.rs` |
| Setting: Screen scaling | PROVEN | `screen_scaling.rs` (`ui-scaling/{mode}.json`) |
| Setting: UI scaling | PORTED | `osu-lazer/src/ui_scale.rs` (`ScalingContainer.CurrentScale`: `Scale = CurrentScale`, `Size = 1 / CurrentScale`, 500 ms OutQuart on a change; 0.8 to 1.6 default 1) applied by every screen host (`ui_scale::apply`/`refresh` in main menu, song select, loader, results, settings, toolbar, play) and the legacy HUD (`osu-app/src/legacy/hud.rs`); `osu-app/src/settings.rs` pushes `ui_scale` into it at start and `set_animated` on a change. Unit test `a_change_starts_where_the_scale_is_and_ends_on_the_value`; at 1 the trees equal the oracle's (`screen_scaling.rs`). STRONG (read in `ScalingContainer.cs`); no oracle frame at a scale other than 1 |
| Setting: Screenshot format | PORTED | `settings/sections.rs`; `lazer_settings.rs` |
| Setting: Show menu cursor in screenshots | PORTED | `screenshot.rs` follows the setting; known gap: the cursor over paused gameplay |
| Setting: Output device | PORTED | lists the active WASAPI outputs plus Default (lazer AudioDevicesSettings); an unplugged saved device stays listed; shortcut: the choice applies at the next start (lazer switches live), a missing or failing device falls back to Default |
| Setting: Exclusive audio mode | PORTED | `settings/sections.rs` |
| Setting: Use legacy audio mode | PORTED | `settings/sections.rs` |
| Setting: Hitsound stereo separation | PORTED | `settings/sections.rs`; `lazer_flow.rs` |
| Setting: Master, music, effect volumes | PORTED | `settings/sections.rs`; `lazer_volume.rs` |
| Setting: Audio offset | PORTED | `settings/sections.rs`; `lazer_db.rs` |
| Setting: Adjust beatmap offset automatically | PORTED | `settings/sections.rs`; `lazer_db.rs` |
| Setting: Interface voices | PORTED | `settings/sections.rs` |
| Setting: Menu tips | PORTED | `settings/sections.rs`; `main_menu/tips.rs` |
| Setting: Seasonal backgrounds | PORTED | `settings/sections.rs` |
| Setting: Song Select: show converted beatmaps | PORTED | setting saved, `AllowConvertedBeatmaps` in the criteria, `AllowGameplayWithRuleset` ported (`query_tests.rs` `converted_beatmaps_setting_changes_nothing_for_osu`, source read); nothing converts into osu!, so no list changes and the switch stays greyed out like the oracle's panel |
| Setting: Song Select: random selection algorithm | PORTED | `settings/sections.rs` |
| Setting: Prefer metadata in original language | PORTED | `settings/sections.rs` |
| Setting: Prefer 24-hour time | PORTED | default = `!ShortTimePattern.Contains("tt")` of the system culture (`OsuConfigManager.InitialiseDefaults`): `osu-app/src/settings.rs` `system_prefers_24_hour` reads the OS short time pattern (`GetLocaleInfoEx`, `LOCALE_SSHORTTIME`), `osu-lazer/src/settings/model.rs` `prefers_24_hour_for_pattern`; the settings panel's revert arrow goes back to it; a saved choice wins. Toolbar clock follows via `Toolbar::set_prefer_24_hour` (`DigitalClockDisplay.Use24HourDisplay`). Test `prefer_24_hour_default_follows_the_system_pattern_and_a_saved_choice_wins` (en-US `h:mm tt` = 12 h, `HH:mm` = 24 h). Non-Windows: 24 h (shortcut) |
| Setting: Playfield border style | PORTED | `settings/sections.rs` |
| Setting: Maintenance (delete and restore beatmaps, skins, scores) | PORTED | `settings/sections.rs` (labels; no index entry, weaker) |
| Setting: Installation, language, quick actions | PORTED | `settings/sections.rs` (index `InstallationSettings.cs`, `LanguageSettings.cs`) |
| Setting: Keyboard bindings | PORTED | `settings/keys.rs`: lazer's offline rows listed; the two hit keys rebind, clear, revert, with the conflict popover; shortcut: the other rows are read-only (user decision 2026-12-08) |
| Setting: Online beatmap downloads | OUT | online |
| Setting: Storyboard and video playback | OUT | out of scope |
| Setting: Debug section | OUT | developer tool |
| Setting: Run setup wizard | OUT | first-run setup wizard (out of scope) |

## Notifications, dialogs and overlays

| Item | Status | Evidence |
|---|---|---|
| Notification toast (screenshot saved) | PROVEN | `notification_toast.rs` (`notification-toast`) |
| Notification toast: sliding and shadow | PROVEN | `notification_toast.rs` |
| Notification panel (Ctrl+N) | PROVEN | `notification_panel.rs` (`notification-panel`): tree of the open panel with 2 simple notifications and a progress one matches at 11 snapshots (spinner contents left out); pixels under 0.4 %. Wired in osu-app (`updater::panel_input`, `osu-app/tests/it/notification_panel.rs`, 6 tests): Ctrl+N and the toolbar button toggle it, Escape and a press outside (closes on release, as `OsuFocusedOverlayContainer`) close it and are used up, the wheel over it scrolls 80 per notch and never reaches the screen, a running play refuses and hides it (`Player` disables overlay activation). Toolbar unread badge not drawn (toolbar has none yet); wheel scroll only (shortcut) |
| Progress notification (logs export) | PROVEN | `notification_panel.rs`: active progress notification (bar at 40 %, light, spinner, close cross) in the Running Tasks section; the spinner's beat-synced rotation and triangles are not ported |
| Dialog (confirm, buttons) | PORTED | `dialog.rs`, `dialog_slice.rs` (no golden) |
| Volume overlay | PORTED | `volume.rs`, `volume_overlay.rs` (no golden) |
| Tooltip | PORTED | `tooltip.rs` (no golden) |
| Scroll and drag | PORTED | `scroll_drag.rs` (no golden) |
| Hover sounds | PORTED | `hover.rs` |
| Screen scaling of overlays | PROVEN | `screen_scaling.rs` (`ui-scaling`) |
| Toolbar | PROVEN | `toolbar_slice.rs` (`ui/toolbar/toolbar.json`) |
| Text box (search box editing) | PROVEN | `song_select_search_keys.rs` (`text-box-keys`) |

## Sound

| Item | Status | Evidence |
|---|---|---|
| Hitsounds (sample choice and edges) | PROVEN | `hitsounds.rs` (`snd_edges.NM.samples.json`, `snd_files.NM.samples.json`) |
| Hit judging and score | PROVEN | `golden_judge.rs` (`*.judge.json`), `replay_passes.rs` (`*.NM.autoplay.json`) |
| Health processor | PROVEN | `osu-judge/tests/it/score_health.rs`; `hud_score_health.rs` |
| Skin sounds (skin lookup) | PORTED | `argon/samples.rs` `sample_name_for`: each `HitSampleInfo.LookupNames` entry is checked against the skin's sample files in lazer's order, falling through (tests `argon_lookup_falls_through_missing_banked_names_to_matching_resource`, `legacy_skin_sample_list_checks_each_lookup_name_in_order`); playback lookup is osu-skin's skin stack |
| Beatmap skins | PROVEN | `map_skin_compare.rs` (`mapskin`) |
| Menu music and beat sync | PORTED | `main_menu/beat.rs`, `track_audio.rs` |
| Break and fail audio | PORTED | `osu-audio/src/fail.rs` |

## Out of scope (big ones only)

| Item | Status | Evidence |
|---|---|---|
| Online login, rankings, chat, spectating, multiplayer, playlists, news, wiki | OUT | `Screens/OnlinePlay`, online overlays |
| Editor, skin editor, storyboards, video, other rulesets | OUT | out of scope per `docs/LAZER-PORT.md` |
| First-run setup wizard | OUT | out of scope per `docs/LAZER-PORT.md` |
