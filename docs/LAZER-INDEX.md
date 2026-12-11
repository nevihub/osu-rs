# Lazer index

Where each lazer and osu-framework file was ported to. Made by `tools/readme/lazer_index.py` from the `// lazer:` marks in the code; don't edit by hand.

3456 marks, 2965 matched to 677 upstream files. The other 491 describe behaviour without naming a class.

## osu-framework/osu.Framework

| Lazer file | Ported to |
|---|---|
| `Game.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2186)<br>[osu-app/src/app/input_state.rs](../crates/osu-app/src/app/input_state.rs#L8)<br>[osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L18)<br>[osu-app/src/changelog.rs](../crates/osu-app/src/changelog.rs#L9)<br>[osu-app/src/fountain_audio.rs](../crates/osu-app/src/fountain_audio.rs#L4)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L9)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L11)<br>[osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L246) (`Rulesets`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L8)<br>[osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L262)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L7)<br>[osu-app/src/lazer_replay.rs](../crates/osu-app/src/lazer_replay.rs#L8)<br>[osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L143)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L334)<br>[osu-app/src/lazer_volume.rs](../crates/osu-app/src/lazer_volume.rs#L3)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L327)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L124)<br>[osu-app/src/legacy_flashlight.rs](../crates/osu-app/src/legacy_flashlight.rs#L4)<br>[osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L3)<br>[osu-app/src/menu_bg.rs](../crates/osu-app/src/menu_bg.rs#L3)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L2321) (`FadeTo`)<br>[osu-app/src/mod_presets.rs](../crates/osu-app/src/mod_presets.rs#L4)<br>[osu-app/src/overlay.rs](../crates/osu-app/src/overlay.rs#L354)<br>[osu-app/src/own_collections.rs](../crates/osu-app/src/own_collections.rs#L10)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L367) (`Rulesets`)<br>[osu-app/src/scaling.rs](../crates/osu-app/src/scaling.rs#L15)<br>[osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L204)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L1698)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L245)<br>[osu-app/src/stable.rs](../crates/osu-app/src/stable.rs#L127)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L4)<br>[osu-app/tests/it/settings_oracle_fps.rs](../crates/osu-app/tests/it/settings_oracle_fps.rs#L8)<br>[osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L4)<br>[osu-audio/src/filter.rs](../crates/osu-audio/src/filter.rs#L4)<br>[osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L132)<br>[osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L4)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L3) (`Rulesets`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L3)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L3) (`Rulesets`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L10)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L3)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L4)<br>[osu-core/src/stacking.rs](../crates/osu-core/src/stacking.rs#L3) (`Rulesets`)<br>[osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L3)<br>[osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L5)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L3)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L3)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L3)<br>[osu-lazer/src/actions.rs](../crates/osu-lazer/src/actions.rs#L3)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L3) (`Rulesets`)<br>[osu-lazer/src/argon/colour.rs](../crates/osu-lazer/src/argon/colour.rs#L28)<br>[osu-lazer/src/argon/main_circle_piece.rs](../crates/osu-lazer/src/argon/main_circle_piece.rs#L1) (`Rulesets`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L58) (`Rulesets`)<br>[osu-lazer/src/argon/samples.rs](../crates/osu-lazer/src/argon/samples.rs#L3)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L4)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L13) (`Rulesets`)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L3) (`Rulesets`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L4) (`Rulesets`)<br>[osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L5)<br>[osu-lazer/src/break_tracker.rs](../crates/osu-lazer/src/break_tracker.rs#L9) (`Rulesets`)<br>[osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L3)<br>[osu-lazer/src/changelog.rs](../crates/osu-lazer/src/changelog.rs#L3)<br>[osu-lazer/src/collections_slice.rs](../crates/osu-lazer/src/collections_slice.rs#L5)<br>[osu-lazer/src/colour.rs](../crates/osu-lazer/src/colour.rs#L3)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L5)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L3)<br>[osu-lazer/src/dialog_slice.rs](../crates/osu-lazer/src/dialog_slice.rs#L4)<br>[osu-lazer/src/drawer.rs](../crates/osu-lazer/src/drawer.rs#L5)<br>[osu-lazer/src/fps_counter.rs](../crates/osu-lazer/src/fps_counter.rs#L3)<br>[osu-lazer/src/hit_object_order.rs](../crates/osu-lazer/src/hit_object_order.rs#L3)<br>[osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L4)<br>[osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L4)<br>[osu-lazer/src/hud/counter_text.rs](../crates/osu-lazer/src/hud/counter_text.rs#L3)<br>[osu-lazer/src/hud/counters.rs](../crates/osu-lazer/src/hud/counters.rs#L3)<br>[osu-lazer/src/hud/default_progress.rs](../crates/osu-lazer/src/hud/default_progress.rs#L3)<br>[osu-lazer/src/hud/failing.rs](../crates/osu-lazer/src/hud/failing.rs#L3)<br>[osu-lazer/src/hud/feed.rs](../crates/osu-lazer/src/hud/feed.rs#L37)<br>[osu-lazer/src/hud/fonts.rs](../crates/osu-lazer/src/hud/fonts.rs#L6)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L3)<br>[osu-lazer/src/hud/hit_error.rs](../crates/osu-lazer/src/hud/hit_error.rs#L3)<br>[osu-lazer/src/hud/hold.rs](../crates/osu-lazer/src/hud/hold.rs#L3)<br>[osu-lazer/src/hud/keys.rs](../crates/osu-lazer/src/hud/keys.rs#L3)<br>[osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L3)<br>[osu-lazer/src/hud/legacy/counters.rs](../crates/osu-lazer/src/hud/legacy/counters.rs#L3)<br>[osu-lazer/src/hud/legacy/health.rs](../crates/osu-lazer/src/hud/legacy/health.rs#L3)<br>[osu-lazer/src/hud/legacy/hit_error.rs](../crates/osu-lazer/src/hud/legacy/hit_error.rs#L3)<br>[osu-lazer/src/hud/legacy/keys.rs](../crates/osu-lazer/src/hud/legacy/keys.rs#L3)<br>[osu-lazer/src/hud/legacy/progress.rs](../crates/osu-lazer/src/hud/legacy/progress.rs#L3)<br>[osu-lazer/src/hud/legacy/skin.rs](../crates/osu-lazer/src/hud/legacy/skin.rs#L3)<br>[osu-lazer/src/hud/legacy/text.rs](../crates/osu-lazer/src/hud/legacy/text.rs#L3)<br>[osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L3)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L3)<br>[osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L3)<br>[osu-lazer/src/hud/skip.rs](../crates/osu-lazer/src/hud/skip.rs#L3)<br>[osu-lazer/src/hud/spectators.rs](../crates/osu-lazer/src/hud/spectators.rs#L4)<br>[osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L4)<br>[osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L4)<br>[osu-lazer/src/lang.rs](../crates/osu-lazer/src/lang.rs#L4)<br>[osu-lazer/src/legacy/animation.rs](../crates/osu-lazer/src/legacy/animation.rs#L4)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L4) (`Rulesets`)<br>[osu-lazer/src/legacy/judgement.rs](../crates/osu-lazer/src/legacy/judgement.rs#L4)<br>[osu-lazer/src/legacy/mod.rs](../crates/osu-lazer/src/legacy/mod.rs#L3) (`Rulesets`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L4) (`Rulesets`)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L3) (`Rulesets`)<br>[osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L4) (`Rulesets`)<br>[osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L3)<br>[osu-lazer/src/main_menu/beat.rs](../crates/osu-lazer/src/main_menu/beat.rs#L3)<br>[osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L4)<br>[osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L4)<br>[osu-lazer/src/main_menu/intro.rs](../crates/osu-lazer/src/main_menu/intro.rs#L4)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L3)<br>[osu-lazer/src/main_menu/intro_circles.rs](../crates/osu-lazer/src/main_menu/intro_circles.rs#L4)<br>[osu-lazer/src/main_menu/intro_slice.rs](../crates/osu-lazer/src/main_menu/intro_slice.rs#L7)<br>[osu-lazer/src/main_menu/intro_welcome.rs](../crates/osu-lazer/src/main_menu/intro_welcome.rs#L4)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L3)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L3)<br>[osu-lazer/src/main_menu/mod.rs](../crates/osu-lazer/src/main_menu/mod.rs#L4)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L3)<br>[osu-lazer/src/main_menu/slice.rs](../crates/osu-lazer/src/main_menu/slice.rs#L7)<br>[osu-lazer/src/main_menu/ticker.rs](../crates/osu-lazer/src/main_menu/ticker.rs#L3)<br>[osu-lazer/src/main_menu/tips.rs](../crates/osu-lazer/src/main_menu/tips.rs#L3)<br>[osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L3)<br>[osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L4) (`Rulesets`)<br>[osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L4)<br>[osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L4)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L4)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L3)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L3)<br>[osu-lazer/src/mod_select/preset_column.rs](../crates/osu-lazer/src/mod_select/preset_column.rs#L3)<br>[osu-lazer/src/mod_select/preset_tooltip.rs](../crates/osu-lazer/src/mod_select/preset_tooltip.rs#L3)<br>[osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L4)<br>[osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L4)<br>[osu-lazer/src/mod_select/sheared_button.rs](../crates/osu-lazer/src/mod_select/sheared_button.rs#L4)<br>[osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L4)<br>[osu-lazer/src/mod_select/table.rs](../crates/osu-lazer/src/mod_select/table.rs#L3) (`Rulesets`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L4)<br>[osu-lazer/src/notification/panel.rs](../crates/osu-lazer/src/notification/panel.rs#L4)<br>[osu-lazer/src/number_format.rs](../crates/osu-lazer/src/number_format.rs#L3)<br>[osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L4)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L4)<br>[osu-lazer/src/player_loader/disclaimer.rs](../crates/osu-lazer/src/player_loader/disclaimer.rs#L3)<br>[osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L3)<br>[osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L4)<br>[osu-lazer/src/player_loader/mod.rs](../crates/osu-lazer/src/player_loader/mod.rs#L3)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L4)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L4)<br>[osu-lazer/src/player_loader/slice.rs](../crates/osu-lazer/src/player_loader/slice.rs#L7)<br>[osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L4)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/border.rs](../crates/osu-lazer/src/playfield/border.rs#L3)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L3) (`Rulesets`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L5)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L4)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L5) (`Rulesets`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L4)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L3) (`Rulesets`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L3) (`Rulesets`)<br>[osu-lazer/src/popover.rs](../crates/osu-lazer/src/popover.rs#L4)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L5)<br>[osu-lazer/src/report.rs](../crates/osu-lazer/src/report.rs#L74)<br>[osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L4)<br>[osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L3)<br>[osu-lazer/src/results/counter.rs](../crates/osu-lazer/src/results/counter.rs#L3)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L3)<br>[osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L4)<br>[osu-lazer/src/results/heatmap.rs](../crates/osu-lazer/src/results/heatmap.rs#L3) (`Rulesets`)<br>[osu-lazer/src/results/hotkey_retry.rs](../crates/osu-lazer/src/results/hotkey_retry.rs#L3)<br>[osu-lazer/src/results/mod.rs](../crates/osu-lazer/src/results/mod.rs#L3)<br>[osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L3)<br>[osu-lazer/src/results/panel_list.rs](../crates/osu-lazer/src/results/panel_list.rs#L3)<br>[osu-lazer/src/results/perf_chart.rs](../crates/osu-lazer/src/results/perf_chart.rs#L3)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L3)<br>[osu-lazer/src/results/scroll.rs](../crates/osu-lazer/src/results/scroll.rs#L3)<br>[osu-lazer/src/results/slice.rs](../crates/osu-lazer/src/results/slice.rs#L6)<br>[osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L3) (`Rulesets`)<br>[osu-lazer/src/results/statistics.rs](../crates/osu-lazer/src/results/statistics.rs#L3)<br>[osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L3)<br>[osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L3) (`Rulesets`)<br>[osu-lazer/src/screen_fx.rs](../crates/osu-lazer/src/screen_fx.rs#L5)<br>[osu-lazer/src/screen_scaling.rs](../crates/osu-lazer/src/screen_scaling.rs#L27)<br>[osu-lazer/src/scroll_drag.rs](../crates/osu-lazer/src/scroll_drag.rs#L6)<br>[osu-lazer/src/selection.rs](../crates/osu-lazer/src/selection.rs#L4)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L4)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L4)<br>[osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L3)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L4)<br>[osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L4)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L3)<br>[osu-lazer/src/settings/slice.rs](../crates/osu-lazer/src/settings/slice.rs#L4)<br>[osu-lazer/src/slice.rs](../crates/osu-lazer/src/slice.rs#L22)<br>[osu-lazer/src/slider_sound.rs](../crates/osu-lazer/src/slider_sound.rs#L3)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L9)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L4)<br>[osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L12)<br>[osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L6)<br>[osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L3)<br>[osu-lazer/src/song_select/data.rs](../crates/osu-lazer/src/song_select/data.rs#L4)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L3)<br>[osu-lazer/src/song_select/details_metadata.rs](../crates/osu-lazer/src/song_select/details_metadata.rs#L3)<br>[osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L3)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L3)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L3)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L4)<br>[osu-lazer/src/song_select/footer_slice.rs](../crates/osu-lazer/src/song_select/footer_slice.rs#L5)<br>[osu-lazer/src/song_select/footer_tooltips.rs](../crates/osu-lazer/src/song_select/footer_tooltips.rs#L6)<br>[osu-lazer/src/song_select/grouping.rs](../crates/osu-lazer/src/song_select/grouping.rs#L3)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L7)<br>[osu-lazer/src/song_select/humanize.rs](../crates/osu-lazer/src/song_select/humanize.rs#L3)<br>[osu-lazer/src/song_select/menu.rs](../crates/osu-lazer/src/song_select/menu.rs#L4)<br>[osu-lazer/src/song_select/options_popover.rs](../crates/osu-lazer/src/song_select/options_popover.rs#L3)<br>[osu-lazer/src/song_select/options_slice.rs](../crates/osu-lazer/src/song_select/options_slice.rs#L6)<br>[osu-lazer/src/song_select/panel.rs](../crates/osu-lazer/src/song_select/panel.rs#L3)<br>[osu-lazer/src/song_select/panel_beatmap.rs](../crates/osu-lazer/src/song_select/panel_beatmap.rs#L3)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L3)<br>[osu-lazer/src/song_select/panel_set.rs](../crates/osu-lazer/src/song_select/panel_set.rs#L3)<br>[osu-lazer/src/song_select/panel_standalone.rs](../crates/osu-lazer/src/song_select/panel_standalone.rs#L5)<br>[osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L3)<br>[osu-lazer/src/song_select/query_dates.rs](../crates/osu-lazer/src/song_select/query_dates.rs#L3)<br>[osu-lazer/src/song_select/query_tests.rs](../crates/osu-lazer/src/song_select/query_tests.rs#L1) (`Tests`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L4)<br>[osu-lazer/src/song_select/slice.rs](../crates/osu-lazer/src/song_select/slice.rs#L6)<br>[osu-lazer/src/song_select/star.rs](../crates/osu-lazer/src/song_select/star.rs#L3)<br>[osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L4)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L4)<br>[osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L4)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L4)<br>[osu-lazer/src/sound.rs](../crates/osu-lazer/src/sound.rs#L3)<br>[osu-lazer/src/star_fountain.rs](../crates/osu-lazer/src/star_fountain.rs#L4)<br>[osu-lazer/src/text.rs](../crates/osu-lazer/src/text.rs#L3)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L5)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L5)<br>[osu-lazer/src/toolbar_slice.rs](../crates/osu-lazer/src/toolbar_slice.rs#L5)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L9)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L4)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L1) (`Rulesets`)<br>[osu-lazer/src/triangles/mod.rs](../crates/osu-lazer/src/triangles/mod.rs#L3) (`Rulesets`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L3) (`Rulesets`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L4) (`Rulesets`)<br>[osu-lazer/src/ui_scale.rs](../crates/osu-lazer/src/ui_scale.rs#L50)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L5)<br>[osu-lazer/tests/it/collections_dialog_oracle.rs](../crates/osu-lazer/tests/it/collections_dialog_oracle.rs#L15)<br>[osu-lazer/tests/it/hold_button.rs](../crates/osu-lazer/tests/it/hold_button.rs#L4)<br>[osu-lazer/tests/it/mod_select_preset_oracle.rs](../crates/osu-lazer/tests/it/mod_select_preset_oracle.rs#L11)<br>[osu-lazer/tests/it/mod_select_presets.rs](../crates/osu-lazer/tests/it/mod_select_presets.rs#L4)<br>[osu-lazer/tests/it/skip_overlay.rs](../crates/osu-lazer/tests/it/skip_overlay.rs#L4)<br>[osu-lazer/tests/it/song_select_collection_restore.rs](../crates/osu-lazer/tests/it/song_select_collection_restore.rs#L10)<br>[osu-lazer/tests/it/song_select_collections.rs](../crates/osu-lazer/tests/it/song_select_collections.rs#L4)<br>[osu-lazer/tests/it/song_select_panels.rs](../crates/osu-lazer/tests/it/song_select_panels.rs#L37)<br>[osu-lazer/tests/it/song_select_query.rs](../crates/osu-lazer/tests/it/song_select_query.rs#L11)<br>[osu-lazer/tests/it/song_select_score_menu.rs](../crates/osu-lazer/tests/it/song_select_score_menu.rs#L4)<br>[osu-lazer/tests/it/song_select_star_slider.rs](../crates/osu-lazer/tests/it/song_select_star_slider.rs#L4)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L405)<br>[osu-library/src/mod_stars.rs](../crates/osu-library/src/mod_stars.rs#L3)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L1056)<br>[osu-menu/src/colour.rs](../crates/osu-menu/src/colour.rs#L5)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L3)<br>[osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L4) (`Rulesets`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L7) (`Rulesets`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L3)<br>[osu-render/src/layout.rs](../crates/osu-render/src/layout.rs#L13) (`Rulesets`)<br>[osu-render/src/renderer.rs](../crates/osu-render/src/renderer.rs#L1767)<br>[osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L253) (`Rulesets`)<br>[osu-render/src/ui.wgsl](../crates/osu-render/src/ui.wgsl#L305) (`Resources`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L4)<br>[osu-skin/src/nuget.rs](../crates/osu-skin/src/nuget.rs#L35) (`Resources`)<br>[osu-ui/src/text.rs](../crates/osu-ui/src/text.rs#L6)<br>[osu-ui/src/tooltip.rs](../crates/osu-ui/src/tooltip.rs#L7)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L3)<br>[osu-update/src/lib.rs](../crates/osu-update/src/lib.rs#L7)<br>[osu-update/src/updater.rs](../crates/osu-update/src/updater.rs#L3)<br>[osu-update/src/version.rs](../crates/osu-update/src/version.rs#L3) |

## osu-framework/osu.Framework/Audio

| Lazer file | Ported to |
|---|---|
| `AudioManager.cs` | [osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L1559) (`TrackMixer`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L527) |
| `BassAmplitudeProcessor.cs` | [osu-audio/src/levels.rs](../crates/osu-audio/src/levels.rs#L3) (`cs`) |
| `BassRelativeFrequencyHandler.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L36) (`SetFrequency`) |

