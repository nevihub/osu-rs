# Plan for the PARTIAL port checklist rows

Audited all 44 PARTIAL rows at osu-rs `56875b39fde9e7437528fac69dd4403247240014` after a fast-forward from origin. The pinned lazer checkout `reference/upstream/osu` (lazer `05a723265bb4625647c734f6b7c73ef060207d6c`) is missing. Lazer pointers come from Rust annotations, checklist notes and oracle source. LEAD marks details to verify against the pinned source. Existing oracle coverage below means a test or capture is referenced in the checkout. The laptop has only a few golden files, and comparisons were not run.

Ranked by how often players encounter the gap, how much it affects play, and the effort to close it. Estimates cover the implementation and focused verification. S is under an hour, M is a few hours, and L is longer. Rows that share a fix cross-reference it. Existing implementations with stale checklist notes are estimates for the remaining verification. File paths below are relative to `crates/` unless otherwise stated.

1. **Click-to-resume cursor (pause)** · **M**\
   `OsuResumeOverlay.cs`, `OsuResumeOverlay.OsuClickToResumeCursor`, accepts both osu! actions while the pointer is on the target. Rust accepts mouse clicks only.\
   Change `osu-app/src/app.rs`, `osu-app/src/lazer_play.rs` and `osu-lazer/src/resume.rs` to route both bound hit keys and consume the confirming press.\
   Add a Player oracle script for each key and mouse button, inside and outside the target, checking resume and the absence of a hit through the overlay.
2. **Mod: Sudden Death** · **S**\
   `OsuModSuddenDeath.cs`, `OsuModSuddenDeath.FailOnSliderTail`, changes failure on a missed tail. Rust exposes a setting definition and CLI path, but drops the value on the trip from mod select to play.\
   Carry it through the selection conversion in `osu-app/src/lazer_mods.rs`, `osu-menu/src/options.rs` and `osu-app/src/mod_extras.rs`.\
   `golden_judge.rs` checks SD and SDT judgements and `would_fail`. Exercise the UI toggle through the same fixture and check both states.
3. **Setting: Always show gameplay leaderboard** · **S**\
   `DrawableGameplayLeaderboard.cs`, `DrawableGameplayLeaderboard.updateState`, combines the config value with `ShowLeaderboard` and `AlwaysShown`. Rust treats the config as on and omits the inactive settings control.\
   Persist it in `osu-app/src/settings.rs`, bind it in `osu-app/src/lazer_settings.rs` and pass it from `osu-app/src/lazer_hud.rs` to `osu-lazer/src/hud/leaderboard.rs`. Shared with rank 19.\
   Extend the settings-effect oracle to compare flow alpha with the setting toggled, including any forced-visible state.
4. **Collections filter** · **M**\
   `CollectionDropdown.cs`, `CollectionDropdown.collectionsChanged`, restores the selected collection by ID from `OsuSetting.SongSelectCollectionFilter` and falls back to All beatmaps. Rust remembers the name within a session.\
   Change `osu-library/src/lazer_data.rs`, `osu-lazer/src/song_select/filter_control.rs` and `osu-app/src/lazer_select.rs` plus app settings to store and restore a stable collection ID.\
   `song_select_collections.rs` checks filtering locally. Extend the oracle `--collections` scenario to reopen with saved settings and compare a renamed and a removed selection.
5. **No-results placeholder** · **S**\
   `NoResultsPlaceholder.cs`, `NoResultsPlaceholder.updateText`, makes suggestions actionable. Rust draws plain text for clearing criteria, removing a filter, enabling converts and searching online.\
   Add offline reset/filter actions in `osu-lazer/src/song_select/placeholder.rs` and `osu-lazer/src/song_select/screen.rs`. Convert enabling depends on rank 38, and online search is outside scope.\
   Extend the song-select search oracle with a no-match case and click the applicable suggestion. Compare the resulting criteria and recovered cards.
6. **Setting: Show menu cursor in screenshots** · **S**\
   `ScreenshotManager.cs`, `ScreenshotManager.TakeScreenshotAsync`, follows `ScreenshotCaptureMenuCursor`. Rust always hides the menu cursor when it queues a capture.\
   Wire `osu-app/src/screenshot.rs`, `osu-app/src/settings.rs` and `osu-app/src/lazer_settings.rs` to preserve the menu cursor when enabled.\
   The toast oracle covers notification rendering. Add paired screenshot captures at a fixed pointer position and assert the cursor pixels with the setting on and off.