## osu-framework/osu.Framework/Audio/Sample

| Lazer file | Ported to |
|---|---|
| `Sample.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L382) (`PlaybackConcurrency`) |
| `SampleChannelBass.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L164) (`Frequency`) |
| `SampleStore.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L295)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L4) |

## osu-framework/osu.Framework/Audio/Track

| Lazer file | Ported to |
|---|---|
| `TrackBass.cs` | [osu-stretch/src/lib.rs](../crates/osu-stretch/src/lib.rs#L427) (`cs`) |

## osu-framework/osu.Framework/Bindables

| Lazer file | Ported to |
|---|---|
| `BindableDouble.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L26)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L167)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L468)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L124) |
| `BindableNumber.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L67) (`setValue`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L564) (`Value`) |

## osu-framework/osu.Framework/Extensions

| Lazer file | Ported to |
|---|---|
| `ExtensionMethods.cs` | [osu-skin/src/files.rs](../crates/osu-skin/src/files.rs#L8) (`ToStandardisedPath`) |

## osu-framework/osu.Framework/Graphics

| Lazer file | Ported to |
|---|---|
| `DrawColourInfo.cs` | [osu-ui/src/segmented.rs](../crates/osu-ui/src/segmented.rs#L89) |
| `Drawable.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L643) (`IsPresent`) |
| `DrawableExtensions.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L205) (`Shake`) |
| `Easing.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L18) (`InSine`, `Out`)<br>[osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L18) (`Out`) |

## osu-framework/osu.Framework/Graphics/Colour

| Lazer file | Ported to |
|---|---|
| `ColourInfo.cs` | [osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L383) (`AverageColour`) |
| `SRGBColour.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L107) (`operator`) |

## osu-framework/osu.Framework/Graphics/Containers

| Lazer file | Ported to |
|---|---|
| `CircularContainer.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L281) |
| `CompositeDrawable.cs` | [osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L709) (`RequiresChildrenUpdate`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L895) (`Size`) |
| `Container.cs` | [osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L386) |
| `DelayedLoadWrapper.cs` | [osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L4) (`cs`) |
| `DrawSizePreservingFillContainer.cs` | [osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L105)<br>[osu-lazer/src/slice.rs](../crates/osu-lazer/src/slice.rs#L23) (`cs`) |
| `OverlayContainer.cs` | [osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L344) (`ToggleVisibility`)<br>[osu-lazer/src/hud/hold.rs](../crates/osu-lazer/src/hud/hold.rs#L157) (`OnHover`) |
| `ScrollContainer.cs` | [osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L451) (`ScrollIntoView`)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L244) (`OnScroll`)<br>[osu-lazer/src/results/scroll.rs](../crates/osu-lazer/src/results/scroll.rs#L112) (`cs`)<br>[osu-lazer/src/scroll_drag.rs](../crates/osu-lazer/src/scroll_drag.rs#L56) (`cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L399) (`ScrollIntoView`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L7) (`cs`) |
| `SearchContainer.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1755) (`checkTerm`, `matchSubTree`) |
| `VisibilityContainer.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L822) (`IsPresent`)<br>[osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L130) (`State`)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L78) (`Hide`, `Show`) |

## osu-framework/osu.Framework/Graphics/Cursor

| Lazer file | Ported to |
|---|---|
| `IHasCustomTooltip.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L383) |

## osu-framework/osu.Framework/Graphics/Lines

| Lazer file | Ported to |
|---|---|
| `Path.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L167)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L117)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L262) (`ChangeExtension`) |
| `SmoothPath.cs` | [osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L283) (`validateTexture`)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L87) (`validateTexture`) |

## osu-framework/osu.Framework/Graphics/Performance

| Lazer file | Ported to |
|---|---|
| `LifetimeEntryManager.cs` | [osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L143) (`cs`, `getState`) |

## osu-framework/osu.Framework/Graphics/Pooling

| Lazer file | Ported to |
|---|---|
| `DrawablePool.cs` | [osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L16)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L124)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L21) |
| `PoolableDrawable.cs` | [osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L320) (`Return`) |

## osu-framework/osu.Framework/Graphics/Primitives

| Lazer file | Ported to |
|---|---|
| `RectangleF.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L252)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L73) |

## osu-framework/osu.Framework/Graphics/Sprites

| Lazer file | Ported to |
|---|---|
| `FontAwesome.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L55) (`Solid`) |

## osu-framework/osu.Framework/Graphics/Textures

| Lazer file | Ported to |
|---|---|
| `LargeTextureStore.cs` | [osu-app/tests/it/ui_memory.rs](../crates/osu-app/tests/it/ui_memory.rs#L4) |
| `Texture.cs` | [osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L47) (`DisplayHeight`, `DisplayWidth`) |
| `TextureAtlas.cs` | [osu-app/tests/it/ui_memory.rs](../crates/osu-app/tests/it/ui_memory.rs#L199) |
| `TextureWithRefCount.cs` | [osu-render/src/registry.rs](../crates/osu-render/src/registry.rs#L156) |

## osu-framework/osu.Framework/Graphics/Transforms

| Lazer file | Ported to |
|---|---|
| `TargetGroupingTransformTracker.cs` | [osu-lazer/src/results/util.rs](../crates/osu-lazer/src/results/util.rs#L169) (`UpdateTransforms`) |
| `Transformable.cs` | [osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L259) (`UpdateTransforms`) |

## osu-framework/osu.Framework/Graphics/UserInterface

| Lazer file | Ported to |
|---|---|
| `Dropdown.cs` | [osu-lazer/src/dropdown_core.rs](../crates/osu-lazer/src/dropdown_core.rs#L5) (`Header`, `cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L302)<br>[osu-lazer/tests/it/song_select_dropdown.rs](../crates/osu-lazer/tests/it/song_select_dropdown.rs#L10) (`cs`) |
| `DropdownSearchBar.cs` | [osu-lazer/src/dropdown_core.rs](../crates/osu-lazer/src/dropdown_core.rs#L32) (`SearchTerm`)<br>[osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L541) (`updateTextBoxVisibility`) |
| `Menu.cs` | [osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L519) (`openSubmenuFor`)<br>[osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L114) (`HoverOpenDelay`, `menuItemHovered`)<br>[osu-lazer/src/song_select/menu.rs](../crates/osu-lazer/src/song_select/menu.rs#L75) |
| `TextBox.cs` | [osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L119)<br>[osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L408) (`Commit`, `OnCommit`)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L308) (`AddCharacterToFlow`, `removeCharacters`, `updateCaretVisibility`)<br>[osu-lazer/tests/it/song_select_search.rs](../crates/osu-lazer/tests/it/song_select_search.rs#L13) (`cs`)<br>[osu-lazer/tests/it/song_select_search_keys.rs](../crates/osu-lazer/tests/it/song_select_search_keys.rs#L10) (`cs`) |

## osu-framework/osu.Framework/IO/Stores

| Lazer file | Ported to |
|---|---|
| `RawCachingGlyphStore.cs` | [osu-render/src/lazer_font.rs](../crates/osu-render/src/lazer_font.rs#L579) (`createCachedPageInfo`) |

## osu-framework/osu.Framework/Input

| Lazer file | Ported to |
|---|---|
| `PassThroughInputManager.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1414) (`syncMousePosition`, `syncWithParent`)<br>[osu-app/src/timed.rs](../crates/osu-app/src/timed.rs#L55) (`syncReleasedInputs`, `syncWithParent`)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L234) (`syncReleasedInputs`) |
| `TextInputType.cs` | [osu-lazer/src/text_edit.rs](../crates/osu-lazer/src/text_edit.rs#L189) (`Number`) |

## osu-framework/osu.Framework/Input/Handlers/Mouse

| Lazer file | Ported to |
|---|---|
| `MouseHandler.cs` | [osu-app/src/app/resume_tests.rs](../crates/osu-app/src/app/resume_tests.rs#L1517)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L866) (`HandleMouseMoveRelative`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L364) (`cs`) |

## osu-framework/osu.Framework/Localisation

| Lazer file | Ported to |
|---|---|
| `LocalisableString.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L218)<br>[osu-lazer/src/song_select/ui.rs](../crates/osu-lazer/src/song_select/ui.rs#L159) |
| `RomanisableString.cs` | [osu-mirror/src/lib.rs](../crates/osu-mirror/src/lib.rs#L201) |

## osu-framework/osu.Framework/Platform

| Lazer file | Ported to |
|---|---|
| `Storage.cs` | [osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L83) (`PresentFileExternally`) |

## osu-framework/osu.Framework/Platform/Apple/Native

| Lazer file | Ported to |
|---|---|
| `Class.cs` | [osu-lazer/src/lib.rs](../crates/osu-lazer/src/lib.rs#L2) (`Method`) |

## osu-framework/osu.Framework/Platform/SDL3

| Lazer file | Ported to |
|---|---|
| `SDL3Window.cs` | [osu-app/src/game.rs](../crates/osu-app/src/game.rs#L98) (`setupWindowing`)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L93) (`Input`) |

## osu-framework/osu.Framework/Platform/Windows/Native

| Lazer file | Ported to |
|---|---|
| `Explorer.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L1057) |
| `Icon.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L169) |
| `Input.cs` | [osu-app/src/app/sensitivity.rs](../crates/osu-app/src/app/sensitivity.rs#L40)<br>[osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L323)<br>[osu-app/src/hub.rs](../crates/osu-app/src/hub.rs#L98)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L61) |

## osu-framework/osu.Framework/Screens

| Lazer file | Ported to |
|---|---|
| `ScreenStack.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L885) (`cs`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L501) (`Exit`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L155) (`Push`) |

## osu-framework/osu.Framework/Threading

| Lazer file | Ported to |
|---|---|
| `ScheduledDelegate.cs` | [osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L533) (`RunTaskInternal`) |

## osu-framework/osu.Framework/Timing

| Lazer file | Ported to |
|---|---|
| `InterpolatingFramedClock.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L87) (`ProcessFrame`) |

## osu-framework/osu.Framework/Utils

| Lazer file | Ported to |
|---|---|
| `Blur.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L469) (`KernelSize`) |
| `CircularArcProperties.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L23) |
| `Interpolation.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L53) (`ValueAt`)<br>[osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L98) (`ValueAt`)<br>[osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L11) (`DampContinuously`, `ValueAt`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L174) (`ValueAt`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L35) (`Damp`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L90) (`DampContinuously`, `ValueAt`)<br>[osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L439) (`GenericInterpolation`)<br>[osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L310) (`Lerp`)<br>[osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L340) (`Damp`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L360) (`Damp`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L39) (`ValueAt`, `cs`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L767) (`DampContinuously`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L93)<br>[osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L106) (`Lerp`) |
| `PathApproximator.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L3) (`BSplineToBezier`, `BSplineToPiecewiseLinear`, `BezierToPiecewiseLinear`, `CatmullToPiecewiseLinear`, `CircularArcToPiecewiseLinear`, `LinearToPiecewiseLinear`, ...) |
| `Precision.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L13) (`AlmostEquals`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L21) (`DOUBLE_EPSILON`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L532) (`AlmostEquals`)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L102) (`AlmostEquals`)<br>[osu-lazer/src/spm.rs](../crates/osu-lazer/src/spm.rs#L8) (`DOUBLE_EPSILON`)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L132) (`AlmostBigger`) |
| `RNG.cs` | [osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L520) (`Next`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L622) (`Next`) |

## osu/osu.Desktop

| Lazer file | Ported to |
|---|---|
| `OsuGameDesktop.cs` | [osu-app/src/stable.rs](../crates/osu-app/src/stable.rs#L35) (`cs`) |

## osu/osu.Desktop/Updater

| Lazer file | Ported to |
|---|---|
| `VelopackUpdateManager.cs` | [osu-update/src/install.rs](../crates/osu-update/src/install.rs#L8) (`cs`)<br>[osu-update/src/release.rs](../crates/osu-update/src/release.rs#L7) (`cs`) |

## osu/osu.Desktop/Windows

| Lazer file | Ported to |
|---|---|
| `GameplayWinKeyBlocker.cs` | [osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L36) (`cs`, `updateBlocking`) |
| `Icons.cs` | [osu-lazer/src/results/textures.rs](../crates/osu-lazer/src/results/textures.rs#L3) |
| `WindowsKey.cs` | [osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L646) (`cs`) |

## osu/osu.Game

| Lazer file | Ported to |
|---|---|
| `OsuGame.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1694)<br>[osu-app/src/fps_view.rs](../crates/osu-app/src/fps_view.rs#L5) (`cs`)<br>[osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L88)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L325)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1242) (`AttemptExit`, `PresentScore`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L516) (`AttemptExit`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L275) (`PresentScore`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L390) (`GetFrameworkConfigDefaults`)<br>[osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L26) (`SHEAR`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L18) (`SHEAR`)<br>[osu-lazer/src/screen_fx.rs](../crates/osu-lazer/src/screen_fx.rs#L15) (`SIDE_OVERLAY_OFFSET_RATIO`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L33) (`SCREEN_EDGE_MARGIN`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L23) (`SHEAR`)<br>[osu-lazer/tests/it/fps_counter.rs](../crates/osu-lazer/tests/it/fps_counter.rs#L93) (`cs`) |
| `OsuGameBase.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L626)<br>[osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L30) (`global_track_volume_adjust`)<br>[osu-audio/src/voice_tests.rs](../crates/osu-audio/src/voice_tests.rs#L128) (`SAMPLE_CONCURRENCY`)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L12) (`SFX_STEREO_STRENGTH`)<br>[osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L14) (`SAMPLE_DEBOUNCE_TIME`)<br>[osu-lazer/src/main_menu/events.rs](../crates/osu-lazer/src/main_menu/events.rs#L207) (`cs`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L51) (`SAMPLE_DEBOUNCE_TIME`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L268) |

## osu/osu.Game.Rulesets.Osu

| Lazer file | Ported to |
|---|---|
| `OsuRuleset.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L129) (`GetBeatmapAttributesForDisplay`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L206) (`ConvertFromLegacyMods`, `ConvertToLegacyMods`) |
| `OsuSkinComponents.cs` | [osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L282) (`FollowPoint`, `SliderBall`, `SliderFollowCircle`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L138) (`Cursor`, `CursorTrail`, `FollowPoint`, `SliderBall`, `SliderFollowCircle`, `SliderScorePoint`, ...) |

## osu/osu.Game.Rulesets.Osu/Beatmaps

| Lazer file | Ported to |
|---|---|
| `OsuBeatmapConverter.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L407) (`ConvertHitObject`) |
| `OsuBeatmapProcessor.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L479) (`PostProcess`, `PreProcess`)<br>[osu-core/src/stacking.rs](../crates/osu-core/src/stacking.rs#L13) (`ApplyStacking`) |

## osu/osu.Game.Rulesets.Osu/Configuration

| Lazer file | Ported to |
|---|---|
| `OsuRulesetConfigManager.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L650) |

## osu/osu.Game.Rulesets.Osu/Difficulty

| Lazer file | Ported to |
|---|---|
| `OsuDifficultyAttributes.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L86) |
| `OsuDifficultyCalculator.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L129) (`CreateDifficultyAttributes`, `SumCognitionDifficulty`) |
| `OsuLegacyScoreMissCalculator.cs` | [osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L41) (`Calculate`, `calculateMaximumComboBasedMissCount`, `calculateRelevantScoreComboPerObject`, `calculateScoreAtCombo`, `getLegacyScoreMultiplier`) |
| `OsuLegacyScoreSimulator.cs` | [osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L72) (`simulateHit`) |
| `OsuPerformanceAttributes.cs` | [osu-lazer/src/results/perf_chart.rs](../crates/osu-lazer/src/results/perf_chart.rs#L26) (`GetAttributesForDisplay`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L79) |
| `OsuPerformanceCalculator.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L581)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L114) (`DifficultyToPerformance`, `PERFORMANCE_BASE_MULTIPLIER`, `PERFORMANCE_NORM_EXPONENT`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L128) (`CreatePerformanceAttributes`, `DifficultyToPerformance`, `calculateMissPenalty`, `calculateRateAdjustedApproachRate`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Evaluators

| Lazer file | Ported to |
|---|---|
| `FlashlightEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L863) (`EvaluateDifficultyOf`) |
| `ReadingEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L630) (`EvaluateDifficultyOf`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Evaluators/Aim

| Lazer file | Ported to |
|---|---|
| `AgilityEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L308) (`EvaluateDifficultyOf`) |
| `FlowAimEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L211) (`EvaluateDifficultyOf`) |
| `SnapAimEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L15) (`CalcAngleAcuteness`, `EvaluateDifficultyOf`, `calcAngleWideness`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Evaluators/Speed

| Lazer file | Ported to |
|---|---|
| `RhythmEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L416) (`EvaluateDifficultyOf`) |
| `SpeedEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L338) (`EvaluateDifficultyOf`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Preprocessing

| Lazer file | Ported to |
|---|---|
| `OsuDifficultyHitObject.cs` | [osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L9) (`CalculateDoubleTapFeasibility`, `MIN_DELTA_TIME`, `NORMALISED_DIAMETER`, `NORMALISED_RADIUS`, `OpacityAt`, `OverallDifficulty`, ...) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Skills

| Lazer file | Ported to |
|---|---|
| `Aim.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L478) (`CountTopWeightedSliders`, `DifficultyValue`, `GetDifficultSliders`, `getReducedStrainPeaks`) |
| `Flashlight.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1076)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L106) (`GetSize`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L124) (`DifficultyToPerformance`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L950) (`DifficultyValue`) |
| `Reading.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L808) (`DifficultyValue`, `GetTransformedDifficulties`) |
| `Speed.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L700) (`RelevantObjectCount`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Utils

| Lazer file | Ported to |
|---|---|
| `LegacyScoreUtils.cs` | [osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L31) (`CalculateNestedScorePerObject`, `calculateSpinnerScore`) |

## osu/osu.Game.Rulesets.Osu/Judgements

| Lazer file | Ported to |
|---|---|
| `OsuHitCircleJudgementResult.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1592) (`CursorPositionAtHit`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L269) (`CursorPositionAtHit`) |
| `OsuSpinnerJudgementResult.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L226) (`TotalRotation`) |

## osu/osu.Game.Rulesets.Osu/Mods

| Lazer file | Ported to |
|---|---|
| `InputBlockingMod.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2519)<br>[osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L382) (`checkCorrectAction`, `flash_duration`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L507)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L86) (`ApplyToDrawableRuleset`, `Update`, `checkCorrectAction`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L315) (`checkCorrectAction`) |
| `OsuModAlternate.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L131)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L145) (`CheckValidNewAction`) |
| `OsuModAutopilot.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L38)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L431) (`ApplyToDrawableRuleset`, `Update`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L48) |
| `OsuModBlinds.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L3181) (`ApplyToDrawableRuleset`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L31) |
| `OsuModClassic.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L194) (`applyEarlyFading`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L411) (`ApplyToDrawableHitObject`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L28) (`cs`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1062) (`blockInputToObjectsUnderSliderHead`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L79) (`applyEarlyFading`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L444) (`usingHiddenFading`) |
| `OsuModDeflate.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L54) (`StartScale`) |
| `OsuModDifficultyAdjust.cs` | [osu-app/src/practice.rs](../crates/osu-app/src/practice.rs#L154)<br>[osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L133) (`ExtendedLimits`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L375)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L200) (`SettingDescription`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1402)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L136) (`ExtendedIconInformation`) |
| `OsuModFlashlight.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L305) (`OsuFlashlight`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L51) (`FollowDelay`, `SizeMultiplier`, `cs`)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L12) (`DefaultFlashlightSize`, `default_follow_delay`, `scale_animation_speed`) |
| `OsuModFreezeFrame.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L60) (`ApplyToBeatmap`) |
| `OsuModHardRock.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L487) (`ApplyToHitObject`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L3) (`cs`) |
| `OsuModHidden.cs` | [osu-app/src/hidden.rs](../crates/osu-app/src/hidden.rs#L13) (`FADE_OUT_DURATION_MULTIPLIER`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L13) (`OnlyFadeApproachCircles`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L528)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L504) (`ApplyToBeatmap`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L225) (`OnlyFadeApproachCircles`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L412)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L14) (`FADE_OUT_DURATION_MULTIPLIER`, `OnlyFadeApproachCircles`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L273)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L121) (`OnlyFadeApproachCircles`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L23) (`FADE_OUT_DURATION_MULTIPLIER`) |
| `OsuModMagnetised.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L52) (`AttractionStrength`) |
| `OsuModMirror.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L494) (`ApplyToHitObject`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L488) (`ApplyToHitObject`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L56) |
| `OsuModRandom.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L511) (`ApplyToBeatmap`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L510) (`ApplyToBeatmap`, `getRandomOffset`, `getRelativeTargetAngle`, `shouldApplyFlowChange`, `shouldStartNewSection`) |
| `OsuModRelax.cs` | [osu-app/src/replay_source.rs](../crates/osu-app/src/replay_source.rs#L3) (`ApplyToPlayer`)<br>[osu-app/tests/it/relax_replay.rs](../crates/osu-app/tests/it/relax_replay.rs#L3) (`ApplyToPlayer`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L195) (`IncompatibleMods`)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L11) (`ApplyToPlayer`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L30) (`ApplyToPlayer`, `RELAX_LENIENCY`, `Update`, `changeState`, `handleHitCircle`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L46) |
| `OsuModSingleTap.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L133)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L147) (`CheckValidNewAction`) |
| `OsuModSpunOut.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L844) (`onSpinnerUpdate`) |
| `OsuModStrictTracking.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1636) (`ApplyToDrawableHitObject`) |
| `OsuModSuddenDeath.cs` | [osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L55) (`cs`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L19) (`FailOnSliderTail`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L93) (`FailCondition`, `FailOnSliderTail`) |
| `OsuModTargetPractice.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L516) (`ApplyToBeatmap`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L646) (`ApplyToBeatmap`, `clampToPlayfield`, `generateBeats`, `getBeatsForTimingPoint`, `getClosestHitObject`, `getSamplesAtTime`, ...)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L597) (`ApplyToDifficulty`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L388) (`ApplyNormalVisibilityState`, `ApplyToHealthProcessor`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L11) (`ApplyNormalVisibilityState`, `undim_duration`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L441) (`ApplyNormalVisibilityState`) |
| `OsuModTouchDevice.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L50) |
| `OsuModTraceable.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L139) (`applySliderState`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L488) (`applySliderState`, `applyTraceableState`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L427)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L1060) (`applySliderState`) |

## osu/osu.Game.Rulesets.Osu/Objects

| Lazer file | Ported to |
|---|---|
| `OsuHitObject.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L8) (`OBJECT_RADIUS`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L34) (`PREEMPT_MIN`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L231) (`ApplyDefaultsToSelf`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L47) (`PREEMPT_MIN`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L21) (`PREEMPT_MIN`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L17) (`OBJECT_DIMENSIONS`, `OBJECT_RADIUS`) |
| `Slider.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L88) (`CreateNestedHitObjects`, `Duration`, `PopulateNodeSamples`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L488) (`UpdateNestedSamples`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L42) (`ClassicSliderBehaviour`, `CreateHitWindows`, `CreateJudgement`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L355) (`CreateJudgement`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L815)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L232) (`ApplyDefaultsToSelf`) |
| `SliderEndCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L813) (`ApplyDefaultsToSelf`) |
| `SliderHeadCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L62)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1488) (`CreateJudgement`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L347) |
| `SliderRepeat.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L66) |
| `SliderTailCircle.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L879) (`CreateJudgement`, `LegacyTailJudgement`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L68)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1491) (`CreateJudgement`) |
| `SliderTick.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L64) (`ApplyDefaultsToSelf`) |
| `Spinner.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L196)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L497) (`CreateSpinningSamples`) |
| `SpinnerTick.cs` | [osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L53)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1521) (`MaximumJudgementOffset`) |

## osu/osu.Game.Rulesets.Osu/Objects/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableHitCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L81) (`UpdateHitStateTransforms`, `UpdateInitialTransforms`, `UpdateStartTimeStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L384) (`CheckForResult`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L208) (`CheckForResult`, `HitReceptor`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L223) (`CheckForResult`, `LifetimeEnd`, `Shake`, `UpdateHitStateTransforms`, `UpdateStartTimeStateTransforms`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L640) (`CheckForResult`) |
| `DrawableOsuHitObject.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L24) (`applyDim`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1418) (`MissForcefully`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L74) (`applyDim`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L93) (`ApplyRepeatFadeIn`, `applyDim`) |
| `DrawableOsuJudgement.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L283) (`ApplyHitAnimations`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1071) (`ApplyHitAnimations`) |
| `DrawableSlider.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L14) (`UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L585) (`Update`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L465) (`DimmablePieces`, `DisplayResult`, `UpdateAfterChildren`, `UpdateHitStateTransforms`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L71) (`PlaySamples`, `Update`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L182) (`CheckForResult`, `Tracking`, `Update`, `UpdateAfterChildren`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L132) (`Shake`, `Update`, `UpdateAfterChildren`) |
| `DrawableSliderBall.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L12) (`FOLLOW_AREA`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L921) (`UpdateProgress`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L24) (`FOLLOW_AREA`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L31) (`FOLLOW_AREA`) |
| `DrawableSliderHead.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L593)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L174) (`HitAction`, `ResultFor`) |
| `DrawableSliderRepeat.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L970) (`UpdateSnakingPosition`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L511) (`UpdateSnakingPosition`) |
| `DrawableSliderTick.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L20) (`ANIM_DURATION`, `UpdateInitialTransforms`)<br>[osu-app/src/hidden.rs](../crates/osu-app/src/hidden.rs#L15) (`ANIM_DURATION`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L151)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L16) (`ANIM_DURATION`) |
| `DrawableSpinner.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L16)<br>[osu-app/src/input.rs](../crates/osu-app/src/input.rs#L73) (`SpinsPerMinute`, `completedFullSpins`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L486) (`Progress`, `SpinsPerMinute`, `UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L32) (`Progress`, `UpdateAfterChildren`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1261) (`CurrentBonusScore`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L27) (`Update`, `progressUnclamped`, `spinning_sample_modulated_base_frequency`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L534) (`Update`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L502) (`SpinnerBonusMaxSampleInfo`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L198) (`CheckForResult`, `CurrentBonusScore`, `MaximumBonusScore`, `Progress`, `Update`, `completedFullSpins`, ...)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L206) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L688)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L213) (`updateBonusScore`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L36) |
| `DrawableSpinnerTick.cs` | [osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L371)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L448) (`TriggerResult`) |
| `SliderInputManager.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L570) (`PostProcessHeadJudgement`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L211) (`PostProcessHeadJudgement`, `updateTracking`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L176) (`IsMouseInFollowArea`, `PostProcessHeadJudgement`, `Tracking`, `TryJudgeNestedObject`, `Update`, `getFollowRadius`, ...)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L666) (`PostProcessHeadJudgement`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L730) (`updateTracking`) |
| `SpinnerSpinHistory.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L121) (`ReportDelta`, `TotalRotation`) |

## osu/osu.Game.Rulesets.Osu/Objects/Drawables/Connections

| Lazer file | Ported to |
|---|---|
| `FollowPointConnection.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L214)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L29) (`SPACING`)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L24) (`GetFadeTimes`, `PREEMPT`, `SPACING`, `scheduleRefresh`) |
| `FollowPointLifetimeEntry.cs` | [osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L29) (`refreshLifetimes`) |
| `FollowPointRenderer.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1162) |

## osu/osu.Game.Rulesets.Osu/Replays

| Lazer file | Ported to |
|---|---|
| `OsuAutoGenerator.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L15) (`MIN_FRAME_SEPARATION_FOR_ALTERNATING`) |
| `OsuAutoGeneratorBase.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L17) (`SPIN_RADIUS`) |
| `OsuFramedReplayInputHandler.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L206) (`CollectReplayInputs`) |

## osu/osu.Game.Rulesets.Osu/Scoring

| Lazer file | Ported to |
|---|---|
| `OsuHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L24) (`GetHealthIncreaseFor`, `currentComboResult`, `getHealthIncreaseFor`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L109) (`getHealthIncreaseFor`) |
| `OsuHitWindows.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L10) (`MISS_WINDOW`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L130) (`GREAT_WINDOW_RANGE`, `MEH_WINDOW_RANGE`, `OK_WINDOW_RANGE`, `SetDifficulty`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1158) |
| `OsuLegacyHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L167) (`EnumerateNestedHitObjects`, `GetHealthIncreaseFor`) |
| `OsuScoreMultiplierCalculatorV2.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L202)<br>[osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L348)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L374) (`doubleTimeMultiplier`, `easyMultiplier`, `flashlightMultiplier`, `halfTimeMultiplier`, `hiddenMultiplier`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L193) (`flashlightMultiplier`, `hiddenMultiplier`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L366) |

## osu/osu.Game.Rulesets.Osu/Skinning

| Lazer file | Ported to |
|---|---|
| `FollowCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L404)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L588)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L744) (`updateStateTransforms`) |
| `SliderBody.cs` | [osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L37) (`DefaultDrawableSliderPath`) |
| `SnakingSliderBody.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L358) (`UpdateProgress`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L454) (`Refresh`, `UpdateProgress`, `setRange`) |

## osu/osu.Game.Rulesets.Osu/Skinning/Argon

| Lazer file | Ported to |
|---|---|
| `ArgonCursor.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L28) |
| `ArgonCursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L313)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L753) |
| `ArgonFollowCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L316)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L580) |
| `ArgonFollowPoint.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L636) |
| `ArgonJudgementPiece.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1086)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L855) (`PlayAnimation`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L567) (`RingExplosion`) |
| `ArgonJudgementPieceSliderTickMiss.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L879) |
| `ArgonMainCirclePiece.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L63) (`updateStateTransforms`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L13) (`BORDER_THICKNESS`, `GRADIENT_THICKNESS`, `INNER_FILL_SIZE`, `INNER_GRADIENT_SIZE`, `OUTER_GRADIENT_SIZE`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L90) (`FlashPiece`)<br>[osu-lazer/src/argon/main_circle_piece.rs](../crates/osu-lazer/src/argon/main_circle_piece.rs#L51) (`updateStateTransforms`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L123) (`FlashPiece`) |
| `ArgonReverseArrow.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L596)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L603) (`Update`) |
| `ArgonSliderBall.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L566) |
| `ArgonSliderBody.cs` | [osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L174) |
| `ArgonSliderScorePoint.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L559) |
| `ArgonSpinner.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L674)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L87) (`LoadComplete`) |
| `ArgonSpinnerDisc.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L627)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L288) (`Update`, `updateStateTransforms`) |
| `ArgonSpinnerProgressArc.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L439) (`Update`, `load`)<br>[osu-ui/src/emit.rs](../crates/osu-ui/src/emit.rs#L174) (`ProgressFill`)<br>[osu-ui/src/node.rs](../crates/osu-ui/src/node.rs#L232) (`ProgressFill`)<br>[osu-ui/src/tree.rs](../crates/osu-ui/src/tree.rs#L1355) (`ProgressFill`) |
| `ArgonSpinnerRingArc.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L405) (`Update`, `load`) |
| `ArgonSpinnerTicks.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L368) (`load`) |