7. **Preview music after selection rests** · **M**\
   LEAD: `SongSelect.cs` selection handling and `MusicController.cs` are the timing investigation points. `WorkingBeatmap.PrepareTrackForPreview` is documented locally. The lazer delay is unknown. Rust both presentations share a guessed 150 ms debounce.\
   Measure first, then change `osu-app/src/menu_screen.rs` in the preview selection/worker path if the timing differs. Preserve cancellation and same-audio reuse.\
   Add an oracle trace for rapid set changes, a same-audio difficulty change and a different-audio difficulty change. Compare track IDs and switch times on the stepped clock.
8. **Loader: settings pane (offset, volume)** · **S**\
   `PlayerLoader.cs` settings pane and `LinkFlowContainer.AddLink` compile a clickable “adjust the global offset” link. Rust lays out those words with no action. Verify the owning settings class on upstream.\
   Change `osu-lazer/src/player_loader/settings.rs` and `osu-app/src/lazer_flow.rs` to route the link to the existing global offset settings.\
   Extend the player-loader scroll/tree oracle with a click asserting the offset settings open, and check that the rest of the offset and volume controls still work.
9. **Preset column** · **M**\
   `ModPresetColumn.cs`, `ModPresetPanel.cs` (`FilterTerms`), `EditPresetPopover.cs` and `ModPresetTooltip.cs` provide filtering, edit and tooltip behavior. Rust supports creation and local deletion, but lacks those actions and keeps imported presets read-only.\
   Change `osu-lazer/src/mod_select/preset_column.rs` and `osu-lazer/src/mod_select/overlay.rs`, with local edit persistence in `osu-app/src/mod_presets.rs`.\
   `mod_select_presets.rs` covers host interactions. Seed presets in the mod-select oracle and compare search, hover, and edits to a locally writable preset.
10. **Setting: Output device** · **L**\
    LEAD: Audio settings `DeviceDropdown` and framework `AudioManager` bind the output choice and switch devices. Rust selects the default endpoint and now omits the inactive control.\
    Change `osu-app/src/lazer_settings.rs`, `osu-app/src/session.rs` and `osu-audio/src/backend.rs` plus `wasapi.rs` to enumerate stable IDs and reopen the selected endpoint.\
    The headless settings oracle cannot exercise device switching. Compare names, fallback and active endpoint on a two-device desktop, and use a fake backend for hot-unplug.
11. **Setting: Background source** · **M**\
    `OsuConfigManager.cs`, `OsuSetting.BackgroundSource`, and `BackgroundScreenDefault.cs`, `BackgroundScreenDefault`, select the skin or beatmap picture. Verify the skin lookup there. Rust stores the choice, but the host still selects its existing pictures independently.\
    Wire the setting through `osu-app/src/menu_screen.rs` and `osu-app/src/lazer_select.rs`. Storyboard rendering is outside the port scope.\
    Capture a test skin with a distinctive picture and a map with a different one. Compare the chosen source and transition on song changes.
12. **Pause overlay: resume countdown** · **M**\
    `ResumeOverlay.cs`, `ResumeOverlay.PopIn/PopOut`, and `OsuResumeOverlay.cs`, `OsuClickToResumeCursor`, are the behaviors named by the row. Rust scales only part of the target and keeps the gameplay cursor visible. A separate timed countdown is unverified.\
    Change `osu-lazer/src/resume.rs` and `osu-lazer/src/playfield/cursor.rs`, with visibility state from `osu-app/src/lazer_play.rs`. Share the fixture from rank 1.\
    Capture Continue through confirmation and cancellation. Compare target ring/dot scale, live cursor visibility and the times gameplay remains paused.
13. **Playfield: flashlight** · **L**\
    `OsuModFlashlight.cs`, `OsuFlashlight.OnMouseMove`, advances on every event using gameplay frame elapsed time. Lazer also rewinds size transforms with the clock. Live Rust coalesces moves and snaps the size on rewind.\
    Feed ordered positions from the input path in `osu-app/src/app.rs` and `osu-app/src/lazer_field.rs`, and preserve the size timeline in `osu-lazer/src/playfield/flashlight.rs`.\
    The Player probe already logs flashlight position, size and dim. Extend it to compare two distinct moves in one frame and rewind across a combo or break resize.
14. **Performance feed** · **L**\
    `PerformancePointsCounter.cs`, `PerformancePointsCounter`, uses timed attributes and `OsuPerformanceCalculator.cs`, `OsuPerformanceCalculator`. Rust already has live pp, but feeds a slider at its head, can reuse one score state for several objects, and restarts attributes from object zero on practice seek.\
    Change `osu-app/src/lazer_hud.rs` and the `osu-judge/src/judge.rs` event handoff. Retain the feed contract in `osu-lazer/src/hud/feed.rs`.\
    `pp_state_golden.rs` checks calculator prefixes. Add a replay oracle comparing per-object pp around a slider head, tick and tail. Check practice seeks separately against the intended object index.
15. **Main menu: kiai fountains** · **S**\
    `KiaiMenuFountains.cs`, `KiaiMenuFountains.Shoot`, gates sample starts on host activity. `osu-app/src/menu_screen.rs` already gates shoot/loop starts and lets existing loop updates and stops through.\
    Compare inactive launch and focus loss during a loop before deciding whether `osu-app/src/menu_screen.rs` or the stale note in `osu-lazer/src/main_menu/screen.rs` needs changing.\
    Extend the existing main-menu oracle/audio tap across kiai with focus changes. Check that visuals continue and no new shoot or loop starts while inactive.
16. **HUD fade-in** · **S**\
    `HUDOverlay.cs`, `HUDOverlay.LoadComplete`, fades its entry targets over 300 ms OutQuint. `osu-lazer/src/hud/overlay.rs` now implements the fade, and `osu-app/src/frame.rs` and `osu-app/src/lazer_hud.rs` feed elapsed time.\
    Check those host paths on normal entry, retry and replay before changing them. The checklist's “taken as done” note predates this wiring.\
    `hud_fades_its_targets_over_300_ms` checks local alpha. Compare the same nodes in early Player oracle frames, including the initial frame.
17. **Setting: Screen mode** · **M**\
    Framework `SDL3Window.cs`, `SDL3Window.setupWindowing`, reacts to `FrameworkSetting.WindowMode` and minimizes/restores exclusive fullscreen on focus changes. Rust already applies three modes and handles focus. The exact monitor/mode choice across transitions is unverified.\
    Compare `osu-app/src/game.rs` (`fullscreen_on`, `FocusGuard`, live settings) with the pinned framework before deciding on changes.\
    `settings_slice.rs` covers the panel and game unit tests cover focus. Add a desktop comparison for switching from each mode, Alt+Tab and monitor/size restoration.
18. **Setting: UI scaling** · **S**\
    `ScalingContainer.cs`, `ScalingContainer.CurrentScale`, animates the setting over 500 ms OutQuart with reciprocal layout size. Rust already implements this and applies it across screen hosts. The label-only note is stale.\
    Check `osu-lazer/src/ui_scale.rs`, `osu-app/src/lazer_settings.rs` and shared screen scaling for any mid-animation bounds or input discrepancy.\
    Existing settings comparisons cover layout. Capture a 1.0 to 1.2 setting change and compare mid-transition transforms, bounds and hit positions.
19. **Gameplay leaderboard** · **M**\
    `DrawableGameplayLeaderboard.cs`, `updateState`, and `DrawableGameplayLeaderboardScore.cs` animate visibility and later row/position changes. Rust renders one tracked row in its settled state.\
    Use rank 3 for the visibility fix in `osu-lazer/src/hud/leaderboard.rs`. Compare the tracked row offline and scope future rows to supported local/replay data.\
    Extend the Player HUD oracle past the settled default to compare the 100 ms visibility fade and tracked row updates. Online cohorts remain outside scope.
20. **Main menu: online buttons (multiplayer, daily challenge)** · **S**\
    `ButtonSystem.cs`, `ButtonSystem`, leaves Daily Challenge hidden without a room and sends online-only actions to login when appropriate. Rust displays the grey daily button.\
    Hide that button for the no-room state in `osu-lazer/src/main_menu/button_system.rs`. Login and multiplayer remain outside scope.\
    Extend `main_menu_slice.rs` around the offline Play submenu. Compare visible labels, focus targets and positions with the guest oracle.
21. **Results: replay download button** · **S**\
    `ReplayDownloadButton.cs`, `ReplayDownloadButton`, uses `DownloadState.LocallyAvailable` to show a check and shift the icon 8 px. Rust can already launch a local replay, but lacks those visuals.\
    Change `osu-lazer/src/results/buttons.rs` and `osu-lazer/src/results/screen.rs`. Online download remains outside scope.\
    Extend the results oracle to compare absent and local replay button states and the local replay click. The existing results capture establishes the baseline.