## osu/osu.Game.Rulesets.Osu/Skinning/Default

| Lazer file | Ported to |
|---|---|
| `CirclePiece.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L798)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L165) |
| `DefaultApproachCircle.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L526) |
| `DefaultFollowCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L459) |
| `DefaultReverseArrow.cs` | [osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L642) (`Update`) |
| `DefaultSliderBall.cs` | [osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L623) (`trackingChanged`) |
| `DefaultSpinner.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L111) (`LoadComplete`) |
| `DefaultSpinnerDisc.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L347) (`Update`, `updateDiscColour`, `updateStateTransforms`) |
| `DrawableSliderPath.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L197)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L33) (`BORDER_PORTION`, `GRADIENT_PORTION`) |
| `ExplodePiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L89) |
| `FlashPiece.cs` | [osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L146) (`Update`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L53) |
| `GlowPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L38) |
| `KiaiFlash.cs` | [osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L111) (`OnNewBeat`)<br>[osu-lazer/tests/it/circle_states.rs](../crates/osu-lazer/tests/it/circle_states.rs#L105) |
| `MainCirclePiece.cs` | [osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L92)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L64) (`updateStateTransforms`) |
| `NumberPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L68) |
| `SpinnerFill.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L137) (`AccentColour`) |
| `SpinnerRotationTracker.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L30) (`Rotation`, `Update`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L33) (`Rotation`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L191) (`AddRotation`, `Tracking`, `lastAngle`, `mousePosition`)<br>[osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L322) (`AddRotation`) |
| `SpinnerSpmCalculator.cs` | [osu-lazer/src/spm.rs](../crates/osu-lazer/src/spm.rs#L5) (`SetRotation`, `resetState`, `spm_count_duration`) |
| `SpinnerTicks.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L166) (`AccentColour`) |
| `TrianglesPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L11) |

## osu/osu.Game.Rulesets.Osu/Skinning/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyApproachCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L121)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L249) |
| `LegacyCursor.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L686) (`Expand`)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L28) (`Expand`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L31) (`REVOLUTION_DURATION`, `pressed_scale`) |
| `LegacyCursorParticles.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L101)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L525)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L718)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L704)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L276) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L719) (`Update`)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L29) (`SpewDirection`, `handleInput`) |
| `LegacyCursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L309) (`Update`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L742)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L32) (`cs`, `disjoint_trail_time_separation`) |
| `LegacyFollowCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L189)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L122)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L659) (`OnSliderPress`) |
| `LegacyMainCirclePiece.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L543) (`LoadComplete`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L14) (`updateStateTransforms`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L94)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L91) (`LoadComplete`, `load`, `updateStateTransforms`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L250) (`load`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L402) (`LoadComplete`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L48) |
| `LegacyNewStyleSpinner.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L521)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L653)<br>[osu-skin/tests/synthetic.rs](../crates/osu-skin/tests/synthetic.rs#L678) |
| `LegacyOldStyleSpinner.cs` | [osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L386) (`getMetreHeight`) |
| `LegacyReverseArrow.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L159)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L296) (`load`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L576) (`Update`) |
| `LegacySliderBall.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L182)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L80) (`UpdateAfterChildren`, `load`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L369) (`onHitObjectApplied`) |
| `LegacySliderBody.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L129) (`lighten`)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L49) (`GetBodyAccentColour`, `LegacyDrawableSliderPath`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L504)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L73) (`LegacyDrawableSliderPath`) |
| `LegacySpinner.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L552) (`UpdateStateTransforms`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L503) (`Size`, `bonusCounter`, `onCompletedChanged`, `spin`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L812)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L413) (`UpdateStateTransforms`)<br>[osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L98) (`LoadComplete`, `cs`, `onCompletedChanged`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L25) (`SPRITE_SCALE`) |
| `OsuLegacySkinTransformer.cs` | [osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L168) (`IsProvidingLegacyResources`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L103)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L570)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L173)<br>[osu-app/tests/it/map_skin_compare.rs](../crates/osu-app/tests/it/map_skin_compare.rs#L140) (`IsProvidingLegacyResources`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L301)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L21) (`GetDrawableComponent`, `LEGACY_CIRCLE_RADIUS`, `MAX_FOLLOW_CIRCLE_AREA_SIZE`, `hasHitCircle`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L343) (`GetConfig`) |

## osu/osu.Game.Rulesets.Osu/Statistics

| Lazer file | Ported to |
|---|---|
| `AccuracyHeatmap.cs` | [osu-lazer/src/results/heatmap.rs](../crates/osu-lazer/src/results/heatmap.rs#L31) (`FindRelativeHitPosition`) |

## osu/osu.Game.Rulesets.Osu/UI

| Lazer file | Ported to |
|---|---|
| `ClickAction.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L117) (`Ignore`) |
| `DrawableOsuRuleset.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L136) (`GameplayStartTime`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L57) (`GameplayStartTime`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L468) (`GameplayStartTime`) |
| `LegacyHitPolicy.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1266) (`CheckHittable`, `HandleHit`) |
| `OsuPlayfield.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1140)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1104) (`OsuHitObjectLifetimeEntry`)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L15) (`BASE_SIZE`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/playfield/border.rs](../crates/osu-lazer/src/playfield/border.rs#L41) (`ApplyCircleSizeToPlayfieldBorder`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L188) (`onNewResult`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L457) (`onDrawableHitObjectLoaded`, `onNewResult`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L92) (`RegisterPool`) |
| `OsuPlayfieldAdjustmentContainer.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L543)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L147)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L119) (`ScalingContainer`)<br>[osu-render/src/layout.rs](../crates/osu-render/src/layout.rs#L20) |
| `OsuResumeOverlay.cs` | [osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L344) (`LocalCursor`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L336) (`OsuClickToResumeCursor`, `cs`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L297) (`cs`)<br>[osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L128) (`OsuClickToResumeCursor`, `PopIn`, `PopOut`, `cs`) |
| `StartTimeOrderedHitPolicy.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1305) (`CheckHittable`, `HandleHit`) |

## osu/osu.Game.Rulesets.Osu/UI/Cursor

| Lazer file | Ported to |
|---|---|
| `CursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L302) (`AddTrail`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L28) (`AddTrail`, `CursorScale`, `FadeDuration`, `OnMouseMove`, `TrailDrawNode`, `TrailPart`, ...) |
| `OsuCursor.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L3443) (`CalculateCursorScale`)<br>[osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L488)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L25) (`DefaultCursor`, `SIZE`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L172) (`CurrentExpandedScale`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L307) (`CalculateCursorScale`) |
| `OsuCursorContainer.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L662)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L65) (`downCount`, `updateExpandedState`) |
| `SkinnableCursor.cs` | [osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L27) (`pressed_scale`, `released_scale`) |

## osu/osu.Game.Rulesets.Osu/Utils

| Lazer file | Ported to |
|---|---|
| `OsuHitObjectGenerationUtils.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L113) (`CalculatePossibleMovementBounds`, `FlipSliderInPlaceHorizontally`, `GeneratePositionInfos`, `IsHitObjectOnBeat`, `ObjectPositionInfo`, `RandomGaussian`, ...) |

## osu/osu.Game/Audio

| Lazer file | Ported to |
|---|---|
| `HitSampleInfo.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L108) (`LookupNames`, `With`)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L24) (`LookupNames`) |
| `SampleInfo.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2393)<br>[osu-app/src/sounds/mod.rs](../crates/osu-app/src/sounds/mod.rs#L20) |

## osu/osu.Game/Audio/Effects

| Lazer file | Ported to |
|---|---|
| `AudioFilter.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L32) (`MAX_LOWPASS_CUTOFF`)<br>[osu-audio/src/filter.rs](../crates/osu-audio/src/filter.rs#L18) (`Cutoff`, `MAX_LOWPASS_CUTOFF`, `getInitialCutoff`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L21) (`Cutoff`, `MAX_LOWPASS_CUTOFF`, `getInitialCutoff`) |

## osu/osu.Game/Beatmaps

| Lazer file | Ported to |
|---|---|
| `BeatmapDifficulty.cs` | [osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L7)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L619) |
| `BeatmapInfo.cs` | [osu-library/src/lib.rs](../crates/osu-library/src/lib.rs#L81) (`Difficulty`) |
| `BeatmapInfoExtensions.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L719) (`cs`)<br>[osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L243) (`Match`)<br>[osu-lazer/src/song_select/query_tests.rs](../crates/osu-lazer/src/song_select/query_tests.rs#L476) (`AllowGameplayWithRuleset`) |
| `BeatmapManager.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L687) (`CanHide`)<br>[osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L241) (`Delete`, `DeleteVideos`, `RestoreAll`, `UndeleteAll`)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L362) (`ClearAllScores`) |
| `BeatmapMetadata.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L73) (`Tags`)<br>[osu-library/src/lib.rs](../crates/osu-library/src/lib.rs#L102) (`Source`, `Tags`, `UserTags`)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L630) |
| `BeatmapMetadataInfoExtensions.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L234) (`Match`) |
| `BeatmapOnlineStatus.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L976) (`GrantsPerformancePoints`) |
| `BeatmapSetInfo.cs` | [osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L605) (`Protected`) |
| `FramedBeatmapClock.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L653)<br>[osu-app/src/audio_render.rs](../crates/osu-app/src/audio_render.rs#L33) (`WINDOWS_BASE_AUDIO_OFFSET`)<br>[osu-app/src/offsets.rs](../crates/osu-app/src/offsets.rs#L68) (`cs`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L26)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L426) (`updatePlatformOffset`) |
| `IBeatmap.cs` | [osu-app/src/loader.rs](../crates/osu-app/src/loader.rs#L49) (`cs`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L197) (`cs`) |
| `IBeatmapDifficultyInfo.cs` | [osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L54) (`DifficultyRange`, `DifficultyRangeInt`, `InverseDifficultyRange`) |
| `IBeatmapInfo.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L118) |
| `WorkingBeatmap.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L672) (`cs`)<br>[osu-app/src/loader.rs](../crates/osu-app/src/loader.rs#L23) (`GetVirtualTrack`, `cs`)<br>[osu-audio/src/voice_tests.rs](../crates/osu-audio/src/voice_tests.rs#L693) (`LoadTrack`) |
| `WorkingBeatmapCache.cs` | [osu-app/src/loader.rs](../crates/osu-app/src/loader.rs#L18) (`GetBeatmapTrack`, `cs`)<br>[osu-app/src/menu_screen/preview.rs](../crates/osu-app/src/menu_screen/preview.rs#L22) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L72) (`GetBeatmapTrack`)<br>[osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L846) (`cs`) |

## osu/osu.Game/Beatmaps/ControlPoints

| Lazer file | Ported to |
|---|---|
| `ControlPointInfo.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L94) (`Add`, `BinarySearch`, `DeepClone`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L209) (`TimingPointAt`) |
| `DifficultyControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L35) |
| `EffectControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L55) |
| `SampleControlPoint.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L207) (`ApplyTo`, `DEFAULT`) |
| `TimingControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L12) |

## osu/osu.Game/Beatmaps/Drawables

| Lazer file | Ported to |
|---|---|
| `DifficultySpectrumDisplay.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L813) |
| `StarRatingDisplay.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L529) |
| `UpdateableOnlineBeatmapSetCover.cs` | [osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L191) (`ctor`) |

## osu/osu.Game/Beatmaps/Formats

| Lazer file | Ported to |
|---|---|
| `Decoder.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L334) (`GetDecoder`) |
| `LegacyBeatmapDecoder.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L86)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L441)<br>[osu-app/tests/it/menu_flow.rs](../crates/osu-app/tests/it/menu_flow.rs#L154)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L420) (`applyDefaults`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L29) (`CONTROL_POINT_LENIENCY`, `EARLY_VERSION_TIMING_OFFSET`, `ParseStreamInto`, `applySamples`, `defaultSampleBank`, `handleGeneral`, ...)<br>[osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L242) (`handleTimingPoint`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L92) (`applyDifficultyRestrictions`, `handleDifficulty`, `handleTimingControlPoint`)<br>[osu-menu/src/header.rs](../crates/osu-menu/src/header.rs#L81)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L200) (`EARLY_VERSION_TIMING_OFFSET`) |
| `LegacyBeatmapEncoder.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L31) (`FIRST_LAZER_VERSION`) |
| `LegacyDecoder.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L218) (`StripComments`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L54) (`HandleColours`, `MAX_COMBO_COLOUR_COUNT`, `ParseStreamInto`, `Section`, `ShouldSkipLine`, `SplitKeyVal`, ...) |
| `Parsing.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L33) (`MAX_COORDINATE_VALUE`, `MAX_PARSE_VALUE`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L389) (`ParseFloat`) |

## osu/osu.Game/Beatmaps/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyControlPointInfo.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L164) (`Add`, `CheckAlreadyExisting`) |
| `LegacyHitSoundType.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L347) |
| `LegacyMods.cs` | [osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L230) |
| `LegacySampleBank.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L195)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L17) |

## osu/osu.Game/Beatmaps/Timing

| Lazer file | Ported to |
|---|---|
| `BreakPeriod.cs` | [osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L17) (`MIN_BREAK_DURATION`) |

## osu/osu.Game/Collections

| Lazer file | Ported to |
|---|---|
| `BeatmapCollection.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L140)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1404) (`ID`) |
| `DeleteCollectionDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L730) |
| `DrawableCollectionList.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L119) |
| `DrawableCollectionListItem.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L41) (`ItemTextBox`, `MatchingFilter`, `button_width`, `item_height`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L362) (`DeleteButton`) |
| `ManageCollectionsDialog.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L47) (`PopOut`, `enter_duration`) |

## osu/osu.Game/Configuration

| Lazer file | Ported to |
|---|---|
| `BackgroundSource.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L301) |
| `HUDVisibilityMode.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L289)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L569) |
| `OsuConfigManager.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L1880) (`InitialiseDefaults`)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L39)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L21)<br>[osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L145) (`InitialiseDefaults`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L213) (`InitialiseDefaults`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L37)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1195) |
| `RandomSelectAlgorithm.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L279)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L1515) (`Random`) |
| `ReleaseStream.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L291)<br>[osu-update/src/release.rs](../crates/osu-update/src/release.rs#L39) |
| `ScalingMode.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2539) (`Gameplay`)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L283)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L259)<br>[osu-lazer/src/screen_scaling.rs](../crates/osu-lazer/src/screen_scaling.rs#L1) |
| `ScreenshotFormat.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L293) |
| `SeasonalBackgroundMode.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L303) |
| `ToolbarClockDisplayMode.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L38) |

## osu/osu.Game/Extensions

| Lazer file | Ported to |
|---|---|
| `LanguageExtensions.cs` | [osu-lazer/src/lang.rs](../crates/osu-lazer/src/lang.rs#L54) (`TryParseCultureCode`) |

## osu/osu.Game/Graphics

| Lazer file | Ported to |
|---|---|
| `HSPAColour.cs` | [osu-app/src/legacy/mod.rs](../crates/osu-app/src/legacy/mod.rs#L230) (`ToColor4`)<br>[osu-lazer/src/argon/colour.rs](../crates/osu-lazer/src/argon/colour.rs#L60) (`ToColor4`) |
| `OsuColour.cs` | [osu-app/src/firstrun.rs](../crates/osu-app/src/firstrun.rs#L26) (`Pink`)<br>[osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L78) (`Blue0`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L796) (`ForHitResult`)<br>[osu-lazer/src/colour.rs](../crates/osu-lazer/src/colour.rs#L43) (`GreySeaFoam`, `GreySeaFoamDark`, `GreySeaFoamDarker`, `Red`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L22) (`ForModType`, `Orange0`, `Orange1`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L422) (`Yellow`)<br>[osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L34) (`ForRank`)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L42) (`ForRank`)<br>[osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L120) (`Blue`, `ForStarDifficulty`, `ForStarDifficultyText`, `STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF`, `STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF`)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L82) (`ForBeatmapSetOnlineStatus`) |
| `OsuIcon.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L57) (`Settings`)<br>[osu-ui/src/icons.rs](../crates/osu-ui/src/icons.rs#L71) (`OsuIconStore`) |
| `ParticleExplosion.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L247)<br>[osu-lazer/src/legacy/judgement.rs](../crates/osu-lazer/src/legacy/judgement.rs#L47) (`ParticlePart`, `Restart`) |
| `ParticleSpewer.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L83)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L38) (`FallingParticle`, `ParticleSpewerDrawNode`, `Update`)<br>[osu-lazer/src/star_fountain.rs](../crates/osu-lazer/src/star_fountain.rs#L129) |
| `ScreenshotManager.cs` | [osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L46) (`cs`, `getWritableStream`) |

## osu/osu.Game/Graphics/Backgrounds

| Lazer file | Ported to |
|---|---|
| `Background.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L447) (`BlurTo`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L46) (`BlurTo`, `blurSigma`, `calculateBlurDownscale`)<br>[osu-render/tests/it/pictures.rs](../crates/osu-render/tests/it/pictures.rs#L142) (`BlurTo`) |
| `SkinBackground.cs` | [osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L122) (`Equals`) |
| `Triangles.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L360)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L198) (`CreateTriangle`, `Reset`, `TrianglesDrawNode`, `Update`, `getRandomPosition`) |
| `TrianglesV2.cs` | [osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L403) (`LoadComplete`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L972)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L122) (`CreateTriangle`, `Reset`, `TrianglesDrawNode`, `Update`, `addTriangles`, `createTriangle`) |

## osu/osu.Game/Graphics/Carousel

| Lazer file | Ported to |
|---|---|
| `Carousel.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L143) (`Activate`, `CurrentSelection`, `OnPressed`, `ScrollToSelection`, `Selection`, `Update`, ...)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L872) (`OnKeyDown`)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L11) (`offsetX`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L22) (`ScrollContainer`, `offsetX`) |
| `CarouselItem.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L60) |

## osu/osu.Game/Graphics/Containers

| Lazer file | Ported to |
|---|---|
| `BeatSyncedContainer.cs` | [osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L41) (`Update`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L101) (`Update`)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L76) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L231) (`Update`)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L34) |
| `HoldToConfirmContainer.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L11) (`AbortConfirm`, `BeginConfirm`)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L486) (`AbortConfirm`, `BeginConfirm`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L229) (`BeginConfirm`) |
| `OsuClickableContainer.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L447) (`load`) |
| `OsuFocusedOverlayContainer.cs` | [osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L356) (`OnPressed`) |
| `OsuHoverContainer.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L441) (`fadeIn`, `fadeOut`) |
| `OsuTextFlowContainer.cs` | [osu-ui/src/textflow.rs](../crates/osu-ui/src/textflow.rs#L128) (`AddArbitraryDrawable`, `ArbitraryDrawableWrapper`) |
| `ParallaxContainer.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L455) (`Update`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L347) (`Update`) |
| `ScalingContainer.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L495) (`updateSize`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L1447)<br>[osu-lazer/src/screen_scaling.rs](../crates/osu-lazer/src/screen_scaling.rs#L134) (`updateSize`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L73)<br>[osu-lazer/src/ui_scale.rs](../crates/osu-lazer/src/ui_scale.rs#L1) (`ScalingDrawSizePreservingFillContainer`)<br>[osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L129) |
| `SectionsContainer.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L514) (`ScrollTo`, `Update`) |
| `ShakeContainer.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L87) (`ShakeDuration`) |
| `ShearAligningWrapper.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L398) (`Update`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L203) (`Update`) |
| `UprightAspectMaintainingContainer.cs` | [osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L149) (`keepUprightAndUnstretched`) |
| `UserDimContainer.cs` | [osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L5) (`BACKGROUND_FADE_DURATION`, `BREAK_LIGHTEN_AMOUNT`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L370)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L43) |
| `WaveContainer.cs` | [osu-lazer/src/drawer.rs](../crates/osu-lazer/src/drawer.rs#L19) (`SHADOW_OPACITY`) |

## osu/osu.Game/Graphics/Cursor

| Lazer file | Ported to |
|---|---|
| `MenuCursorContainer.cs` | [osu-app/src/hub.rs](../crates/osu-app/src/hub.rs#L180)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L70) (`Cursor`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L690) (`Cursor`)<br>[osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1146) (`cs`)<br>[osu-app/src/menu_cursor.rs](../crates/osu-app/src/menu_cursor.rs#L19)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L15) (`OnMouseMove`, `playTapSample`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1193) (`Cursor`) |
| `OsuTooltipContainer.cs` | [osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L59)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L21) (`OsuTooltip`)<br>[osu-lazer/tests/it/tooltip.rs](../crates/osu-lazer/tests/it/tooltip.rs#L6) (`OsuTooltip`)<br>[osu-ui/src/tooltip.rs](../crates/osu-ui/src/tooltip.rs#L195) (`AppearDelay`) |

## osu/osu.Game/Graphics/Sprites

| Lazer file | Ported to |
|---|---|
| `GlowingDrawable.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L397)<br>[osu-ui/src/tree.rs](../crates/osu-ui/src/tree.rs#L1785) (`ComputeScreenSpaceDrawQuad`) |
| `OsuSpriteText.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L312) |

## osu/osu.Game/Graphics/UserInterface

| Lazer file | Ported to |
|---|---|
| `DialogButton.cs` | [osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L138) (`LoadComplete`, `OnClick`, `selectionChanged`, `updateColour`) |
| `DrawableOsuMenuItem.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L76) (`updateState`) |
| `FPSCounter.cs` | [osu-app/src/fps_view.rs](../crates/osu-app/src/fps_view.rs#L100) (`cs`)<br>[osu-lazer/src/fps_counter.rs](../crates/osu-lazer/src/fps_counter.rs#L20) (`Update`, `idle_background_alpha`, `min_time_between_updates`, `spike_time_ms`)<br>[osu-lazer/tests/it/fps_counter.rs](../crates/osu-lazer/tests/it/fps_counter.rs#L3) (`Update`) |
| `FPSCounterTooltip.cs` | [osu-app/src/overlay.rs](../crates/osu-app/src/overlay.rs#L367) (`Update`) |
| `FocusedTextBox.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L312)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L2048) (`OnPressed`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L386) (`OnPressed`) |
| `HotkeyDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L979) |
| `HoverClickSounds.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L139) (`OnClick`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L463) (`OnClick`) |
| `HoverSampleDebounceComponent.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L130) (`OnHover`) |
| `HoverSampleSet.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L17) |
| `HoverSounds.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L89) (`PlayHoverSample`, `load`)<br>[osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L681)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L445) (`OnHover`) |
| `IconButton.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L999) |
| `LoadingLayer.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L1083) |
| `MenuItemType.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L22) |
| `Nub.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L356) |
| `OsuButton.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L521)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L316) |
| `OsuContextMenu.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L85) |
| `OsuDropdown.cs` | [osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L49) |
| `OsuMenu.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L89) |
| `OsuMenuItemSpacer.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L61) |
| `OsuSliderBar.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L527) (`DisplayAsPercentage`, `TooltipText`)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L818) (`TooltipText`) |
| `OsuTextBox.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L234)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L28) (`LeftRightPadding`, `OnFocus`, `OnFocusLost`, `PlayFeedbackSample`, `sampleLastPlaybackTime`)<br>[osu-lazer/src/text_edit.rs](../crates/osu-lazer/src/text_edit.rs#L122) (`FeedbackSampleType`, `LengthLimit`, `NotifyInputError`, `OnCaretMoved`, `OnTextCommitted`, `OnUserTextRemoved`, ...) |
| `RollingCounter.cs` | [osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L28) |
| `RoundedSliderBar.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L517) |
| `ScoreCounter.cs` | [osu-lazer/src/hud/counters.rs](../crates/osu-lazer/src/hud/counters.rs#L69) |
| `SearchTextBox.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L411) (`Current`) |
| `SegmentedGraph.cs` | [osu-ui/src/emit.rs](../crates/osu-ui/src/emit.rs#L556)<br>[osu-ui/src/segmented.rs](../crates/osu-ui/src/segmented.rs#L11) (`SegmentInfo`, `recalculateTiers`) |
| `ShearedButton.cs` | [osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L190)<br>[osu-lazer/src/mod_select/sheared_button.rs](../crates/osu-lazer/src/mod_select/sheared_button.rs#L15) (`CORNER_RADIUS`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L29) (`CORNER_RADIUS`) |
| `ShearedFilterTextBox.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1580) |
| `ShearedNub.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L31) (`CORNER_RADIUS`, `HEIGHT`, `updateDisplay`) |
| `ShearedRangeSlider.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1218) (`cs`) |
| `ShearedSliderBar.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1080) (`Update`, `UpdateAfterChildren`, `updateGlow`) |
| `ShearedToggleButton.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L120) (`LoadComplete`, `UpdateActiveState`) |
| `TernaryState.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L30) |

## osu/osu.Game/Graphics/UserInterfaceV2

| Lazer file | Ported to |
|---|---|
| `FormCheckBox.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L446) |
| `FormControlBackground.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L162) (`updateStyle`) |
| `FormFieldCaption.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L232) (`updateDisplay`) |
| `FormSliderBar.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L589) |
| `LabelledDrawable.cs` | [osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L33) (`CORNER_RADIUS`) |
| `LabelledTextBox.cs` | [osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L91) |
| `OsuPopover.cs` | [osu-lazer/src/popover.rs](../crates/osu-lazer/src/popover.rs#L17) (`PopIn`, `PopOut`, `fade_duration`, `scale_duration`) |
| `ShearedDropdown.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L289) |
| `SwitchButton.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L295) (`updateState`) |

## osu/osu.Game/IO

| Lazer file | Ported to |
|---|---|
| `LineBufferedReader.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L415) |

## osu/osu.Game/IO/Legacy

| Lazer file | Ported to |
|---|---|
| `SerializationReader.cs` | [osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L316) (`ReadByteArray`, `ReadString`) |

## osu/osu.Game/Input

| Lazer file | Ported to |
|---|---|
| `ConfineMouseTracker.cs` | [osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L850) (`updateConfineMode`) |
| `OsuConfineMouseMode.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L305) |

## osu/osu.Game/Input/Bindings

| Lazer file | Ported to |
|---|---|
| `GlobalActionContainer.cs` | [osu-app/src/keys.rs](../crates/osu-app/src/keys.rs#L253) (`globalKeyBindings`)<br>[osu-lazer/src/actions.rs](../crates/osu-lazer/src/actions.rs#L60) (`Prioritised`, `songSelectKeyBindings`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L797) (`songSelectKeyBindings`) |

## osu/osu.Game/Localisation

| Lazer file | Ported to |
|---|---|
| `CommonStrings.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L134) (`ItemsCount`) |
| `DeleteConfirmationContentStrings.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L84) |
| `GeneralSettingsStrings.cs` | [osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L31) (`CheckingForUpdates`, `RunningLatestRelease`) |
| `MaintenanceSettingsStrings.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L499) (`AllOffsetsReset`, `DeletedAllModPresets`, `NoVideosFoundToDelete`, `RestoredAllDeletedModPresets`) |
| `ModSelectOverlayStrings.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L337) (`UnrankedExplanation`) |
| `NotificationsStrings.cs` | [osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L190) (`ScreenshotSaved`)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L27) (`DownloadingUpdate`, `UpdateReadyToInstall`)<br>[osu-lazer/tests/it/notification_toast.rs](../crates/osu-lazer/tests/it/notification_toast.rs#L30) (`ScreenshotSaved`) |
| `RulesetSettingsStrings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L423) (`HitAnimationsOsuTooltip`) |

## osu/osu.Game/Online

| Lazer file | Ported to |
|---|---|
| `DownloadState.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L90) |

## osu/osu.Game/Online/API

| Lazer file | Ported to |
|---|---|
| `APIMod.cs` | [osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L106) (`ToMod`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L43) |

## osu/osu.Game/Online/Chat

| Lazer file | Ported to |
|---|---|
| `DrawableLinkCompiler.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L418) (`cs`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L315) (`cs`) |

## osu/osu.Game/Online/Leaderboards

| Lazer file | Ported to |
|---|---|
| `DrawableRank.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L47) (`GetRankLetterColour`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L43) (`GetRankLetter`)<br>[osu-lazer/src/song_select/grouping.rs](../crates/osu-lazer/src/song_select/grouping.rs#L53) (`GetRankLetter`)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L55) (`GetRankLetterColour`) |
| `LeaderboardSortMode.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L92) |

## osu/osu.Game/Online/Placeholders

| Lazer file | Ported to |
|---|---|
| `MessagePlaceholder.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L679) |

## osu/osu.Game/Overlays

| Lazer file | Ported to |
|---|---|
| `BeatmapListingOverlay.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L230) |
| `DialogOverlay.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L604) (`PopIn`)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L628)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L33) (`OnPressed`, `Push`, `closeOnMouseUp`, `cs`)<br>[osu-lazer/tests/it/dialog_behaviour.rs](../crates/osu-lazer/tests/it/dialog_behaviour.rs#L50) (`cs`) |
| `HoldToConfirmOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2255) (`audioVolume`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1106) |
| `MarqueeContainer.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L295) (`UpdateAfterChildren`) |
| `MusicController.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L75) (`NextTrack`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L202) (`Duck`, `DuckMomentarily`) |
| `NotificationOverlay.cs` | [osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L451)<br>[osu-lazer/src/changelog.rs](../crates/osu-lazer/src/changelog.rs#L91) (`load`)<br>[osu-lazer/src/drawer.rs](../crates/osu-lazer/src/drawer.rs#L17) (`TRANSITION_LENGTH`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L41) (`TRANSITION_LENGTH`, `WIDTH`)<br>[osu-lazer/src/notification/panel.rs](../crates/osu-lazer/src/notification/panel.rs#L39) (`load`) |
| `NotificationOverlayToastTray.cs` | [osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L48) (`Post`, `load`)<br>[osu-lazer/tests/it/notification.rs](../crates/osu-lazer/tests/it/notification.rs#L221) (`forwardNotification`) |
| `OverlayColourProvider.cs` | [osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L36) |
| `OverlayColourScheme.cs` | [osu-lazer/src/changelog.rs](../crates/osu-lazer/src/changelog.rs#L25) (`Purple`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L46) (`Green`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L57) (`Purple`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L63) (`Aquamarine`) |
| `RevertToDefaultButton.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L803) |
| `SettingsOverlay.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L409) (`ShowAtControl`) |
| `SettingsPanel.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L233) (`CONTENT_MARGINS`)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L270) (`CONTENT_PADDING`)<br>[osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L225) (`PopInSampleName`, `cs`) |
| `SettingsSearchTextBox.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L166) |
| `SettingsToolboxGroup.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L25) |
| `VolumeOverlay.cs` | [osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L1577) (`IsMuted`)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L32) (`Adjust`, `Show`, `offset`, `schedulePopOut`) |

## osu/osu.Game/Overlays/BeatmapListing

| Lazer file | Ported to |
|---|---|
| `SearchCategory.cs` | [osu-mirror/src/lib.rs](../crates/osu-mirror/src/lib.rs#L123) (`Any`) |

## osu/osu.Game/Overlays/Dialog

| Lazer file | Ported to |
|---|---|
| `PopupDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L27) (`ENTER_DURATION`, `PopIn`, `PopOut`) |
| `PopupDialogDangerousButton.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L454) (`DangerousConfirmContainer`, `cs`, `load`)<br>[osu-lazer/tests/it/dialog_behaviour.rs](../crates/osu-lazer/tests/it/dialog_behaviour.rs#L78) (`DangerousConfirmContainer`, `cs`) |

## osu/osu.Game/Overlays/Mods

| Lazer file | Ported to |
|---|---|
| `BeatmapAttributeTooltip.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L221) (`SetContent`, `updateDisplay`) |
| `ModCustomisationPanel.cs` | [osu-lazer/tests/it/mod_select_panel.rs](../crates/osu-lazer/tests/it/mod_select_panel.rs#L3) (`updateMods`) |
| `ModPanel.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1750) (`FilterTerms`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L393) (`updateFilterState`) |
| `ModPresetPanel.cs` | [osu-lazer/src/mod_select/preset_column.rs](../crates/osu-lazer/src/mod_select/preset_column.rs#L102) (`cs`)<br>[osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L29) (`FilterTerms`, `updateActiveState`) |
| `ModPresetRow.cs` | [osu-lazer/src/mod_select/preset_tooltip.rs](../crates/osu-lazer/src/mod_select/preset_tooltip.rs#L22) |
| `ModPresetTooltip.cs` | [osu-lazer/src/mod_select/preset_tooltip.rs](../crates/osu-lazer/src/mod_select/preset_tooltip.rs#L103) (`SetContent`) |
| `ModSelectColumn.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L877) (`ReceivePositionalInputAtSubTree`, `cs`)<br>[osu-lazer/src/mod_select/preset_column.rs](../crates/osu-lazer/src/mod_select/preset_column.rs#L21) (`WIDTH`) |
| `ModSelectOverlay.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L52) (`OnKeyDown`, `cs`, `distance`, `preselectMod`, `setTextBoxFocus`, `textSearchStartsActive`) |
| `ModSelectPanel.cs` | [osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L15) (`CORNER_RADIUS`, `UpdateState`) |
| `RankingInformationDisplay.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L205) (`EffectCounter`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L417) (`HEIGHT`) |
| `ShearedOverlayContainer.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L48) (`PADDING`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L465) (`PopIn`, `PopOut`) |
| `UserModSelectOverlay.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L336) (`ComputeNewModsFromSelection`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L719) (`OnPressed`) |

## osu/osu.Game/Overlays/Mods/Input

| Lazer file | Ported to |
|---|---|
| `ClassicModHotkeyHandler.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1776) (`HandleModHotkeyPressed`, `mod_type_lookup`) |
| `ModSelectHotkeyStyle.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L285)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L295) (`Classic`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L257) |
| `SequentialModHotkeyHandler.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1766) (`Create`, `HandleModHotkeyPressed`) |