22. **Setting: Prefer 24-hour time** · **S**\
    `OsuConfigManager.cs`, `OsuSetting.Prefer24HourTime` default registration, follows system culture. Rust persists and uses the setting but always defaults to true.\
    Change fresh defaults in `osu-app/src/settings.rs` and the settings model in `osu-lazer/src/settings/model.rs`, preserving saved choices.\
    Compare fresh and saved defaults and a fixed afternoon toolbar timestamp under 12- and 24-hour OS formats.

23. **Skin sounds (skin lookup)** · **M**\
    `SkinnableSound.cs` and `PoolableSkinnableSample.cs` resolve sample candidates against the skin chain. The Rust Argon drawable tree assumes the first candidate exists, with a spinner-name special case. The app already resolves playback separately.\
    Change `osu-lazer/src/argon/samples.rs` and pass real resolution from `osu-app/src/sounds/plan.rs` so the reported sample agrees with playback.\
    `golden_samples.rs` checks candidate lists and app skin sound tests cover playback. Add a tree/audio comparison where the first candidate is absent and a fallback is present.
24. **Playfield: fountain sounds** · **M**\
    `StarFountainSounds.cs`, `StarFountainSounds`, uses `SkinnableSound` for the shoot and loop. Rust looks up bundled samples, including Argon variants, without asking the active folder skin.\
    Change `osu-app/src/fountain_audio.rs` to use the existing skin sample lookup and refresh resolution when the skin changes.\
    The star fountain fixture covers visuals/events. Compare a skin with one override and one fallback, logging resolved names, loop fade and stop in the oracle audio tap.
25. **Gameplay keys (hit keys)** · **M**\
    `OsuRuleset.cs`, `OsuRuleset.GetDefaultKeyBindings` (LEAD for the exact method), and `KeyBindingPanel.cs` expose multiple inputs for the two osu! actions. Rust's configuration can edit only one key per action, with mouse input handled separately.\
    Change `osu-lazer/src/settings/keys.rs`, `osu-app/src/settings.rs` and `osu-app/src/input.rs` to support additional bindings and retain existing user mappings.\
    Compare a secondary binding and simultaneous inputs for one action with lazer's input trace. Check press/release, rebind and per-action revert.
26. **Setting: Keyboard bindings** · **L**\
    `KeyBindingPanel.cs`, `KeyBindingPanel.Show`, and `KeyBindingRow.cs`, `KeyBindingRow`, expose grouped action bindings, scrolling and Reset all. Rust lists only the two osu! hit actions and can revert one row at a time.\
    Extend `osu-lazer/src/settings/keys.rs`, `osu-app/src/keys.rs` and `osu-app/src/settings.rs` to persist and route global actions as well as the osu! actions from rank 25.\
    Add a key-panel oracle script comparing section order, binding capture, one-row revert and Reset all, then invoke a rebound global action.
27. **Carousel: grouping** · **M**\
    `BeatmapCarouselFilterGrouping.cs`, `BeatmapCarouselFilterGrouping.Run`, orders equal-priority groups by the localized title with the active culture. Rust uses case-insensitive ordinal order.\
    Change `osu-lazer/src/song_select/grouping.rs`, `compare_defs`, using the same locale semantics for the tie-break.\
    Extend the song-select logic oracle with equal-priority groups containing accents and mixed case. Compare group order under two cultures.
28. **Add preset popover** · **M**\
    `AddPresetPopover.cs`, `AddPresetPopover`, and `LabelledTextBox.cs` use the text flow as the label cell and a press-scaling create button. Rust uses a wrapping container and a flash-only create button.\
    Change `osu-lazer/src/mod_select/add_preset.rs` using the existing textbox and animated-button pieces where possible.\
    `mod_select_presets.rs` covers creation, validation and dismissal locally. Reuse rank 9's preset fixture to compare opened layout and pointer-down animation.
29. **Break: lighten playfield** · **S**\
    `UserDimContainer.cs`, `UserDimContainer.DimLevel/UpdateVisuals`, subtracts 0.3 during breaks, clamps at zero and eases over 800 ms. Rust already models that. The checklist's 100% empirical fit concerns the stable intro, a different path.\
    Verify default and intermediate dim values in `osu-app/src/break_dim.rs` and `osu-app/src/frame.rs` before changing the port.\
    The existing local tests cover clamp/fade and Player probes cover break times. Compare background colour at 20%, 50% and 100% into and out of a break.