## osu/osu.Game/Overlays/Notifications

| Lazer file | Ported to |
|---|---|
| `Notification.cs` | [osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L44) (`CORNER_RADIUS`) |

## osu/osu.Game/Overlays/OSD

| Lazer file | Ported to |
|---|---|
| `SpeedChangeToast.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L586) |

## osu/osu.Game/Overlays/Settings

| Lazer file | Ported to |
|---|---|
| `MultiplierSettingsSlider.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1392) |
| `RulesetSettingsSubsection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L83) (`CreateHeader`) |
| `SettingsButton.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L229) |
| `SettingsButtonV2.cs` | [osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L265) |
| `SettingsEnumDropdown.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1417) |
| `SettingsItemV2.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L348) |
| `SettingsNumberBox.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1492) |
| `SettingsSection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L47) |
| `SettingsSubsection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L79) |
| `SidebarIconButton.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L891) (`load`) |

## osu/osu.Game/Overlays/Settings/Sections/Audio

| Lazer file | Ported to |
|---|---|
| `AudioDevicesSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L343) (`updateItems`) |

## osu/osu.Game/Overlays/Settings/Sections/Gameplay

| Lazer file | Ported to |
|---|---|
| `BeatmapSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L1067) |

## osu/osu.Game/Overlays/Settings/Sections/General

| Lazer file | Ported to |
|---|---|
| `InstallationSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L213) |
| `LanguageSettings.cs` | [osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L565)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L194) |
| `UpdateSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L199) |

## osu/osu.Game/Overlays/Settings/Sections/Graphics

| Lazer file | Ported to |
|---|---|
| `LayoutSettings.cs` | [osu-app/src/game.rs](../crates/osu-app/src/game.rs#L180)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L35) (`bindPreviewEvent`, `updateScalingModeVisibility`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L186) (`updateScalingModeVisibility`)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L475) |
| `VideoSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L225) |

## osu/osu.Game/Overlays/Settings/Sections/Input

| Lazer file | Ported to |
|---|---|
| `KeyBindingConflictPopover.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L242) |
| `KeyBindingPanel.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L128) (`CreateSections`) |
| `KeyBindingRow.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L33) (`KeyBindingConflictInfo`) |
| `MouseSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L471) (`LoadComplete`, `updateConfineMouseModeSettingVisibility`) |
| `VariantBindingsSubsection.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L132) |

## osu/osu.Game/Overlays/Settings/Sections/Maintenance

| Lazer file | Ported to |
|---|---|
| `CollectionsSettings.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L367) (`deleteAllCollections`) |
| `MassDeleteConfirmationDialog.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L704) |
| `ModPresetSettings.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L387) (`deleteAllModPresets`, `undeleteModPresets`) |

## osu/osu.Game/Overlays/Toolbar

| Lazer file | Ported to |
|---|---|
| `AnalogClockDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L950) (`UpdateDisplay`) |
| `DigitalClockDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L932) (`UpdateDisplay`) |
| `Toolbar.cs` | [osu-app/src/lazer_toolbar.rs](../crates/osu-app/src/lazer_toolbar.rs#L166) (`PopIn`)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L31) (`HEIGHT`, `PopIn`, `PopOut`, `transition_time`) |
| `ToolbarButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L33) (`PADDING`) |
| `ToolbarClock.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L48) (`LoadComplete`, `cycleDisplayMode`) |
| `ToolbarMusicButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L592) (`load`) |
| `ToolbarNotificationButton.cs` | [osu-app/src/game.rs](../crates/osu-app/src/game.rs#L1008) |
| `ToolbarUserButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L620) (`load`) |

## osu/osu.Game/Overlays/Volume

| Lazer file | Ported to |
|---|---|
| `MasterVolumeMeter.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L770) (`muteAdjustment`) |
| `MuteButton.cs` | [osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L731) |
| `ScrollAdjustsVolume.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1407)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L238) (`OnScroll`) |
| `VolumeMeter.cs` | [osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L34) (`LABEL_SIZE`, `acceleration_multiplier`, `adjust`, `adjustFromDrag`, `adjust_step`, `max_acceleration`, ...) |

## osu/osu.Game/Rulesets/Difficulty

| Lazer file | Ported to |
|---|---|
| `DifficultyCalculator.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L342) (`Calculate`, `CalculateTimed`) |
| `PerformanceBreakdown.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L82)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L390) |

## osu/osu.Game/Rulesets/Difficulty/Preprocessing

| Lazer file | Ported to |
|---|---|
| `DifficultyHitObject.cs` | [osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L34) (`BaseObject`, `Next`, `Previous`) |

## osu/osu.Game/Rulesets/Difficulty/Skills

| Lazer file | Ported to |
|---|---|
| `HarmonicSkill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L598) (`CountTopWeightedObjectDifficulties`, `DifficultyValue`) |
| `Skill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L207) (`ObjectDifficulties`, `Process`) |
| `VariableLengthStrainSkill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L31) (`CountTopWeightedStrains`, `StrainPeak`) |

## osu/osu.Game/Rulesets/Difficulty/Utils

| Lazer file | Ported to |
|---|---|
| `DiffUtils.cs` | [osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L25) (`BPMToMilliseconds`, `Erf`, `ErfInv`, `Logistic`, `MillisecondsToBPM`, `Norm`, ...) |

## osu/osu.Game/Rulesets/Judgements

| Lazer file | Ported to |
|---|---|
| `DrawableJudgement.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L223)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L505) (`runAnimation`) |
| `Judgement.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L19) (`DEFAULT_MAX_HEALTH_INCREASE`, `HealthIncreaseFor`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1204) (`MinResult`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L169) (`MinResult`) |
| `JudgementResult.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L249) (`GameplayRate`, `TimeOffset`) |

## osu/osu.Game/Rulesets/Mods

| Lazer file | Ported to |
|---|---|
| `MetronomeBeat.cs` | [osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L218) |
| `Mod.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L223) (`Icon`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L146) (`GetSettingTooltipText`, `ResetSettingsToDefaults`, `SettingDescription`, `UsesDefaultConfiguration`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L66) (`AdjustRank`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L104) (`ExtendedIconInformation`, `Ranked`) |
| `ModAccuracyChallenge.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L144)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1562) (`ApplyToScoreProcessor`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L218) (`SettingDescription`) |
| `ModBarrelRoll.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L233) (`SettingDescription`) |
| `ModCinema.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L91) (`ApplyToDrawableRuleset`, `ApplyToPlayer`) |
| `ModDaycore.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L105) (`cs`) |
| `ModDifficultyAdjust.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L74) (`ApplySettings`) |
| `ModDoubleTime.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L26)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L430)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L116) |
| `ModEasy.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L578) (`ApplyToDifficulty`)<br>[osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L60) (`ApplyToDifficulty`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L234) (`IncompatibleMods`) |
| `ModEasyWithExtraLives.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L222) (`Retries`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L405) (`PerformFail`, `Retries`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L510) (`Retries`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L210) (`SettingDescription`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L139) (`Retries`) |
| `ModExtensions.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L70) (`AsOrdered`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L93) (`AsOrdered`) |
| `ModFailCondition.cs` | [osu-app/src/args.rs](../crates/osu-app/src/args.rs#L136)<br>[osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L52) (`Restart`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L22) (`RestartOnFail`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L136) (`Restart`) |
| `ModFlashlight.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L522) (`Flashlight`)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L18) (`BreakTimeScale`, `GetComboScaleFor`) |
| `ModHalfTime.cs` | [osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L368) (`SpeedChange`) |
| `ModHardRock.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L67) (`ApplyToDifficulty`) |
| `ModHidden.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L101) (`cs`) |
| `ModMuted.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L253) (`GetSettingTooltipText`) |
| `ModNightcore.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L66) (`cs`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L775) |
| `ModNoFail.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L408) (`PerformFail`) |
| `ModPerfect.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L95) |
| `ModPreset.cs` | [osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L19) (`Mods`) |
| `ModRateAdjust.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L191) (`SettingDescription`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L128) (`ExtendedIconInformation`) |
| `ModSuddenDeath.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L91) |
| `ModTimeRamp.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L244) (`ApplyToRate`, `SettingDescription`) |
| `ModType.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L10) (`Humanize`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L81) |
| `ModWithVisibilityAdjustment.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L658)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L190)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L102) (`FirstObject`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L153) (`FirstObject`) |

## osu/osu.Game/Rulesets/Objects

| Lazer file | Ported to |
|---|---|
| `HitObject.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L601) (`Position`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L482) (`ApplyDefaults`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L287) (`Samples`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L456) (`CreateHitSampleInfo`, `CreateSlidingSamples`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L108) (`MaximumJudgementOffset`, `StartTime`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L23) (`StartTime`) |
| `PathControlPoint.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L116) (`Position`)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L25) |
| `SliderEventGenerator.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L663) (`Generate`) |
| `SliderPath.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L146) (`PositionAt`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L830)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L39) |

## osu/osu.Game/Rulesets/Objects/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableHitObject.cs` | [osu-app/src/legacy/mod.rs](../crates/osu-app/src/legacy/mod.rs#L215) (`UpdateComboColour`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L229) (`UpdateComboColour`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L420) (`updateState`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L27) (`CalculateSamplePlaybackBalance`, `MINIMUM_SAMPLE_VOLUME`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L159) (`CalculateSamplePlaybackBalance`, `updateState`)<br>[osu-core/src/golden.rs](../crates/osu-core/src/golden.rs#L167) (`MINIMUM_SAMPLE_VOLUME`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1528) (`ApplyResult`, `UpdateState`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L254) (`ApplyResult`, `HitStateUpdateTime`, `UpdateInitialTransforms`, `UpdateResult`, `UpdateState`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L227) (`OnApply`)<br>[osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L213) (`OnApply`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L48) (`UpdateInitialTransforms`, `UpdateState`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L162) (`ApplyResult`, `HitStateUpdateTime`, `LoadComplete`, `Update`, `UpdateAfterChildren`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L151) (`HitStateUpdateTime`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L63) (`Apply`, `ApplyResult`, `HitStateUpdateTime`, `OnApply`, `OnFree`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L53) (`OnApply`) |

## osu/osu.Game/Rulesets/Objects/Legacy

| Lazer file | Ported to |
|---|---|
| `ConvertHitObjectParser.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L513) (`Parse`, `convertPathString`, `convertPathType`, `convertPoints`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L353) (`SampleBankInfo`, `convertSoundType`, `readCustomSampleBanks`) |
| `ConvertSlider.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L39) (`Distance`, `NodeSamples`, `Velocity`, `base_scoring_distance`) |
| `LegacyRulesetExtensions.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L377) (`GetPrecisionAdjustedBeatLength`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L109) (`CalculateScaleFromCircleSize`)<br>[osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L11) (`CalculateDifficultyPeppyStars`) |

## osu/osu.Game/Rulesets/Objects/Pooling

| Lazer file | Ported to |
|---|---|
| `PooledDrawableWithLifetimeContainer.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L664) (`CheckChildrenLife`) |

## osu/osu.Game/Rulesets/Objects/Types

| Lazer file | Ported to |
|---|---|
| `IHasComboInformation.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L102) (`NewCombo`) |
| `PathType.cs` | [osu-core/src/path.rs](../crates/osu-core/src/path.rs#L13) |

## osu/osu.Game/Rulesets/Replays

| Lazer file | Ported to |
|---|---|
| `AutoGenerator.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L13) (`KEY_UP_DELAY`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L33) (`KEY_UP_DELAY`) |
| `FramedReplayInputHandler.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L151) (`SetFrameFromTime`) |

## osu/osu.Game/Rulesets/Scoring

| Lazer file | Ported to |
|---|---|
| `DrainingHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L13) (`ApplyBeatmap`, `ComputeDrainRate`, `Update`, `min_health_target`, `minimum_health_error`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L781) (`Update`) |
| `HealthProcessor.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L120) (`Health`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L517) (`ApplyResultInternal`, `TriggerFailure`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L475) (`Health`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L258) (`Health`) |
| `HitEvent.cs` | [osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L11)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L91) |
| `HitEventExtensions.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L548) (`CalculateUnstableRate`)<br>[osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L181) (`AffectsUnstableRate`, `CalculateAverageHitError`, `CalculateMedianHitError`, `CalculateUnstableRate`) |
| `HitResult.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L71)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L786) (`GetDescription`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L9)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L26)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L43) (`GetDescription`, `IsHit`, `IsTick`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L132) (`Great`) |
| `HitWindows.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L99) (`WindowFor`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L27) (`CanBeHit`, `ResultFor`)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L41) (`ResultFor`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L58) (`ResultFor`)<br>[osu-lazer/tests/it/circle_states.rs](../crates/osu-lazer/tests/it/circle_states.rs#L43) (`ResultFor`) |
| `JudgementProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L440) (`SimulateAutoplay`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L280) (`EnumerateHitObjects`, `SimulateAutoplay`) |
| `LegacyDrainingHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L82) (`ComputeDrainRate`, `GetHealthIncreaseFor`, `HpMultiplierNormal`) |
| `ScoreMultiplierCalculator.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L369) (`CalculateFor`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L375) (`CalculateFor`) |
| `ScoreProcessor.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L118) (`TotalScore`)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L89) (`RankFromScore`)<br>[osu-app/src/screens.rs](../crates/osu-app/src/screens.rs#L238) (`RankFromScore`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L153) (`Accuracy`, `ApplyResultInternal`, `COMBO_EXPONENT`, `Combo`, `GetBaseScoreForResult`, `GetBonusScoreChange`, ...)<br>[osu-lazer/src/hud/feed.rs](../crates/osu-lazer/src/hud/feed.rs#L172) (`HighestCombo`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L53) (`AccuracyCutoffFromRank`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L464) (`Accuracy`) |

## osu/osu.Game/Rulesets/Scoring/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyScoreAttributes.cs` | [osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L118) (`ComboScore`) |

## osu/osu.Game/Rulesets/UI

| Lazer file | Ported to |
|---|---|
| `DrawableRuleset.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1019) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1204)<br>[osu-app/src/offscreen.rs](../crates/osu-app/src/offscreen.rs#L66) (`GameplayStartTime`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L203)<br>[osu-app/src/sounds/player.rs](../crates/osu-app/src/sounds/player.rs#L139)<br>[osu-app/tests/it/resume_input.rs](../crates/osu-app/tests/it/resume_input.rs#L114) (`cs`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L289) (`GameplayStartTime`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L261) (`GameplayStartTime`) |
| `FrameStabilityContainer.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L359)<br>[osu-app/src/timed.rs](../crates/osu-app/src/timed.rs#L214) (`UpdateSubTree`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L256) (`applyFrameStability`, `updateClock`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L16) (`applyFrameStability`, `updateClock`)<br>[osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L249) (`applyFrameStability`) |
| `GameplayCursorContainer.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L25) |
| `HitObjectContainer.cs` | [osu-lazer/src/hit_object_order.rs](../crates/osu-lazer/src/hit_object_order.rs#L22) (`Compare`) |
| `JudgementPooler.cs` | [osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L378) (`DrawableJudgementPool`) |
| `ModIcon.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L1148) (`updateExtendedInformation`)<br>[osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L276) (`updateExtendedInformation`)<br>[osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L145) (`load`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L36) (`MOD_ICON_SIZE`) |
| `ModSwitchTiny.cs` | [osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L401) (`updateExtendedInformation`) |
| `ModTooltip.cs` | [osu-lazer/src/song_select/footer_tooltips.rs](../crates/osu-lazer/src/song_select/footer_tooltips.rs#L71) (`SetContent`) |
| `Playfield.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L693) (`Cursor`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L143) (`DisplayJudgements`) |
| `PlayfieldBorder.cs` | [osu-lazer/src/playfield/border.rs](../crates/osu-lazer/src/playfield/border.rs#L69) (`updateStyle`) |
| `PlayfieldBorderStyle.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L281) |
| `ReplayRecorder.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L172) (`RecordFrame`) |
| `RulesetInputManager.cs` | [osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L360) (`cs`) |

## osu/osu.Game/Scoring

| Lazer file | Ported to |
|---|---|
| `HitResultDisplayStatistic.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L240) |
| `Score.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L165) (`Files`)<br>[osu-lazer/tests/it/song_select_score_rows.rs](../crates/osu-lazer/tests/it/song_select_score_rows.rs#L148) (`IsPerfect`) |
| `ScoreInfo.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L210) (`HitEvents`)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L915) (`HitEvents`)<br>[osu-app/src/lazer_scores.rs](../crates/osu-app/src/lazer_scores.rs#L7)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L57) (`HitEvents`)<br>[osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L258) (`HitEvents`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L165)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L936)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L36) (`LegacyTotalScore`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L466) (`LegacyTotalScore`) |
| `ScoreInfoExtensions.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L275) (`GetDisplayScore`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L295) (`GetDisplayScore`, `convertStandardisedToClassic`, `getDisplayScore`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L242) (`convertStandardisedToClassic`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L216) (`GetMaximumAchievableCombo`, `GetStatisticsForDisplay`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L106) (`IsPerfect`, `OrderByCriteria`) |
| `ScoreManager.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1135) (`GetBindableTotalScore`)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L426) (`Delete`) |
| `ScoreRank.cs` | [osu-app/src/lazer_scores.rs](../crates/osu-app/src/lazer_scores.rs#L55)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L13)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L331) |

## osu/osu.Game/Scoring/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyReplaySoloScoreInfo.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L120) (`FromScore`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L72) |
| `LegacyScoreDecoder.cs` | [osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L209) (`Parse`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L352) (`Parse`, `readCompressedData`, `readLegacyReplay`) |
| `LegacyScoreEncoder.cs` | [osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L7)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L516) (`Encode`, `compress`, `replayStringContent`) |

## osu/osu.Game/Screens

| Lazer file | Ported to |
|---|---|
| `Loader.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L313) (`getIntroSequence`) |
| `OsuScreen.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L756) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L469) (`OnExiting`)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L503) (`cs`)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L264) (`cs`)<br>[osu-lazer/tests/it/player_loader_slice.rs](../crates/osu-lazer/tests/it/player_loader_slice.rs#L533) (`OnExiting`)<br>[osu-lazer/tests/it/results_slice.rs](../crates/osu-lazer/tests/it/results_slice.rs#L379) (`OnExiting`) |

## osu/osu.Game/Screens/Backgrounds

| Lazer file | Ported to |
|---|---|
| `BackgroundScreenBeatmap.cs` | [osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L30) (`cs`) |
| `BackgroundScreenDefault.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1112) (`LoadComplete`)<br>[osu-app/src/menu_bg.rs](../crates/osu-app/src/menu_bg.rs#L153) (`Next`)<br>[osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L11) (`Next`, `background_count`, `createBackground`, `displayNext`, `getBackgroundTextureName`) |

## osu/osu.Game/Screens/Footer

| Lazer file | Ported to |
|---|---|
| `ScreenBackButton.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L45) (`BUTTON_WIDTH`) |
| `ScreenFooter.cs` | [osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L401) (`UpdateSubTreeMasking`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L31) (`HEIGHT`, `PopOut`, `RegisterActiveOverlayContainer`, `UpdateSubTreeMasking`, `clearActiveOverlayContainer`, `delay_per_button`, ...)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L29) (`HEIGHT`) |
| `ScreenFooterButton.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L35) (`AppearFromBottom`, `CORNER_RADIUS`, `DisappearToBottom`, `OnClick`, `UpdateDisplay`) |

## osu/osu.Game/Screens/Menu

| Lazer file | Ported to |
|---|---|
| `ButtonArea.cs` | [osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L537) (`ButtonSystemState`) |
| `ButtonSystem.cs` | [osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L375) (`OnKeyDown`, `OnPressed`, `SetOsuLogo`, `StopSamplePlayback`, `goBack`, `onOsuLogo`, ...) |
| `HoldToExitGameOverlay.cs` | [osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L174) (`Abort`, `OnPressed`, `OnReleased`) |
| `IntroCircles.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L188) (`load`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1425)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L114) (`LogoArriving`) |
| `IntroScreen.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L183) (`OnResuming`, `StartTrack`, `ensureEventuallyArrivingAtMenu`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L169) (`LoadComplete`, `OnResuming`, `cs`, `load`)<br>[osu-app/tests/it/menu_sounds.rs](../crates/osu-app/tests/it/menu_sounds.rs#L93) (`OnResuming`)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L414) (`cs`)<br>[osu-library/src/lib.rs](../crates/osu-library/src/lib.rs#L466) (`load`) |
| `IntroSequence.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L297)<br>[osu-lazer/src/main_menu/intro_circles.rs](../crates/osu-lazer/src/main_menu/intro_circles.rs#L179) (`Start`) |
| `IntroTriangles.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L624) (`cs`)<br>[osu-lazer/src/main_menu/intro.rs](../crates/osu-lazer/src/main_menu/intro.rs#L356) (`TrianglesIntroSequence`)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L186) |
| `IntroWelcome.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L643) (`LogoArriving`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1434) (`LogoArriving`) |
| `KiaiMenuFountains.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1399) (`Shoot`) |
| `LogoVisualisation.cs` | [osu-lazer/src/main_menu/intro_welcome.rs](../crates/osu-lazer/src/main_menu/intro_welcome.rs#L75)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L115) (`VisualisationDrawNode`, `updateAmplitudes`) |
| `MainMenu.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L477) (`OnExiting`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L716) (`cs`)<br>[osu-app/tests/it/menu_sounds.rs](../crates/osu-app/tests/it/menu_sounds.rs#L111) (`OnExiting`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L210)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L247) (`LogoArriving`, `OnEntering`, `OnSuspending`, `cs`)<br>[osu-lazer/tests/it/main_menu_slice.rs](../crates/osu-lazer/tests/it/main_menu_slice.rs#L286) |
| `MainMenuButton.cs` | [osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L295) (`HandlePositionalInput`, `LoadComplete`, `OnHover`, `OnHoverLost`, `OnNewBeat`, `Update`, ...) |
| `MenuSideFlashes.cs` | [osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L86) (`OnNewBeat`) |
| `MenuTipDisplay.cs` | [osu-lazer/src/main_menu/tips.rs](../crates/osu-lazer/src/main_menu/tips.rs#L106) (`ShowNextTip`) |
| `OsuLogo.cs` | [osu-lazer/src/main_menu/intro_circles.rs](../crates/osu-lazer/src/main_menu/intro_circles.rs#L293) (`PlayIntro`)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L289) (`AppendAnimatingAction`, `HandlePositionalInput`, `OnNewBeat`, `PlayIntro`) |
| `SongTicker.cs` | [osu-lazer/src/main_menu/ticker.rs](../crates/osu-lazer/src/main_menu/ticker.rs#L22) (`show`) |
| `StarFountainSounds.cs` | [osu-lazer/src/star_fountain.rs](../crates/osu-lazer/src/star_fountain.rs#L28) (`shoot_retrigger_delay`) |

## osu/osu.Game/Screens/OnlinePlay/Matchmaking/RankedPlay

| Lazer file | Ported to |
|---|---|
| `ResultsScreen.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L3498) (`OnPressed`)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L876) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L870) (`OnExiting`, `cs`)<br>[osu-app/src/menu_screen/stable_impl.rs](../crates/osu-app/src/menu_screen/stable_impl.rs#L362)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L306) (`OnRetry`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L70)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L41) |

## osu/osu.Game/Screens/Play

| Lazer file | Ported to |
|---|---|
| `ArgonKeyCounter.cs` | [osu-lazer/src/hud/keys.rs](../crates/osu-lazer/src/hud/keys.rs#L14) (`Activate`, `Deactivate`, `load`) |
| `BeatmapMetadataDisplay.cs` | [osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L264) |
| `BreakOverlay.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L281) (`Update`, `updateDisplay`) |
| `BreakTracker.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1791) (`IsBreakTime`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L256) (`updateBreakTime`) |
| `ComboEffects.cs` | [osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L41) (`firstBreakTime`, `onComboChange`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L194)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L255) |
| `FailAnimationContainer.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2365) (`Start`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L381) (`Start`)<br>[osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L24) (`duration`)<br>[osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L704) (`Start`, `Stop`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L155) (`Start`, `Update`, `applyToPlayfield`, `duration`) |
| `FailOverlay.cs` | [osu-app/tests/it/esc_play.rs](../crates/osu-app/tests/it/esc_play.rs#L99)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L264) (`load`) |
| `GameplayMenuOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1862) (`OnPressed`, `updateInfoText`)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L166) (`Handle`, `OnPressed`, `PopIn`, `PopOut`, `updateInfoText`) |
| `GameplayScrollWheelHandling.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L3346) |
| `HUDOverlay.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L959) (`updateVisibility`)<br>[osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L78)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L211) (`cs`, `updateVisibility`) |
| `HotkeyRetryOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1555) (`Action`, `OnPressed`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L487) |
| `KiaiGameplayFountains.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L429) (`Update`) |
| `LocalUserPlayingState.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L973) |
| `MasterGameplayClockContainer.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L131) (`MINIMUM_SKIP_TIME`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L31) |
| `PauseOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2067)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L597) |
| `Player.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1129) (`OnDeactivated`, `Pause`, `PauseCooldownActive`, `PauseCooldownDuration`, `Restart`, `RestartCount`, ...)<br>[osu-app/src/app/restart_tests.rs](../crates/osu-app/src/app/restart_tests.rs#L90) (`PauseCooldownActive`)<br>[osu-app/src/app/resume_tests.rs](../crates/osu-app/src/app/resume_tests.rs#L213) (`Pause`, `PauseCooldownActive`, `cs`, `updatePauseOnFocusLostState`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L19) (`createOverlayComponents`, `cs`)<br>[osu-app/src/game.rs](../crates/osu-app/src/game.rs#L1034)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L813) (`updateGameplayState`)<br>[osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L644)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L689) (`CreateResults`)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L49) (`OnExiting`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L115) (`IsBreakTime`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L352) (`Exit`, `Restart`)<br>[osu-app/src/screens.rs](../crates/osu-app/src/screens.rs#L965) (`RESULTS_DISPLAY_DELAY`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L87) (`Exit`, `Pause`, `Restart`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L654) (`CheckModsAllowFailure`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1554)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L224) (`CheckModsAllowFailure`)<br>[osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L377) (`IsBreakTime`) |
| `PlayerLoader.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L604) (`cs`)<br>[osu-app/src/app/resume_tests.rs](../crates/osu-app/src/app/resume_tests.rs#L1402) (`prepareNewPlayer`)<br>[osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L76) (`ContentIn`)<br>[osu-app/src/game.rs](../crates/osu-app/src/game.rs#L1233) (`OnSuspending`, `cs`, `prepareNewPlayer`)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L442) (`Update`, `cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L908) (`BACKGROUND_BLUR`, `OnExiting`, `OnSuspending`)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L109)<br>[osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L149) (`prepareNewPlayer`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L322) (`OnExiting`, `QuickRestart`, `contentIn`, `prepareNewPlayer`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L139) (`OnExiting`)<br>[osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L791) (`prepareNewPlayer`)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L441) (`contentIn`, `cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L39) |
| `ReplayPlayer.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L765) (`OnPressed`, `SeekInDirection`, `StepFrame`, `load`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L403)<br>[osu-app/src/offscreen.rs](../crates/osu-app/src/offscreen.rs#L96) (`StepFrame`)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L73) (`SeekInDirection`) |
| `ResumeOverlay.cs` | [osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L18) (`TRANSITION_TIME`) |
| `ScrollingMessage.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L79) (`Update`) |
| `SkipOverlay.cs` | [osu-app/src/app/sensitivity.rs](../crates/osu-app/src/app/sensitivity.rs#L554)<br>[osu-app/tests/it/skip_click.rs](../crates/osu-app/tests/it/skip_click.rs#L5) (`Button`)<br>[osu-lazer/src/hud/skip.rs](../crates/osu-lazer/src/hud/skip.rs#L144) (`Update`) |
| `SoloPlayer.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L967) (`cs`) |
| `SquareGraph.cs` | [osu-lazer/src/hud/default_progress.rs](../crates/osu-lazer/src/hud/default_progress.rs#L216) (`Column`, `Progress`, `RecreateGraph`, `recalculateValues`) |

## osu/osu.Game/Screens/Play/Break

| Lazer file | Ported to |
|---|---|
| `BreakArrows.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L355) (`BreakArrows`, `Hide`, `Show`) |

## osu/osu.Game/Screens/Play/HUD

| Lazer file | Ported to |
|---|---|
| `ArgonAccuracyCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L160) |
| `ArgonComboCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L192) |
| `ArgonHealthDisplay.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L231)<br>[osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L81) (`Update`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L489) (`onNewJudgement`)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L185) (`Flash`, `HealthChanged`, `finishMissDisplay`, `triggerMissDisplay`, `updateContentSize`, `updatePathProgress`) |
| `ArgonScoreCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L214) |
| `ArgonSongProgress.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L263) |
| `ArgonSongProgressGraph.cs` | [osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L54) (`Objects`) |
| `ArgonWedgePiece.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L766) |
| `DefaultHealthDisplay.cs` | [osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L320) (`Flash`) |
| `DefaultKeyCounter.cs` | [osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L413) (`load`, `updateGlowSprite`) |
| `DrawableGameplayLeaderboard.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L114) (`cs`, `updateState`) |
| `DrawableGameplayLeaderboardScore.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L153) (`Update`, `load`, `onExpanded`) |
| `FailingLayer.cs` | [osu-lazer/src/hud/failing.rs](../crates/osu-lazer/src/hud/failing.rs#L50) (`updateState`) |
| `GameplayScoreCounter.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L957)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L379) (`load`, `updateDisplayScore`) |
| `HealthDisplay.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L485) (`onNewJudgement`)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L248) (`FinishInitialAnimation`, `startInitialAnimation`)<br>[osu-lazer/src/hud/legacy/health.rs](../crates/osu-lazer/src/hud/legacy/health.rs#L135) (`startInitialAnimation`) |
| `HoldForMenuButton.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L49) (`HoldButton`) |
| `InputTrigger.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L491) (`Activate`) |
| `KeyCounter.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L118) (`Activate`)<br>[osu-lazer/src/hud/textures.rs](../crates/osu-lazer/src/hud/textures.rs#L3) |
| `KeyCounterDisplay.cs` | [osu-lazer/tests/no_alloc/hud.rs](../crates/osu-lazer/tests/no_alloc/hud.rs#L205) (`ConfigVisibility`) |
| `ModDisplay.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L159) (`ShowExtendedInformation`)<br>[osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L196) (`updateDisplay`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L34) (`MOD_ICON_SCALE`) |
| `PerformancePointsCounter.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L448) (`cs`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L552) (`onJudgementChanged`) |
| `ReplayOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1517) (`OnPressed`)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L435) |
| `ReplaySettingsOverlay.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L323) |
| `SongProgressInfo.cs` | [osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L116) (`Update`, `formatTime`) |
| `SpectatorList.cs` | [osu-lazer/src/hud/spectators.rs](../crates/osu-lazer/src/hud/spectators.rs#L44) (`updateAppearance`) |

## osu/osu.Game/Screens/Play/HUD/ArgonHealthDisplayParts

| Lazer file | Ported to |
|---|---|
| `ArgonHealthDisplayBar.cs` | [osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L153) (`ApplyState`) |

## osu/osu.Game/Screens/Play/HUD/HitErrorMeters

| Lazer file | Ported to |
|---|---|
| `BarHitErrorMeter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L386)<br>[osu-lazer/src/hud/hit_error.rs](../crates/osu-lazer/src/hud/hit_error.rs#L170) (`JudgementLine`, `OnNewJudgement`, `createColourBars`, `getRelativeJudgementPosition`) |
| `LegacyBarHitErrorMeter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L309)<br>[osu-lazer/src/hud/legacy/hit_error.rs](../crates/osu-lazer/src/hud/legacy/hit_error.rs#L97) (`JudgementLine`, `OnNewJudgement`, `getRelativeJudgementPosition`) |

## osu/osu.Game/Screens/Play/Leaderboards

| Lazer file | Ported to |
|---|---|
| `GameplayLeaderboardScore.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L416) |
| `SoloGameplayLeaderboardProvider.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L407) |

## osu/osu.Game/Screens/Play/PlayerSettings

| Lazer file | Ported to |
|---|---|
| `AudioSettings.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L864) (`cs`) |
| `BeatmapOffsetControl.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L366) (`OnPressed`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1143) (`cs`)<br>[osu-app/src/offsets.rs](../crates/osu-app/src/offsets.rs#L18) (`OnPressed`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L194) (`GetOffsetExplanatoryText`, `computeSuggestedOffset`, `cs`, `currentChanged`, `scoreChanged`) |
| `PlaybackSettings.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L243) |