30. **Intro: ruleset icons** · **S**\
    `IntroTriangles.cs`, `IntroTriangles.TrianglesIntroSequence`, builds the installed ruleset icons. The Rust menu already passes the four standard icons. The current intro oracle only supplies osu!.\
    Keep the current path in `osu-app/src/lazer_menu.rs` and `osu-lazer/src/main_menu/intro.rs` pending a four-icon comparison.\
    Extend `intro_slice.rs` and `intro_pixels.rs` with an oracle registering the four rulesets. Compare glyphs, order and timeline.
31. **Cursor rotation** · **M**\
    `LegacyCursor.cs`, `LegacyCursor.LoadComplete`, spins `ExpandTarget` with a looping transform that resets to zero each turn. Rust computes the same angle per frame because its loop drops the instant reset.\
    Fix loop handling in `osu-ui/src/tree.rs` if the oracle exposes a difference, then use the sequence in `osu-lazer/src/playfield/cursor.rs`.\
    Compare the cursor angle on both sides of two loop boundaries and after the relevant hide/re-show transition. Existing angle logic alone cannot check transform lifecycle.
32. **Mod: Cinema** · **S**\
    `ModCinema.cs`, `ModCinema.ApplyToDrawableRuleset/ApplyToHUD/ApplyToPlayer`, hides the gameplay layers and requests an undimmed background. Rust already draws just the picture. The open gap is normal-frame comparison.\
    Exercise the live path in `osu-app/src/frame.rs`. Its outgoing Cinema unit test already checks that the built player stays hidden.\
    `golden_judge.rs` checks score/judging and `mods-proof/ui-cn/linear.json` captures alpha. Add a background-only pixel comparison and assert no gameplay or HUD primitives.
33. **Results: heatmap** · **M**\
    `AccuracyHeatmap.cs`, `AccuracyHeatmap.GridPoint.IsPresent` and `HitPoint.Update/MissPoint.Update`, exclude empty points and update point appearance per frame. Rust uses zero alpha for empty nodes and initializes appearance during construction.\
    Check whether `osu-ui/src/node.rs` already gives equivalent absence at zero alpha, then update `osu-lazer/src/results/heatmap.rs` only for the observable lifecycle difference.\
    `results_slice.rs` checks relative hit positions and the hit-event results tree. Add a first-update comparison for occupied and empty bins, including presence, alpha and colour.
34. **Legacy progress pie** · **S**\
    `LegacySongProgress.cs`, `LegacySongProgress.UpdateProgress`, draws the legacy pie. Rust has the pie in both paths. The cited extra strip is the practice loop display.\
    Verify `osu-lazer/src/hud/legacy/progress.rs` and `osu-app/src/legacy/hud.rs` for normal-play parity. Keep the requested practice loop affordance.\
    `hud_pixels.rs` already compares legacy progress. If the lead-in is missing from that coverage, compare the pie before the first hit, mid-map and at completion.
35. **Details: beatmap metadata (genre, language)** · **M**\
    `BeatmapMetadataWedge.cs` and `BeatmapMetadataWedge.MetadataDisplay.cs`, `MetadataDisplay`, show loading until lookup resolves. Rust immediately shows “-”, the same eventual result for the offline fixture.\
    Change `osu-lazer/src/song_select/details_metadata.rs` for pending and settled states if the offline spinner is visible, and clear stale pending state when selection changes.\
    `song-select-details` covers offline settled state. Capture the first frames on entry and reselection and compare spinner lifetime and final labels.
36. **Results: pp chart** · **M**\
    `PerformanceBreakdownChart.cs`, `PerformanceBreakdownChart.load/setPerformance`, fetches difficulty and computes performance in the background with a spinner. Rust receives precomputed values and never runs that pending animation.\
    Change `osu-app/src/lazer_flow.rs` and `osu-lazer/src/results/perf_chart.rs` to deliver pending/ready chart data for the currently selected score.\
    Results oracle covers the empty chart and `perf` covers the numbers. Capture a real-score pending-to-ready sequence and compare spinner, rows and totals after switching scores.
37. **Details: leaderboard scope dropdown** · **S** for offline parity\
    `BeatmapDetailsArea.cs`, `BeatmapDetailsArea.Header.load`, offers the scopes. `LeaderboardManager.cs`, `LeaderboardManager`, supplies scope-specific data. Rust lists online scopes but serves Local only.\
    Compare guest selection behavior before changing `osu-lazer/src/song_select/details.rs`; keep the scope and empty-state feedback consistent with supported data. Online fetching is outside scope.\
    Existing song-select score tests cover Local. Script the guest scope dropdown to compare enabled options, selected scope and empty-state text.