## osu/osu.Game/Screens/Ranking

| Lazer file | Ported to |
|---|---|
| `PanelState.cs` | [osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L30) |
| `ReplayDownloadButton.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L579) (`OnPressed`)<br>[osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L222) (`OnPressed`)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L321) (`OnPressed`)<br>[osu-lazer/tests/it/results_slice.rs](../crates/osu-lazer/tests/it/results_slice.rs#L329) (`cs`) |
| `RetryButton.cs` | [osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L305) (`cs`) |

## osu/osu.Game/Screens/Ranking/Contracted

| Lazer file | Ported to |
|---|---|
| `ContractedPanelMiddleContent.cs` | [osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L478) |

## osu/osu.Game/Screens/Ranking/Expanded

| Lazer file | Ported to |
|---|---|
| `ExpandedPanelMiddleContent.cs` | [osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L125) (`load`) |
| `PlayedOnText.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L89) (`updateDisplay`) |

## osu/osu.Game/Screens/Ranking/Expanded/Accuracy

| Lazer file | Ported to |
|---|---|
| `AccuracyCircle.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L454) (`inverseEasing`) |

## osu/osu.Game/Screens/Ranking/Statistics

| Lazer file | Ported to |
|---|---|
| `AverageHitError.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L238) |
| `HitEventTimingDistributionGraph.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L322) (`Bar`, `UpdateOffset`, `load`, `updateDisplay`) |
| `PerformanceBreakdownChart.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1091) (`computePerformance`)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L84) (`computePerformance`)<br>[osu-lazer/src/results/perf_chart.rs](../crates/osu-lazer/src/results/perf_chart.rs#L124) (`LoadComplete`, `setPerformance`)<br>[osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L91) (`computePerformance`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L399) (`computePerformance`) |
| `StatisticsPanel.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L48) (`populateStatistics`) |

## osu/osu.Game/Screens/Select

| Lazer file | Ported to |
|---|---|
| `BeatmapCarousel.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L543) (`Filter`, `GetScrollTarget`, `GetSpacingBetweenPanels`, `HandleFilterCompleted`, `HandleItemActivated`, `HandleItemSelected`, ...)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L430) (`Filter`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L367) (`cs`)<br>[osu-lazer/tests/it/song_select_logic.rs](../crates/osu-lazer/tests/it/song_select_logic.rs#L35) (`NextRandom`) |
| `BeatmapCarouselFilterGrouping.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L795) (`Run`)<br>[osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L359) (`ShouldGroupBeatmapsTogether`) |
| `BeatmapCarouselFilterMatching.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L259) (`CheckCriteriaMatch`, `cs`)<br>[osu-lazer/tests/it/song_select_logic.rs](../crates/osu-lazer/tests/it/song_select_logic.rs#L151)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L213) (`Filter`) |
| `BeatmapCarouselFilterSorting.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L392) (`compare`, `compareDifficulty`) |
| `BeatmapClearScoresDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L736)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L345) |
| `BeatmapDetailsArea.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L39) (`Header`, `load`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L746) (`cs`) |
| `BeatmapLeaderboardScore.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L35) (`HEIGHT`, `IHasContextMenu`, `OnHover`, `RankLabel`, `ScoreComponentLabel`, `avatar_size`, ...)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L329) |
| `BeatmapLeaderboardWedge.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L30) (`SPACING_BETWEEN_SCORES`, `SetScores`, `load`, `updateScores`) |
| `BeatmapMetadataWedge.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L422) (`updateDisplay`)<br>[osu-lazer/src/song_select/details_metadata.rs](../crates/osu-lazer/src/song_select/details_metadata.rs#L27) (`MetadataDisplay`, `TagsLine`, `load`, `updateDisplay`) |
| `BeatmapTitleWedge.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L126) (`Statistic`, `updateDisplay`) |
| `CollectionDropdown.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1811) (`DrawableCollectionMenuItem`, `collectionsChanged`, `load`, `selectionChanged`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L564) (`selectionChanged`)<br>[osu-lazer/tests/it/song_select_collections.rs](../crates/osu-lazer/tests/it/song_select_collections.rs#L125) (`DrawableCollectionMenuItem`) |
| `FilterControl.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L631) (`load`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L27) (`AddToSearch`, `CreateCriteria`, `DifficultyRangeSlider`, `corner_radius`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L27) (`HEIGHT_FROM_SCREEN_TOP`)<br>[osu-lazer/tests/it/song_select_sort_group.rs](../crates/osu-lazer/tests/it/song_select_sort_group.rs#L80) |
| `FilterCriteria.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L283) (`AllowConvertedBeatmaps`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L293) (`AllowConvertedBeatmaps`)<br>[osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L117) (`MatchMode`, `OptionalRange`, `OptionalTextFilter`, `SearchText`)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L26) (`OptionalRange`, `OptionalTextFilter`, `SearchText`) |
| `FilterQueryParser.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L309) (`ApplyQueries`, `tryUpdateCriteriaRange`, `tryUpdateLengthRange`)<br>[osu-lazer/src/song_select/query_dates.rs](../crates/osu-lazer/src/song_select/query_dates.rs#L142) (`TryUpdateCriteriaSet`, `tryParseBool`, `tryUpdateCriteriaRange`, `tryUpdateDateAgoRange`, `tryUpdateRankedDateRange`)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L61) (`tryUpdateCriteriaRange`, `tryUpdateLengthRange`) |
| `FooterButtonMods.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L221)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L30) (`BAR_HEIGHT`, `duration`, `mod_display_portion`, `updateDisplay`) |
| `FooterButtonOptions.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L677) (`beatmapChanged`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L379) (`Popover`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L486) (`Popover`, `beatmapChanged`)<br>[osu-lazer/src/song_select/options_popover.rs](../crates/osu-lazer/src/song_select/options_popover.rs#L122) (`Action`, `GetPopover`, `Popover`, `beatmapChanged`) |
| `FooterButtonRandom.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L466) (`updateText`) |
| `ISongSelect.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1300) (`PresentScore`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L975) (`AddToSearch`) |
| `LocalScoreDeleteDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L714) |
| `ModSpeedHotkeyHandler.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L518) (`ChangeSpeed`)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L117)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L425) (`ChangeSpeed`) |
| `NoResultsPlaceholder.cs` | [osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L35) (`cs`, `load`) |
| `Panel.cs` | [osu-lazer/src/song_select/panel.rs](../crates/osu-lazer/src/song_select/panel.rs#L13) (`CORNER_RADIUS`, `DURATION`, `active_x_offset`)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L167) (`ReceivePositionalInputAt`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L391) (`ReceivePositionalInputAt`) |
| `PanelBeatmap.cs` | [osu-lazer/src/song_select/panel_beatmap.rs](../crates/osu-lazer/src/song_select/panel_beatmap.rs#L12) (`HEIGHT`) |
| `PanelBeatmapSet.cs` | [osu-lazer/src/song_select/panel_set.rs](../crates/osu-lazer/src/song_select/panel_set.rs#L12) (`HEIGHT`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L184) (`ContextMenuItems`)<br>[osu-lazer/tests/it/song_select_panel_menu.rs](../crates/osu-lazer/tests/it/song_select_panel_menu.rs#L13) (`ContextMenuItems`) |
| `PanelBeatmapStandalone.cs` | [osu-lazer/src/song_select/panel_standalone.rs](../crates/osu-lazer/src/song_select/panel_standalone.rs#L22) (`HEIGHT`, `SpreadDisplay`) |
| `PanelGroup.cs` | [osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L16) (`HEIGHT`) |
| `SoloSongSelect.cs` | [osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L334) (`OnStart`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1799) (`OnStart`, `cs`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1029) (`OnStart`)<br>[osu-lazer/tests/it/song_select_sort_group.rs](../crates/osu-lazer/tests/it/song_select_sort_group.rs#L148) (`OnStart`) |
| `SongSelect.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L722) (`OnEntering`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L116) (`cs`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L265) (`OnExiting`, `startRequested`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L31) (`startRequested`)<br>[osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L58)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L26) (`updateBackgroundDim`)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L874) (`OnPressed`, `requestRecommendedSelection`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1202) (`CreateFooterButtons`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L25) (`CORNER_RADIUS_HIDE_OFFSET`, `CreateFooterButtons`, `OnPressed`, `SELECTION_DEBOUNCE`, `Update`, `cs`, ...)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L80) (`SELECTION_DEBOUNCE`, `criteriaChanged`)<br>[osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L21) (`WEDGE_CONTENT_MARGIN`) |
| `WedgeBackground.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L83) |

## osu/osu.Game/Screens/Select/Filter

| Lazer file | Ported to |
|---|---|
| `Operator.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L126) (`cs`) |
| `SortMode.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L755) (`cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1466) |

## osu/osu.Game/Skinning

| Lazer file | Ported to |
|---|---|
| `ArgonProSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L257) (`GetSample`) |
| `ArgonSkin.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L23) (`SetDefaultConfiguration`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L26)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L255) (`GetSample`)<br>[osu-app/tests/it/skin_sounds.rs](../crates/osu-app/tests/it/skin_sounds.rs#L3) (`GetSample`)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L47) (`Configuration`) |
| `BeatmapSkinProvidingContainer.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L67) (`AllowTextureLookup`)<br>[osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L3)<br>[osu-app/tests/it/lazer_field.rs](../crates/osu-app/tests/it/lazer_field.rs#L484)<br>[osu-app/tests/it/map_skin_compare.rs](../crates/osu-app/tests/it/map_skin_compare.rs#L127)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L97) |
| `DefaultLegacySkin.cs` | [osu-app/tools/extract-lazer-assets/Program.cs](../crates/osu-app/tools/extract-lazer-assets/Program.cs#L34)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L248) (`SetDefaultConfiguration`) |
| `ISkin.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L199) (`HasFont`) |
| `ISkinSource.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L418) (`GetConfig`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L194) (`FindProvider`, `GetConfig`, `HasFont`) |
| `LegacyAccuracyCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L176) |
| `LegacyBeatmapSkin.cs` | [osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L188)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L383) (`GetSample`)<br>[osu-app/tests/it/map_skin_sounds.rs](../crates/osu-app/tests/it/map_skin_sounds.rs#L1)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L92) (`GetComboColour`) |
| `LegacyColourCompatibility.cs` | [osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L79) (`DisallowZeroAlpha`)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L17) (`DisallowZeroAlpha`) |
| `LegacyDefaultComboCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L209)<br>[osu-lazer/src/hud/legacy/counters.rs](../crates/osu-lazer/src/hud/legacy/counters.rs#L198) (`DisplayedCount`, `updateCount`, `updateLayout`) |
| `LegacyFont.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L68) |
| `LegacyHealthDisplay.cs` | [osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L124) (`LegacyMarker`, `Update`, `getFillColour`)<br>[osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L16)<br>[osu-lazer/src/hud/legacy/health.rs](../crates/osu-lazer/src/hud/legacy/health.rs#L190) (`LegacyMarker`)<br>[osu-lazer/src/hud/legacy/skin.rs](../crates/osu-lazer/src/hud/legacy/skin.rs#L152) (`load`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L345) (`load`) |
| `LegacyJudgementPieceNew.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L246) |
| `LegacyJudgementPieceOld.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L238) (`PlayAnimation`) |
| `LegacyKeyCounter.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L23) (`transition_duration`) |
| `LegacyKeyCounterDisplay.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L34)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L808)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L347) |
| `LegacyKiaiFlashingDrawable.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L516) (`OnNewBeat`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L72)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L36) (`flash_opacity`) |
| `LegacyScoreCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L162) |
| `LegacySkin.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L66) (`STABLE_MAGIC_SCALE_FACTOR`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L351) (`GetSample`, `STABLE_MAGIC_SCALE_FACTOR`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L238) (`getLegacyLookupNames`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L282) (`GetDrawableComponent`, `getJudgementAnimation`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L278) (`GetComboColour`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L15) (`AllowHighResolutionSprites`, `GetSample`, `GetTexture`, `UseCustomSampleBanks`)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L69) (`getFallbackSampleNames`)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L7) (`STABLE_MAGIC_SCALE_FACTOR`) |
| `LegacySkinDecoder.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L194) (`ParseLine`) |
| `LegacySkinExtensions.cs` | [osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L108) (`GetTextures`, `WithMaximumSize`)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L241) (`GetAnimation`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L25) (`GetAnimation`, `GetFontPrefix`, `getFrameLength`)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L61) (`WithMaximumSize`) |
| `LegacySkinTransformer.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L387) (`GetSample`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L216) (`GetSample`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L379) (`GetSample`) |
| `LegacySongProgress.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L191) |
| `LegacySpriteText.cs` | [osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L377)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L85) (`LegacyGlyphStore`) |
| `MaxDimensionLimitedTextureLoaderStore.cs` | [osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L12) (`max_supported_texture_size`) |
| `PausableSkinnableSound.cs` | [osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L195) |
| `RealmBackedResourceStore.cs` | [osu-skin/src/files.rs](../crates/osu-skin/src/files.rs#L13) (`getPathForFile`, `initialiseFileCache`) |
| `Skin.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L362)<br>[osu-lazer/tests/it/legacy_store_reload.rs](../crates/osu-lazer/tests/it/legacy_store_reload.rs#L4) (`Dispose`)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L302)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L855)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L59) |
| `SkinComboColourLookup.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L301) |
| `SkinConfiguration.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L43) (`DEFAULT_COMBO_COLOURS`, `LATEST_VERSION`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L23) (`AllowDefaultComboColoursFallback`) |
| `SkinCustomColourLookup.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L281) |
| `SkinImporter.cs` | [osu-app/src/own_skins.rs](../crates/osu-app/src/own_skins.rs#L82) |
| `SkinInfo.cs` | [osu-app/src/lazer_db.rs](../crates/osu-app/src/lazer_db.rs#L16) (`ARGON_SKIN`) |
| `SkinManager.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L339) (`Delete`)<br>[osu-app/src/sounds/mod.rs](../crates/osu-app/src/sounds/mod.rs#L96) (`AllSources`)<br>[osu-app/tests/it/lazer_field.rs](../crates/osu-app/tests/it/lazer_field.rs#L453) (`AllSources`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L100) (`AllSources`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L291) (`AllSources`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L3) (`AllSources`) |
| `SkinProvidingContainer.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L640) (`GetConfig`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L738) (`AllowColourLookup`) |
| `TrianglesSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L259) (`GetSample`) |

## osu/osu.Game/Skinning/Components

| Lazer file | Ported to |
|---|---|
| `BoxElement.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L782) |

## osu/osu.Game/Users/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableAvatar.cs` | [osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L77) (`LoadComplete`) |
| `UpdateableFlag.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L771) |

## osu/osu.Game/Utils

| Lazer file | Ported to |
|---|---|
| `ColourUtils.cs` | [osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L147) (`SampleFromLinearGradient`) |
| `FormatUtils.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L381) (`RoundBPM`)<br>[osu-lazer/src/song_select/star.rs](../crates/osu-lazer/src/song_select/star.rs#L184) (`FloorToDecimalDigits`) |
| `ModUtils.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L38) (`FormatScoreMultiplier`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L304) (`CalculateRateWithMods`, `CheckCompatibleSet`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L156) (`FormatScoreMultiplier`) |
| `OrdinalSortByCaseStringComparer.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L349) (`Compare`) |
| `PeriodTracker.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L52)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L397) (`IsInAny`, `nearestIndex`) |
| `SupportedExtensions.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L40) (`VIDEO_EXTENSIONS`) |