38. **Setting: Song Select: show converted beatmaps** · **L** for general parity\
    `FilterControl.cs`, `FilterControl.CreateCriteria`, sets `AllowConvertedBeatmaps` for `BeatmapCarouselFilterMatching.CheckCriteriaMatch` (see `BeatmapCarouselFilterMatching.cs`). Rust has no field, and the standard-only library has no eligible converted entries.\
    If eligible maps enter supported scope, change `osu-library/src/lazer_data.rs`, `osu-lazer/src/song_select/criteria.rs`, `filter_control.rs` and `filter.rs`. Otherwise leave the inactive control omitted.\
    Compare the filtered difficulty IDs with the flag on/off using native, convertible and non-convertible inputs. Include the standard-only no-effect case.
39. **Setting: Show gameplay cursor during touch input** · **L**, shares touch input with rank 40\
    LEAD: `OsuCursorContainer.cs`, `OsuCursorContainer`, and the gameplay input setting bind cursor presence to active touch and the user's preference. Rust has no touch-active signal.\
    Change `osu-app/src/input.rs`, `osu-app/src/lazer_settings.rs` and `osu-lazer/src/playfield/cursor.rs` once the host reports touch separately from mouse.\
    Inject a touch press/release and mouse transition in the oracle Player and compare cursor presence with the setting both ways.
40. **Mod: Touch Device** · **L**, shares touch input with rank 39\
    `OsuModTouchDevice.cs`, `OsuModTouchDevice`, already has its calculator effect in Rust. LEAD: verify the `DrawableOsuRuleset.cs` touch input path and when a touch play selects or records TD. Rust currently has no equivalent touch gameplay path.\
    Change `osu-app/src/game.rs`, `osu-app/src/input.rs` and the play/score mod handoff once the exact input and scoring contract is verified.\
    `pp_mods_golden.rs` covers calculator parity. Compare touch contacts, generated osu! actions, score mod flags and judgements in a real or synthetic touch replay.
41. **Setting: Tablet area and aspect ratio** · **L**\
    LEAD: framework tablet handling and lazer's `TabletSettings` bind active area and aspect ratio to a detected tablet. Rust only observes OS pointer reports from drivers; the latest panel omits unsupported tablet controls.\
    Change `osu-lazer/src/settings/sections.rs` and add an input settings backend at `osu-app/src/input.rs` before presenting functioning tablet-area controls. `tablet_view.rs` is diagnostics.\
    Use a known device and mapping. Compare corner mapping, aspect-lock behavior and hotplug state against lazer, with a fake device for reproducible settings tests.
42. **Setting: Threading mode** · **L** for execution parity\
    Framework `FrameworkConfigManager.cs`, `FrameworkSetting.ExecutionMode`, selects single- or multithreaded framework execution (verify the scheduler class upstream). Rust has a separate render-thread feature, off by default, and no equivalent execution-mode control.\
    Scope any change to `osu-app/src/game.rs`, `render_thread.rs` and `lazer_settings.rs` after checking which framework responsibilities the modes change.\
    The settings oracle shows the control only. Compare input/update/draw ordering and timing in each mode, alongside Rust's existing threaded renderer tests.
43. **Spinner: legacy blinking bar** · **L**\
    `LegacyOldStyleSpinner.cs`, `LegacyOldStyleSpinner.getMetreHeight`, draws from framework `RNG.NextBool`. Rust ports the formula but reaches a different position in the shared RNG stream at spinner entry.\
    Trace the prior draws feeding `osu-lazer/src/legacy/spinner.rs` and `osu-lazer/src/rng.rs` before changing their ordering.\
    Re-enable the ignored `legacy_old_style_spinner_matches_lazer` in `legacy_pixels.rs` once the blink sequence matches all 16 existing `oldspin` snapshots.
44. **Mod: Random** · **M**\
    `OsuModRandom.cs`, `OsuModRandom.ApplyToBeatmap`, transforms seeded slider geometry. The reported Rust difference is approximately 1e-7 pp with Hard Rock, traced in the checklist to slider paths. Confirm the exact geometry mismatch before changing it.\
    Start with `osu-core/src/generate.rs` and the rating path through `osu-pp/src/diff/mod.rs`.\
    `pp_mods_golden.rs` checks the general mod matrix. Compare matched seeds for RD, HR+RD and RD+HR, with path points and difficulty followed by pp.
