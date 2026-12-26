# Lazer index

Where each lazer and osu-framework file was ported to. Made by `tools/readme/lazer_index.py` from the `// lazer:` marks in the code; don't edit by hand.

4116 marks, 3600 matched to 799 upstream files. The other 516 describe behaviour without naming a class.

## osu-framework/osu.Framework

| Lazer file | Ported to |
|---|---|
| `Game.cs` | [osu-app/src/app/input_state.rs](../crates/osu-app/src/app/input_state.rs#L8)<br>[osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L583)<br>[osu-app/src/app/window_events.rs](../crates/osu-app/src/app/window_events.rs#L7)<br>[osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L18)<br>[osu-app/src/changelog.rs](../crates/osu-app/src/changelog.rs#L9)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L20)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L11)<br>[osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L357) (`Rulesets`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L8)<br>[osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L266)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L7)<br>[osu-app/src/lazer_replay.rs](../crates/osu-app/src/lazer_replay.rs#L8)<br>[osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L156)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L359)<br>[osu-app/src/lazer_volume.rs](../crates/osu-app/src/lazer_volume.rs#L3)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L304)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L124)<br>[osu-app/src/legacy_flashlight.rs](../crates/osu-app/src/legacy_flashlight.rs#L4)<br>[osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L3)<br>[osu-app/src/menu_bg.rs](../crates/osu-app/src/menu_bg.rs#L3)<br>[osu-app/src/menu_cursor.rs](../crates/osu-app/src/menu_cursor.rs#L63)<br>[osu-app/src/menu_screen/frame.rs](../crates/osu-app/src/menu_screen/frame.rs#L248) (`FadeTo`)<br>[osu-app/src/mod_presets.rs](../crates/osu-app/src/mod_presets.rs#L4)<br>[osu-app/src/overlay.rs](../crates/osu-app/src/overlay.rs#L337)<br>[osu-app/src/own_collections.rs](../crates/osu-app/src/own_collections.rs#L10)<br>[osu-app/src/panel_pictures.rs](../crates/osu-app/src/panel_pictures.rs#L5)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L400) (`Rulesets`)<br>[osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L178) (`OnPressed`)<br>[osu-app/src/profile.rs](../crates/osu-app/src/profile.rs#L121)<br>[osu-app/src/scaling.rs](../crates/osu-app/src/scaling.rs#L15)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L1933)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L277)<br>[osu-app/src/stable.rs](../crates/osu-app/src/stable.rs#L127)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L4)<br>[osu-app/tests/it/settings_oracle_fps.rs](../crates/osu-app/tests/it/settings_oracle_fps.rs#L8)<br>[osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L4)<br>[osu-audio/src/filter.rs](../crates/osu-audio/src/filter.rs#L4)<br>[osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L148)<br>[osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L4)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L3) (`Rulesets`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L3)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L3) (`Rulesets`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L10)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L3)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L4)<br>[osu-core/src/song.rs](../crates/osu-core/src/song.rs#L82)<br>[osu-core/src/stacking.rs](../crates/osu-core/src/stacking.rs#L3) (`Rulesets`)<br>[osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L3)<br>[osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L5)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L3)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L3)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L3)<br>[osu-lazer/src/actions.rs](../crates/osu-lazer/src/actions.rs#L3)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L3) (`Rulesets`)<br>[osu-lazer/src/argon/colour.rs](../crates/osu-lazer/src/argon/colour.rs#L28)<br>[osu-lazer/src/argon/main_circle_piece.rs](../crates/osu-lazer/src/argon/main_circle_piece.rs#L1) (`Rulesets`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L48) (`Rulesets`)<br>[osu-lazer/src/argon/samples.rs](../crates/osu-lazer/src/argon/samples.rs#L3)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L4)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L13) (`Rulesets`)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L3) (`Rulesets`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L4) (`Rulesets`)<br>[osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L5)<br>[osu-lazer/src/break_tracker.rs](../crates/osu-lazer/src/break_tracker.rs#L9) (`Rulesets`)<br>[osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L3)<br>[osu-lazer/src/changelog.rs](../crates/osu-lazer/src/changelog.rs#L3)<br>[osu-lazer/src/collections_slice.rs](../crates/osu-lazer/src/collections_slice.rs#L5)<br>[osu-lazer/src/colour.rs](../crates/osu-lazer/src/colour.rs#L3)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L5)<br>[osu-lazer/src/delayed_resume.rs](../crates/osu-lazer/src/delayed_resume.rs#L4) (`Rulesets`)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L3)<br>[osu-lazer/src/dialog_slice.rs](../crates/osu-lazer/src/dialog_slice.rs#L4)<br>[osu-lazer/src/drawer.rs](../crates/osu-lazer/src/drawer.rs#L5)<br>[osu-lazer/src/fps_counter.rs](../crates/osu-lazer/src/fps_counter.rs#L3)<br>[osu-lazer/src/hit_object_order.rs](../crates/osu-lazer/src/hit_object_order.rs#L3)<br>[osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L4)<br>[osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L4)<br>[osu-lazer/src/hud/counter_text.rs](../crates/osu-lazer/src/hud/counter_text.rs#L3)<br>[osu-lazer/src/hud/counters.rs](../crates/osu-lazer/src/hud/counters.rs#L3)<br>[osu-lazer/src/hud/default_progress.rs](../crates/osu-lazer/src/hud/default_progress.rs#L3)<br>[osu-lazer/src/hud/failing.rs](../crates/osu-lazer/src/hud/failing.rs#L3)<br>[osu-lazer/src/hud/feed.rs](../crates/osu-lazer/src/hud/feed.rs#L37)<br>[osu-lazer/src/hud/fonts.rs](../crates/osu-lazer/src/hud/fonts.rs#L6)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L3)<br>[osu-lazer/src/hud/hit_error.rs](../crates/osu-lazer/src/hud/hit_error.rs#L3)<br>[osu-lazer/src/hud/hold.rs](../crates/osu-lazer/src/hud/hold.rs#L3)<br>[osu-lazer/src/hud/keys.rs](../crates/osu-lazer/src/hud/keys.rs#L3)<br>[osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L3)<br>[osu-lazer/src/hud/legacy/counters.rs](../crates/osu-lazer/src/hud/legacy/counters.rs#L3)<br>[osu-lazer/src/hud/legacy/health.rs](../crates/osu-lazer/src/hud/legacy/health.rs#L3)<br>[osu-lazer/src/hud/legacy/hit_error.rs](../crates/osu-lazer/src/hud/legacy/hit_error.rs#L3)<br>[osu-lazer/src/hud/legacy/keys.rs](../crates/osu-lazer/src/hud/legacy/keys.rs#L3)<br>[osu-lazer/src/hud/legacy/progress.rs](../crates/osu-lazer/src/hud/legacy/progress.rs#L3)<br>[osu-lazer/src/hud/legacy/skin.rs](../crates/osu-lazer/src/hud/legacy/skin.rs#L3)<br>[osu-lazer/src/hud/legacy/text.rs](../crates/osu-lazer/src/hud/legacy/text.rs#L3)<br>[osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L3)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L3)<br>[osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L3)<br>[osu-lazer/src/hud/skip.rs](../crates/osu-lazer/src/hud/skip.rs#L3)<br>[osu-lazer/src/hud/spectators.rs](../crates/osu-lazer/src/hud/spectators.rs#L4)<br>[osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L4)<br>[osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L4)<br>[osu-lazer/src/lang.rs](../crates/osu-lazer/src/lang.rs#L4)<br>[osu-lazer/src/legacy/animation.rs](../crates/osu-lazer/src/legacy/animation.rs#L4)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L4) (`Rulesets`)<br>[osu-lazer/src/legacy/judgement.rs](../crates/osu-lazer/src/legacy/judgement.rs#L4)<br>[osu-lazer/src/legacy/mod.rs](../crates/osu-lazer/src/legacy/mod.rs#L3) (`Rulesets`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L4) (`Rulesets`)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L3) (`Rulesets`)<br>[osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L4) (`Rulesets`)<br>[osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L3)<br>[osu-lazer/src/main_menu/beat.rs](../crates/osu-lazer/src/main_menu/beat.rs#L3)<br>[osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L4)<br>[osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L4)<br>[osu-lazer/src/main_menu/intro.rs](../crates/osu-lazer/src/main_menu/intro.rs#L4)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L3)<br>[osu-lazer/src/main_menu/intro_circles.rs](../crates/osu-lazer/src/main_menu/intro_circles.rs#L4)<br>[osu-lazer/src/main_menu/intro_slice.rs](../crates/osu-lazer/src/main_menu/intro_slice.rs#L7)<br>[osu-lazer/src/main_menu/intro_welcome.rs](../crates/osu-lazer/src/main_menu/intro_welcome.rs#L4)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L3)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L3)<br>[osu-lazer/src/main_menu/mod.rs](../crates/osu-lazer/src/main_menu/mod.rs#L4)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L3)<br>[osu-lazer/src/main_menu/slice.rs](../crates/osu-lazer/src/main_menu/slice.rs#L7)<br>[osu-lazer/src/main_menu/ticker.rs](../crates/osu-lazer/src/main_menu/ticker.rs#L3)<br>[osu-lazer/src/main_menu/tips.rs](../crates/osu-lazer/src/main_menu/tips.rs#L3)<br>[osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L3)<br>[osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L4) (`Rulesets`)<br>[osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L4)<br>[osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L4)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L4)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L3)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L3)<br>[osu-lazer/src/mod_select/preset_column.rs](../crates/osu-lazer/src/mod_select/preset_column.rs#L3)<br>[osu-lazer/src/mod_select/preset_tooltip.rs](../crates/osu-lazer/src/mod_select/preset_tooltip.rs#L3)<br>[osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L4)<br>[osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L4)<br>[osu-lazer/src/mod_select/sheared_button.rs](../crates/osu-lazer/src/mod_select/sheared_button.rs#L4)<br>[osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L4)<br>[osu-lazer/src/mod_select/table.rs](../crates/osu-lazer/src/mod_select/table.rs#L3) (`Rulesets`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L4)<br>[osu-lazer/src/notification/panel.rs](../crates/osu-lazer/src/notification/panel.rs#L4)<br>[osu-lazer/src/number_format.rs](../crates/osu-lazer/src/number_format.rs#L3)<br>[osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L4)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L4)<br>[osu-lazer/src/player_loader/disclaimer.rs](../crates/osu-lazer/src/player_loader/disclaimer.rs#L3)<br>[osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L3)<br>[osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L4)<br>[osu-lazer/src/player_loader/mod.rs](../crates/osu-lazer/src/player_loader/mod.rs#L3)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L4)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L4)<br>[osu-lazer/src/player_loader/slice.rs](../crates/osu-lazer/src/player_loader/slice.rs#L7)<br>[osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L4)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/border.rs](../crates/osu-lazer/src/playfield/border.rs#L3)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L3) (`Rulesets`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L5)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L4)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L5) (`Rulesets`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L4)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L3) (`Rulesets`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L3) (`Rulesets`)<br>[osu-lazer/src/popover.rs](../crates/osu-lazer/src/popover.rs#L4)<br>[osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L5)<br>[osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L3)<br>[osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L3)<br>[osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L5) (`Rulesets`)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L5) (`Rulesets`)<br>[osu-lazer/src/report.rs](../crates/osu-lazer/src/report.rs#L74)<br>[osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L4)<br>[osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L3)<br>[osu-lazer/src/results/collections.rs](../crates/osu-lazer/src/results/collections.rs#L2)<br>[osu-lazer/src/results/counter.rs](../crates/osu-lazer/src/results/counter.rs#L3)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L3)<br>[osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L4)<br>[osu-lazer/src/results/heatmap.rs](../crates/osu-lazer/src/results/heatmap.rs#L3) (`Rulesets`)<br>[osu-lazer/src/results/hotkey_retry.rs](../crates/osu-lazer/src/results/hotkey_retry.rs#L3)<br>[osu-lazer/src/results/mod.rs](../crates/osu-lazer/src/results/mod.rs#L3)<br>[osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L3)<br>[osu-lazer/src/results/panel_list.rs](../crates/osu-lazer/src/results/panel_list.rs#L3)<br>[osu-lazer/src/results/perf_chart.rs](../crates/osu-lazer/src/results/perf_chart.rs#L3)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L3)<br>[osu-lazer/src/results/scroll.rs](../crates/osu-lazer/src/results/scroll.rs#L3)<br>[osu-lazer/src/results/slice.rs](../crates/osu-lazer/src/results/slice.rs#L6)<br>[osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L3) (`Rulesets`)<br>[osu-lazer/src/results/statistics.rs](../crates/osu-lazer/src/results/statistics.rs#L3)<br>[osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L3)<br>[osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L3) (`Rulesets`)<br>[osu-lazer/src/screen_fx.rs](../crates/osu-lazer/src/screen_fx.rs#L5)<br>[osu-lazer/src/screen_scaling.rs](../crates/osu-lazer/src/screen_scaling.rs#L27)<br>[osu-lazer/src/scroll_drag.rs](../crates/osu-lazer/src/scroll_drag.rs#L6)<br>[osu-lazer/src/selection.rs](../crates/osu-lazer/src/selection.rs#L4)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L4)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L4)<br>[osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L3)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L4)<br>[osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L4)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L3)<br>[osu-lazer/src/settings/slice.rs](../crates/osu-lazer/src/settings/slice.rs#L4)<br>[osu-lazer/src/slice.rs](../crates/osu-lazer/src/slice.rs#L22)<br>[osu-lazer/src/slider_sound.rs](../crates/osu-lazer/src/slider_sound.rs#L3)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L9)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L4)<br>[osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L12)<br>[osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L6)<br>[osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L3)<br>[osu-lazer/src/song_select/data.rs](../crates/osu-lazer/src/song_select/data.rs#L4)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L3)<br>[osu-lazer/src/song_select/details_metadata.rs](../crates/osu-lazer/src/song_select/details_metadata.rs#L3)<br>[osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L3)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L3)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L3)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L4)<br>[osu-lazer/src/song_select/footer_slice.rs](../crates/osu-lazer/src/song_select/footer_slice.rs#L5)<br>[osu-lazer/src/song_select/footer_tooltips.rs](../crates/osu-lazer/src/song_select/footer_tooltips.rs#L6)<br>[osu-lazer/src/song_select/grouping.rs](../crates/osu-lazer/src/song_select/grouping.rs#L3)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L7)<br>[osu-lazer/src/song_select/humanize.rs](../crates/osu-lazer/src/song_select/humanize.rs#L3)<br>[osu-lazer/src/song_select/menu.rs](../crates/osu-lazer/src/song_select/menu.rs#L4)<br>[osu-lazer/src/song_select/options_popover.rs](../crates/osu-lazer/src/song_select/options_popover.rs#L3)<br>[osu-lazer/src/song_select/options_slice.rs](../crates/osu-lazer/src/song_select/options_slice.rs#L6)<br>[osu-lazer/src/song_select/panel.rs](../crates/osu-lazer/src/song_select/panel.rs#L3)<br>[osu-lazer/src/song_select/panel_background.rs](../crates/osu-lazer/src/song_select/panel_background.rs#L6)<br>[osu-lazer/src/song_select/panel_beatmap.rs](../crates/osu-lazer/src/song_select/panel_beatmap.rs#L3)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L3)<br>[osu-lazer/src/song_select/panel_set.rs](../crates/osu-lazer/src/song_select/panel_set.rs#L3)<br>[osu-lazer/src/song_select/panel_standalone.rs](../crates/osu-lazer/src/song_select/panel_standalone.rs#L5)<br>[osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L3)<br>[osu-lazer/src/song_select/query_dates.rs](../crates/osu-lazer/src/song_select/query_dates.rs#L3)<br>[osu-lazer/src/song_select/query_tests.rs](../crates/osu-lazer/src/song_select/query_tests.rs#L1) (`Tests`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L4)<br>[osu-lazer/src/song_select/slice.rs](../crates/osu-lazer/src/song_select/slice.rs#L6)<br>[osu-lazer/src/song_select/star.rs](../crates/osu-lazer/src/song_select/star.rs#L3)<br>[osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L4)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L4)<br>[osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L4)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L4)<br>[osu-lazer/src/sound.rs](../crates/osu-lazer/src/sound.rs#L3)<br>[osu-lazer/src/stable_tools.rs](../crates/osu-lazer/src/stable_tools.rs#L51) (`Rulesets`)<br>[osu-lazer/src/text.rs](../crates/osu-lazer/src/text.rs#L3)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L5)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L5)<br>[osu-lazer/src/toolbar_slice.rs](../crates/osu-lazer/src/toolbar_slice.rs#L5)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L9)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L4)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L1) (`Rulesets`)<br>[osu-lazer/src/triangles/mod.rs](../crates/osu-lazer/src/triangles/mod.rs#L3) (`Rulesets`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L3) (`Rulesets`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L4) (`Rulesets`)<br>[osu-lazer/src/ui_scale.rs](../crates/osu-lazer/src/ui_scale.rs#L50)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L5)<br>[osu-lazer/tests/it/auto_offset_oracle.rs](../crates/osu-lazer/tests/it/auto_offset_oracle.rs#L15)<br>[osu-lazer/tests/it/collections_dialog_oracle.rs](../crates/osu-lazer/tests/it/collections_dialog_oracle.rs#L15)<br>[osu-lazer/tests/it/hold_button.rs](../crates/osu-lazer/tests/it/hold_button.rs#L4)<br>[osu-lazer/tests/it/mod_select_preset_oracle.rs](../crates/osu-lazer/tests/it/mod_select_preset_oracle.rs#L11)<br>[osu-lazer/tests/it/mod_select_presets.rs](../crates/osu-lazer/tests/it/mod_select_presets.rs#L4)<br>[osu-lazer/tests/it/profile_overlay_oracle.rs](../crates/osu-lazer/tests/it/profile_overlay_oracle.rs#L36)<br>[osu-lazer/tests/it/skip_overlay.rs](../crates/osu-lazer/tests/it/skip_overlay.rs#L4)<br>[osu-lazer/tests/it/song_select_collection_restore.rs](../crates/osu-lazer/tests/it/song_select_collection_restore.rs#L10)<br>[osu-lazer/tests/it/song_select_collections.rs](../crates/osu-lazer/tests/it/song_select_collections.rs#L4)<br>[osu-lazer/tests/it/song_select_panel_background.rs](../crates/osu-lazer/tests/it/song_select_panel_background.rs#L8)<br>[osu-lazer/tests/it/song_select_panel_bg.rs](../crates/osu-lazer/tests/it/song_select_panel_bg.rs#L27)<br>[osu-lazer/tests/it/song_select_panels.rs](../crates/osu-lazer/tests/it/song_select_panels.rs#L37)<br>[osu-lazer/tests/it/song_select_query.rs](../crates/osu-lazer/tests/it/song_select_query.rs#L11)<br>[osu-lazer/tests/it/song_select_score_menu.rs](../crates/osu-lazer/tests/it/song_select_score_menu.rs#L4)<br>[osu-lazer/tests/it/song_select_star_slider.rs](../crates/osu-lazer/tests/it/song_select_star_slider.rs#L4)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L405)<br>[osu-library/src/mod_stars.rs](../crates/osu-library/src/mod_stars.rs#L3)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L1076)<br>[osu-library/src/stable_collections.rs](../crates/osu-library/src/stable_collections.rs#L1)<br>[osu-menu/src/colour.rs](../crates/osu-menu/src/colour.rs#L5)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L3)<br>[osu-menu/src/model.rs](../crates/osu-menu/src/model.rs#L209)<br>[osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L6) (`Rulesets`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L7) (`Rulesets`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L3)<br>[osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L9) (`Rulesets`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L470)<br>[osu-practice/src/replay_analysis.rs](../crates/osu-practice/src/replay_analysis.rs#L203)<br>[osu-render/src/layout.rs](../crates/osu-render/src/layout.rs#L13) (`Rulesets`)<br>[osu-render/src/renderer/rounded.rs](../crates/osu-render/src/renderer/rounded.rs#L10)<br>[osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L267) (`Rulesets`)<br>[osu-render/src/ui.wgsl](../crates/osu-render/src/ui.wgsl#L322) (`Resources`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L4)<br>[osu-skin/src/nuget.rs](../crates/osu-skin/src/nuget.rs#L35) (`Resources`)<br>[osu-ui/src/text.rs](../crates/osu-ui/src/text.rs#L6)<br>[osu-ui/src/tooltip.rs](../crates/osu-ui/src/tooltip.rs#L7)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L3)<br>[osu-update/src/lib.rs](../crates/osu-update/src/lib.rs#L7)<br>[osu-update/src/updater.rs](../crates/osu-update/src/updater.rs#L3)<br>[osu-update/src/version.rs](../crates/osu-update/src/version.rs#L3) |

## osu-framework/osu.Framework/Audio

| Lazer file | Ported to |
|---|---|
| `AudioManager.cs` | [osu-audio/src/samples.rs](../crates/osu-audio/src/samples.rs#L327) (`TrackMixer`)<br>[osu-audio/src/transport.rs](../crates/osu-audio/src/transport.rs#L313) (`cs`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L541) |
| `BassAmplitudeProcessor.cs` | [osu-audio/src/levels.rs](../crates/osu-audio/src/levels.rs#L3) (`cs`) |
| `BassRelativeFrequencyHandler.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L36) (`SetFrequency`) |

## osu-framework/osu.Framework/Audio/Sample

| Lazer file | Ported to |
|---|---|
| `Sample.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L513) (`PlaybackConcurrency`) |
| `SampleChannelBass.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L166) (`Frequency`) |
| `SampleStore.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L293)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L4) |

## osu-framework/osu.Framework/Audio/Track

| Lazer file | Ported to |
|---|---|
| `TrackBass.cs` | [osu-stretch/src/lib.rs](../crates/osu-stretch/src/lib.rs#L437) (`cs`) |

## osu-framework/osu.Framework/Bindables

| Lazer file | Ported to |
|---|---|
| `BindableDouble.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L26)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L167)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L468)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L124) |
| `BindableInt.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L912) |
| `BindableNumber.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L67) (`setValue`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L564) (`Value`) |

## osu-framework/osu.Framework/Configuration

| Lazer file | Ported to |
|---|---|
| `FrameSync.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L36) (`cs`) |
| `FrameworkConfigManager.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L642) (`cs`) |

## osu-framework/osu.Framework/Extensions

| Lazer file | Ported to |
|---|---|
| `ExtensionMethods.cs` | [osu-skin/src/files.rs](../crates/osu-skin/src/files.rs#L8) (`ToStandardisedPath`) |

## osu-framework/osu.Framework/Extensions/Color4Extensions

| Lazer file | Ported to |
|---|---|
| `Color4Extensions.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L354) |

## osu-framework/osu.Framework/Graphics

| Lazer file | Ported to |
|---|---|
| `DrawColourInfo.cs` | [osu-ui/src/segmented.rs](../crates/osu-ui/src/segmented.rs#L89) |
| `Drawable.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L653) (`IsPresent`) |
| `Easing.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L18) (`InSine`, `Out`)<br>[osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L21) (`Out`)<br>[osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L81) (`OutQuint`) |

## osu-framework/osu.Framework/Graphics/Animations

| Lazer file | Ported to |
|---|---|
| `AnimationClockComposite.cs` | [osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L136) (`LoadComplete`) |

## osu-framework/osu.Framework/Graphics/Colour

| Lazer file | Ported to |
|---|---|
| `ColourInfo.cs` | [osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L383) (`AverageColour`) |
| `SRGBColour.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L107) (`cs`, `operator`)<br>[osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L335) (`cs`) |

## osu-framework/osu.Framework/Graphics/Containers

| Lazer file | Ported to |
|---|---|
| `CircularContainer.cs` | [osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L115)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L281) |
| `CompositeDrawable.cs` | [osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L645) (`RequiresChildrenUpdate`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L919) (`Size`)<br>[osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L626) (`DrawNode`) |
| `Container.cs` | [osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L431) |
| `DelayedLoadWrapper.cs` | [osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L4) (`cs`) |
| `DrawSizePreservingFillContainer.cs` | [osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L105)<br>[osu-lazer/src/slice.rs](../crates/osu-lazer/src/slice.rs#L23) (`cs`) |
| `OverlayContainer.cs` | [osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L344) (`ToggleVisibility`)<br>[osu-lazer/src/hud/hold.rs](../crates/osu-lazer/src/hud/hold.rs#L157) (`OnHover`)<br>[osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L176) (`ReceivePositionalInputAtSubTree`) |
| `ScrollContainer.cs` | [osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L457) (`ScrollIntoView`)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L231) (`OnScroll`)<br>[osu-lazer/src/results/scroll.rs](../crates/osu-lazer/src/results/scroll.rs#L112) (`cs`)<br>[osu-lazer/src/scroll_drag.rs](../crates/osu-lazer/src/scroll_drag.rs#L56) (`cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L399) (`ScrollIntoView`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L7) (`cs`) |
| `SearchContainer.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1787) (`checkTerm`, `matchSubTree`) |
| `VisibilityContainer.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L822) (`IsPresent`)<br>[osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L130) (`State`)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L78) (`Hide`, `Show`) |

## osu-framework/osu.Framework/Graphics/Cursor

| Lazer file | Ported to |
|---|---|
| `ContextMenuContainer.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L353) (`cs`) |
| `CursorContainer.cs` | [osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L184) (`OnMouseMove`) |
| `IHasCustomTooltip.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L392) |

## osu-framework/osu.Framework/Graphics/Effects

| Lazer file | Ported to |
|---|---|
| `EdgeEffectParameters.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L195) (`cs`) |
| `EdgeEffectType.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L186) (`cs`) |

## osu-framework/osu.Framework/Graphics/Lines

| Lazer file | Ported to |
|---|---|
| `Path.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L170)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L126)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L262) (`ChangeExtension`)<br>[osu-render/src/builder.rs](../crates/osu-render/src/builder.rs#L549) (`DrawNode`)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L200) (`DrawNode`) |
| `SmoothPath.cs` | [osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L297) (`validateTexture`)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L87) (`validateTexture`) |

## osu-framework/osu.Framework/Graphics/Performance

| Lazer file | Ported to |
|---|---|
| `LifetimeEntryManager.cs` | [osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L143) (`cs`, `getState`) |

## osu-framework/osu.Framework/Graphics/Pooling

| Lazer file | Ported to |
|---|---|
| `DrawablePool.cs` | [osu-lazer/src/playfield/cursor_ripples.rs](../crates/osu-lazer/src/playfield/cursor_ripples.rs#L18)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L124)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L21) |
| `PoolableDrawable.cs` | [osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L326) (`Return`) |

## osu-framework/osu.Framework/Graphics/Primitives

| Lazer file | Ported to |
|---|---|
| `Quad.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L385) (`cs`) |
| `RectangleF.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L259)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L73) |
| `RectangleI.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L307) (`cs`) |

## osu-framework/osu.Framework/Graphics/Rendering

| Lazer file | Ported to |
|---|---|
| `MaskingInfo.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L166) (`cs`) |
| `Renderer.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L601) (`cs`) |
| `RendererExtensions.cs` | [osu-render/src/builder.rs](../crates/osu-render/src/builder.rs#L77) (`DrawQuad`) |

## osu-framework/osu.Framework/Graphics/Shapes

| Lazer file | Ported to |
|---|---|
| `Circle.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L169) |

## osu-framework/osu.Framework/Graphics/Sprites

| Lazer file | Ported to |
|---|---|
| `FontAwesome.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L55) (`Solid`) |
| `SpriteText.cs` | [osu-render/src/ui.rs](../crates/osu-render/src/ui.rs#L708) (`DrawNode`) |

## osu-framework/osu.Framework/Graphics/Textures

| Lazer file | Ported to |
|---|---|
| `LargeTextureStore.cs` | [osu-app/tests/it/ui_memory.rs](../crates/osu-app/tests/it/ui_memory.rs#L4) |
| `Texture.cs` | [osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L47) (`DisplayHeight`, `DisplayWidth`) |
| `TextureAtlas.cs` | [osu-app/tests/it/ui_memory.rs](../crates/osu-app/tests/it/ui_memory.rs#L198)<br>[osu-render/src/ui_place.rs](../crates/osu-render/src/ui_place.rs#L23) (`cs`) |
| `TextureWithRefCount.cs` | [osu-render/src/registry.rs](../crates/osu-render/src/registry.rs#L280) |

## osu-framework/osu.Framework/Graphics/Transforms

| Lazer file | Ported to |
|---|---|
| `TargetGroupingTransformTracker.cs` | [osu-lazer/src/results/util.rs](../crates/osu-lazer/src/results/util.rs#L169) (`UpdateTransforms`) |
| `Transformable.cs` | [osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L259) (`UpdateTransforms`) |

## osu-framework/osu.Framework/Graphics/UserInterface

| Lazer file | Ported to |
|---|---|
| `Dropdown.cs` | [osu-lazer/src/dropdown_core.rs](../crates/osu-lazer/src/dropdown_core.rs#L5) (`Header`, `cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L302)<br>[osu-lazer/tests/it/song_select_dropdown.rs](../crates/osu-lazer/tests/it/song_select_dropdown.rs#L10) (`cs`) |
| `DropdownSearchBar.cs` | [osu-lazer/src/dropdown_core.rs](../crates/osu-lazer/src/dropdown_core.rs#L32) (`SearchTerm`)<br>[osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L561) (`updateTextBoxVisibility`) |
| `Menu.cs` | [osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L539) (`openSubmenuFor`)<br>[osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L114) (`HoverOpenDelay`, `menuItemHovered`)<br>[osu-lazer/src/song_select/menu.rs](../crates/osu-lazer/src/song_select/menu.rs#L75) |
| `TextBox.cs` | [osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L124)<br>[osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L490) (`Commit`, `OnCommit`)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L390) (`AddCharacterToFlow`, `removeCharacters`, `updateCaretVisibility`)<br>[osu-lazer/src/text_edit.rs](../crates/osu-lazer/src/text_edit.rs#L5) (`cs`)<br>[osu-lazer/tests/it/song_select_search.rs](../crates/osu-lazer/tests/it/song_select_search.rs#L13) (`cs`)<br>[osu-lazer/tests/it/song_select_search_keys.rs](../crates/osu-lazer/tests/it/song_select_search_keys.rs#L10) (`cs`)<br>[osu-lazer/tests/it/text_box_mouse.rs](../crates/osu-lazer/tests/it/text_box_mouse.rs#L7) (`cs`)<br>[osu-lazer/tests/it/text_box_mouse_oracle.rs](../crates/osu-lazer/tests/it/text_box_mouse_oracle.rs#L24) (`cs`) |

## osu-framework/osu.Framework/IO/Stores

| Lazer file | Ported to |
|---|---|
| `RawCachingGlyphStore.cs` | [osu-render/src/lazer_font.rs](../crates/osu-render/src/lazer_font.rs#L874) (`createCachedPageInfo`) |

## osu-framework/osu.Framework/Input

| Lazer file | Ported to |
|---|---|
| `FrameworkActionContainer.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L186) (`cs`) |
| `InputManager.cs` | [osu-app/src/timed.rs](../crates/osu-app/src/timed.rs#L251) (`cs`)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L311) (`Update`) |
| `InputResampler.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L333) (`cs`) |
| `PassThroughInputManager.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L633) (`syncMousePosition`)<br>[osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L728) (`syncWithParent`)<br>[osu-app/src/game.rs](../crates/osu-app/src/game.rs#L2157) (`cs`)<br>[osu-app/src/timed.rs](../crates/osu-app/src/timed.rs#L55) (`syncReleasedInputs`, `syncWithParent`)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L272) (`syncReleasedInputs`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L766) (`cs`) |
| `TextInputType.cs` | [osu-lazer/src/text_edit.rs](../crates/osu-lazer/src/text_edit.rs#L199) (`Number`) |

## osu-framework/osu.Framework/Input/Handlers/Mouse

| Lazer file | Ported to |
|---|---|
| `MouseHandler.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L1144) (`cs`)<br>[osu-app/tests/it/input_modes.rs](../crates/osu-app/tests/it/input_modes.rs#L118) (`HandleMouseMoveRelative`)<br>[osu-app/tests/it/resume_tests.rs](../crates/osu-app/tests/it/resume_tests.rs#L1481)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L373) (`cs`) |

## osu-framework/osu.Framework/Input/StateChanges

| Lazer file | Ported to |
|---|---|
| `MouseScrollRelativeInput.cs` | [osu-app/src/scroll_input.rs](../crates/osu-app/src/scroll_input.rs#L27) (`cs`) |

## osu-framework/osu.Framework/Localisation

| Lazer file | Ported to |
|---|---|
| `LocalisableString.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L218)<br>[osu-lazer/src/song_select/ui.rs](../crates/osu-lazer/src/song_select/ui.rs#L187) |
| `LocalisationParameters.cs` | [osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L385) (`DEFAULT`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L298) (`DEFAULT`) |
| `RomanisableString.cs` | [osu-lazer/src/song_select/data.rs](../crates/osu-lazer/src/song_select/data.rs#L114) (`GetPreferred`)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L230)<br>[osu-lazer/src/text.rs](../crates/osu-lazer/src/text.rs#L8) (`cs`)<br>[osu-mirror/src/lib.rs](../crates/osu-mirror/src/lib.rs#L202) |

## osu-framework/osu.Framework/Platform

| Lazer file | Ported to |
|---|---|
| `DisplayMode.cs` | [osu-app/src/fps_view.rs](../crates/osu-app/src/fps_view.rs#L37) (`RefreshRate`) |
| `GameHost.cs` | [osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L70) (`cs`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L75) (`setVSyncMode`, `updateFrameSyncMode`)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L455) (`cs`) |
| `Storage.cs` | [osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L86) (`PresentFileExternally`) |

## osu-framework/osu.Framework/Platform/Apple/Native

| Lazer file | Ported to |
|---|---|
| `Class.cs` | [osu-lazer/src/lib.rs](../crates/osu-lazer/src/lib.rs#L2) (`Method`) |

## osu-framework/osu.Framework/Platform/SDL3

| Lazer file | Ported to |
|---|---|
| `SDL3Window.cs` | [osu-app/src/game.rs](../crates/osu-app/src/game.rs#L121) (`Windowing`, `setupWindowing`)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L104) (`Input`) |

## osu-framework/osu.Framework/Platform/Windows

| Lazer file | Ported to |
|---|---|
| `TimePeriod.cs` | [osu-app/src/pacing.rs](../crates/osu-app/src/pacing.rs#L96) (`cs`) |
| `WindowsGameHost.cs` | [osu-app/src/pacing.rs](../crates/osu-app/src/pacing.rs#L134) (`cs`) |
| `WindowsMouseHandler.cs` | [osu-app/src/rawinput.rs](../crates/osu-app/src/rawinput.rs#L82) (`SDL2`) |

## osu-framework/osu.Framework/Platform/Windows/Native

| Lazer file | Ported to |
|---|---|
| `Explorer.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L1158) |
| `Icon.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L171) |
| `Input.cs` | [osu-app/src/app/sensitivity.rs](../crates/osu-app/src/app/sensitivity.rs#L143)<br>[osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L324)<br>[osu-app/src/hub.rs](../crates/osu-app/src/hub.rs#L102)<br>[osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L72)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L197) |

## osu-framework/osu.Framework/Screens

| Lazer file | Ported to |
|---|---|
| `ScreenStack.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1186) (`cs`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L539) (`Exit`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L184) (`Push`) |

## osu-framework/osu.Framework/Threading

| Lazer file | Ported to |
|---|---|
| `GameThread.cs` | [osu-app/src/fps_view.rs](../crates/osu-app/src/fps_view.rs#L24) (`updateMaximumHz`)<br>[osu-app/tests/it/pure_tests.rs](../crates/osu-app/tests/it/pure_tests.rs#L84) (`updateMaximumHz`) |
| `ScheduledDelegate.cs` | [osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L533) (`RunTaskInternal`) |

## osu-framework/osu.Framework/Timing

| Lazer file | Ported to |
|---|---|
| `DecouplingFramedClock.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L110) (`ProcessFrame`, `Seek`)<br>[osu-judge/tests/it/replay_passes.rs](../crates/osu-judge/tests/it/replay_passes.rs#L33) (`ProcessFrame`) |
| `InterpolatingFramedClock.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L29) (`AllowableErrorMilliseconds`, `ProcessFrame`) |

## osu-framework/osu.Framework/Utils

| Lazer file | Ported to |
|---|---|
| `Blur.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L469) (`KernelSize`) |
| `CircularArcProperties.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L23) |
| `Interpolation.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L54) (`ValueAt`)<br>[osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L126) (`ValueAt`, `cs`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L21) (`cs`)<br>[osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L11) (`DampContinuously`, `ValueAt`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L183) (`ValueAt`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L35) (`Damp`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L129) (`DampContinuously`, `ValueAt`)<br>[osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L439) (`GenericInterpolation`)<br>[osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L339) (`Lerp`)<br>[osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L340) (`Damp`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L360) (`Damp`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L39) (`ValueAt`, `cs`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L852) (`DampContinuously`)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L27) (`cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L224) (`Damp`, `ValueAt`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L95)<br>[osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L154) (`Lerp`) |
| `PathApproximator.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L3) (`BSplineToBezier`, `BSplineToPiecewiseLinear`, `BezierToPiecewiseLinear`, `CatmullToPiecewiseLinear`, `CircularArcToPiecewiseLinear`, `LinearToPiecewiseLinear`, ...) |
| `Precision.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L13) (`AlmostEquals`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L21) (`DOUBLE_EPSILON`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L532) (`AlmostEquals`)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L111) (`AlmostEquals`)<br>[osu-lazer/src/spm.rs](../crates/osu-lazer/src/spm.rs#L8) (`DOUBLE_EPSILON`)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L132) (`AlmostBigger`) |
| `RNG.cs` | [osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L613) (`Next`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L628) (`Next`) |

## osu/osu.Desktop

| Lazer file | Ported to |
|---|---|
| `OsuGameDesktop.cs` | [osu-app/src/stable.rs](../crates/osu-app/src/stable.rs#L35) (`cs`) |
| `Program.cs` | [osu-app/src/handoff.rs](../crates/osu-app/src/handoff.rs#L18) (`cs`) |

## osu/osu.Desktop/Updater

| Lazer file | Ported to |
|---|---|
| `VelopackUpdateManager.cs` | [osu-update/src/install.rs](../crates/osu-update/src/install.rs#L9) (`cs`)<br>[osu-update/src/release.rs](../crates/osu-update/src/release.rs#L7) (`cs`) |

## osu/osu.Desktop/Windows

| Lazer file | Ported to |
|---|---|
| `GameplayWinKeyBlocker.cs` | [osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L47) (`cs`)<br>[osu-app/tests/it/input_modes.rs](../crates/osu-app/tests/it/input_modes.rs#L44) (`updateBlocking`) |
| `Icons.cs` | [osu-lazer/src/results/textures.rs](../crates/osu-lazer/src/results/textures.rs#L3) |
| `WindowsKey.cs` | [osu-app/src/input_modes.rs](../crates/osu-app/src/input_modes.rs#L674) (`cs`) |

## osu/osu.Game

| Lazer file | Ported to |
|---|---|
| `OsuGame.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L233)<br>[osu-app/src/fps_view.rs](../crates/osu-app/src/fps_view.rs#L4) (`cs`)<br>[osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L87)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1046) (`cs`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L347)<br>[osu-app/src/lazer_replay.rs](../crates/osu-app/src/lazer_replay.rs#L55) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L399) (`PresentScore`, `cs`)<br>[osu-app/src/menu_screen/frame.rs](../crates/osu-app/src/menu_screen/frame.rs#L373) (`AttemptExit`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L942) (`AttemptExit`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L283) (`PresentScore`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L531) (`GetFrameworkConfigDefaults`)<br>[osu-app/src/track_fx.rs](../crates/osu-app/src/track_fx.rs#L61) (`cs`, `updateActiveState`)<br>[osu-app/tests/it/settings_io.rs](../crates/osu-app/tests/it/settings_io.rs#L41) (`GetFrameworkConfigDefaults`)<br>[osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L26) (`SHEAR`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L18) (`SHEAR`)<br>[osu-lazer/src/screen_fx.rs](../crates/osu-lazer/src/screen_fx.rs#L15) (`SIDE_OVERLAY_OFFSET_RATIO`, `cs`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L33) (`SCREEN_EDGE_MARGIN`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L23) (`SHEAR`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L408) (`Audio`)<br>[osu-lazer/tests/it/fps_counter.rs](../crates/osu-lazer/tests/it/fps_counter.rs#L92) (`cs`)<br>[osu-lazer/tests/it/pointer_cursor.rs](../crates/osu-lazer/tests/it/pointer_cursor.rs#L75) (`UpdateAfterChildren`)<br>[osu-lazer/tests/it/results_graph.rs](../crates/osu-lazer/tests/it/results_graph.rs#L44) |
| `OsuGameBase.cs` | [osu-app/src/lazer_profile.rs](../crates/osu-app/src/lazer_profile.rs#L161)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L648)<br>[osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L31) (`global_track_volume_adjust`)<br>[osu-audio/src/voice_tests.rs](../crates/osu-audio/src/voice_tests.rs#L127) (`SAMPLE_CONCURRENCY`)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L12) (`SFX_STEREO_STRENGTH`)<br>[osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L14) (`SAMPLE_DEBOUNCE_TIME`)<br>[osu-lazer/src/main_menu/events.rs](../crates/osu-lazer/src/main_menu/events.rs#L206) (`cs`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L50) (`SAMPLE_DEBOUNCE_TIME`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L310) (`cs`) |

## osu/osu.Game.Rulesets.Osu

| Lazer file | Ported to |
|---|---|
| `OsuRuleset.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L129) (`GetBeatmapAttributesForDisplay`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L279) (`ConvertFromLegacyMods`, `ConvertToLegacyMods`) |
| `OsuSkinComponents.cs` | [osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L346) (`FollowPoint`, `SliderBall`, `SliderFollowCircle`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L138) (`Cursor`, `CursorTrail`, `FollowPoint`, `SliderBall`, `SliderFollowCircle`, `SliderScorePoint`, ...) |

## osu/osu.Game.Rulesets.Osu/Beatmaps

| Lazer file | Ported to |
|---|---|
| `OsuBeatmapConverter.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L417) (`ConvertHitObject`) |
| `OsuBeatmapProcessor.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L489) (`PostProcess`, `PreProcess`)<br>[osu-core/src/stacking.rs](../crates/osu-core/src/stacking.rs#L13) (`ApplyStacking`) |

## osu/osu.Game.Rulesets.Osu/Configuration

| Lazer file | Ported to |
|---|---|
| `OsuRulesetConfigManager.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L642) |

## osu/osu.Game.Rulesets.Osu/Difficulty

| Lazer file | Ported to |
|---|---|
| `OsuDifficultyAttributes.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L86) |
| `OsuDifficultyCalculator.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L129) (`CreateDifficultyAttributes`, `SumCognitionDifficulty`) |
| `OsuLegacyScoreMissCalculator.cs` | [osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L41) (`Calculate`, `calculateMaximumComboBasedMissCount`, `calculateRelevantScoreComboPerObject`, `calculateScoreAtCombo`, `getLegacyScoreMultiplier`) |
| `OsuLegacyScoreSimulator.cs` | [osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L58) (`simulateHit`)<br>[osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L292) (`GetLegacyScoreMultiplier`) |
| `OsuPerformanceAttributes.cs` | [osu-lazer/src/results/perf_chart.rs](../crates/osu-lazer/src/results/perf_chart.rs#L26) (`GetAttributesForDisplay`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L79) |
| `OsuPerformanceCalculator.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L692)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L114) (`DifficultyToPerformance`, `PERFORMANCE_BASE_MULTIPLIER`, `PERFORMANCE_NORM_EXPONENT`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L128) (`CreatePerformanceAttributes`, `DifficultyToPerformance`, `calculateMissPenalty`, `calculateRateAdjustedApproachRate`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Evaluators

| Lazer file | Ported to |
|---|---|
| `FlashlightEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L944) (`EvaluateDifficultyOf`) |
| `ReadingEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L711) (`EvaluateDifficultyOf`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Evaluators/Aim

| Lazer file | Ported to |
|---|---|
| `AgilityEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L31) (`EvaluateDifficultyOf`) |
| `FlowAimEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L308) (`EvaluateDifficultyOf`) |
| `SnapAimEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L15) (`CalcAngleAcuteness`, `EvaluateDifficultyOf`, `calcAngleWideness`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Evaluators/Speed

| Lazer file | Ported to |
|---|---|
| `RhythmEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L489) (`EvaluateDifficultyOf`) |
| `SpeedEvaluator.cs` | [osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L411) (`EvaluateDifficultyOf`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Preprocessing

| Lazer file | Ported to |
|---|---|
| `OsuDifficultyHitObject.cs` | [osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L9) (`CalculateDoubleTapFeasibility`, `MIN_DELTA_TIME`, `NORMALISED_DIAMETER`, `NORMALISED_RADIUS`, `OpacityAt`, `OverallDifficulty`, ...) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Skills

| Lazer file | Ported to |
|---|---|
| `Aim.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L1464) (`CountTopWeightedSliders`, `DifficultyValue`, `GetDifficultSliders`, `getReducedStrainPeaks`) |
| `Flashlight.cs` | [osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L106) (`GetSize`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L124) (`DifficultyToPerformance`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L1947) (`DifficultyValue`) |
| `Reading.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L1805) (`DifficultyValue`, `GetTransformedDifficulties`) |
| `Speed.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L1697) (`RelevantObjectCount`) |

## osu/osu.Game.Rulesets.Osu/Difficulty/Utils

| Lazer file | Ported to |
|---|---|
| `LegacyScoreUtils.cs` | [osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L33) (`CalculateNestedScorePerObject`, `calculateSpinnerScore`) |

## osu/osu.Game.Rulesets.Osu/Judgements

| Lazer file | Ported to |
|---|---|
| `OsuHitCircleJudgementResult.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1629) (`CursorPositionAtHit`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L269) (`CursorPositionAtHit`) |
| `OsuSpinnerJudgementResult.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L226) (`TotalRotation`) |

## osu/osu.Game.Rulesets.Osu/Mods

| Lazer file | Ported to |
|---|---|
| `InputBlockingMod.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L288)<br>[osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L386) (`checkCorrectAction`, `flash_duration`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L717)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L86) (`ApplyToDrawableRuleset`, `Update`, `checkCorrectAction`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L391) (`checkCorrectAction`) |
| `OsuModAlternate.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L131)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L145) (`CheckValidNewAction`) |
| `OsuModAutopilot.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L38)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L441) (`ApplyToDrawableRuleset`, `Update`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L298) (`IncompatibleMods`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L48) |
| `OsuModBlinds.cs` | [osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L95) (`cs`)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L31) |
| `OsuModClassic.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L196) (`applyEarlyFading`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L524) (`ApplyToDrawableHitObject`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L28) (`cs`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1089) (`blockInputToObjectsUnderSliderHead`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L79) (`applyEarlyFading`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L541) (`usingHiddenFading`) |
| `OsuModDeflate.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L54) (`StartScale`) |
| `OsuModDifficultyAdjust.cs` | [osu-app/src/practice.rs](../crates/osu-app/src/practice.rs#L161)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L375)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L200) (`SettingDescription`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1437)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L136) (`ExtendedIconInformation`)<br>[osu-practice/src/api_mods.rs](../crates/osu-practice/src/api_mods.rs#L85) (`ExtendedLimits`) |
| `OsuModFlashlight.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L348) (`OsuFlashlight`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L51) (`FollowDelay`, `SizeMultiplier`, `cs`)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L12) (`DefaultFlashlightSize`, `default_follow_delay`, `scale_animation_speed`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L281) (`IncompatibleMods`) |
| `OsuModFreezeFrame.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L60) (`ApplyToBeatmap`) |
| `OsuModHardRock.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L497) (`ApplyToHitObject`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L3) (`cs`) |
| `OsuModHidden.cs` | [osu-app/src/hidden.rs](../crates/osu-app/src/hidden.rs#L13) (`FADE_OUT_DURATION_MULTIPLIER`, `cs`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L13) (`OnlyFadeApproachCircles`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L652)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L514) (`ApplyToBeatmap`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L225) (`OnlyFadeApproachCircles`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L412)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L14) (`FADE_OUT_DURATION_MULTIPLIER`, `OnlyFadeApproachCircles`, `cs`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L337)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L121) (`OnlyFadeApproachCircles`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L23) (`FADE_OUT_DURATION_MULTIPLIER`) |
| `OsuModMagnetised.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L52) (`AttractionStrength`) |
| `OsuModMirror.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L504) (`ApplyToHitObject`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L495) (`ApplyToHitObject`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L56) |
| `OsuModRandom.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L879) (`cs`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L521) (`ApplyToBeatmap`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L517) (`ApplyToBeatmap`, `getRandomOffset`, `getRelativeTargetAngle`, `shouldApplyFlowChange`, `shouldStartNewSection`) |
| `OsuModRelax.cs` | [osu-app/src/replay_source.rs](../crates/osu-app/src/replay_source.rs#L3) (`ApplyToPlayer`)<br>[osu-app/tests/it/relax_replay.rs](../crates/osu-app/tests/it/relax_replay.rs#L3) (`ApplyToPlayer`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L195) (`IncompatibleMods`)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L11) (`ApplyToPlayer`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L30) (`ApplyToPlayer`, `RELAX_LENIENCY`, `Update`, `changeState`, `handleHitCircle`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L46)<br>[osu-practice/src/replay_source.rs](../crates/osu-practice/src/replay_source.rs#L3) (`ApplyToPlayer`) |
| `OsuModSingleTap.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L133)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L147) (`CheckValidNewAction`) |
| `OsuModSpunOut.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L871) (`onSpinnerUpdate`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L307) (`IncompatibleMods`) |
| `OsuModStrictTracking.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1673) (`ApplyToDrawableHitObject`) |
| `OsuModSuddenDeath.cs` | [osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L55) (`cs`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L19) (`FailOnSliderTail`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L93) (`FailCondition`, `FailOnSliderTail`)<br>[osu-practice/src/replay_setup.rs](../crates/osu-practice/src/replay_setup.rs#L41) (`FailOnSliderTail`) |
| `OsuModTargetPractice.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L526) (`ApplyToBeatmap`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L653) (`ApplyToBeatmap`, `clampToPlayfield`, `generateBeats`, `getBeatsForTimingPoint`, `getClosestHitObject`, `getSamplesAtTime`, ...)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L603) (`ApplyToDifficulty`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L395) (`ApplyNormalVisibilityState`, `ApplyToHealthProcessor`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L11) (`ApplyNormalVisibilityState`, `undim_duration`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L538) (`ApplyNormalVisibilityState`) |
| `OsuModTouchDevice.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L50) |
| `OsuModTraceable.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L145) (`applySliderState`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L610) (`applySliderState`, `applyTraceableState`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L427) (`IncompatibleMods`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L1265) (`applySliderState`) |

## osu/osu.Game.Rulesets.Osu/Objects

| Lazer file | Ported to |
|---|---|
| `OsuHitObject.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L8) (`OBJECT_RADIUS`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L34) (`PREEMPT_MIN`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L234) (`ApplyDefaultsToSelf`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L47) (`PREEMPT_MIN`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L21) (`PREEMPT_MIN`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L17) (`OBJECT_DIMENSIONS`, `OBJECT_RADIUS`) |
| `Slider.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L91) (`CreateNestedHitObjects`, `Duration`, `PopulateNodeSamples`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L488) (`UpdateNestedSamples`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L42) (`ClassicSliderBehaviour`, `CreateHitWindows`, `CreateJudgement`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L355) (`CreateJudgement`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L998)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L286) (`ApplyDefaultsToSelf`) |
| `SliderEndCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L824) (`ApplyDefaultsToSelf`) |
| `SliderHeadCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L65)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1526) (`CreateJudgement`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L347) |
| `SliderRepeat.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L69) |
| `SliderTailCircle.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L930) (`CreateJudgement`, `LegacyTailJudgement`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L71)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1529) (`CreateJudgement`) |
| `SliderTick.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L67) (`ApplyDefaultsToSelf`) |
| `Spinner.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L199)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L497) (`CreateSpinningSamples`) |
| `SpinnerTick.cs` | [osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L53)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1559) (`MaximumJudgementOffset`) |

## osu/osu.Game.Rulesets.Osu/Objects/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableHitCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L81) (`UpdateHitStateTransforms`, `UpdateInitialTransforms`, `UpdateStartTimeStateTransforms`, `cs`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L854) (`UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L421) (`CheckForResult`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L615) (`UpdateHitStateTransforms`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L208) (`CheckForResult`, `HitReceptor`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L223) (`CheckForResult`, `LifetimeEnd`, `Shake`, `UpdateHitStateTransforms`, `UpdateStartTimeStateTransforms`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L737) (`CheckForResult`) |
| `DrawableOsuHitObject.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L24) (`applyDim`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1442) (`MissForcefully`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L74) (`applyDim`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L93) (`ApplyRepeatFadeIn`, `applyDim`) |
| `DrawableOsuJudgement.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L292) (`ApplyHitAnimations`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1201) (`ApplyHitAnimations`, `cs`) |
| `DrawableSlider.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L14) (`UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L623) (`Update`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L587) (`DimmablePieces`, `DisplayResult`, `UpdateAfterChildren`, `UpdateHitStateTransforms`, `cs`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L71) (`PlaySamples`, `Update`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L182) (`CheckForResult`, `Tracking`, `Update`, `UpdateAfterChildren`, `cs`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L261) (`Shake`, `Update`, `UpdateAfterChildren`) |
| `DrawableSliderBall.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L12) (`FOLLOW_AREA`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1065) (`UpdateProgress`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L24) (`FOLLOW_AREA`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L32) (`FOLLOW_AREA`) |
| `DrawableSliderHead.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L863)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L591)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L174) (`HitAction`, `ResultFor`) |
| `DrawableSliderRepeat.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1086) (`UpdateSnakingPosition`, `cs`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L522) (`UpdateSnakingPosition`) |
| `DrawableSliderTail.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L991) (`cs`) |
| `DrawableSliderTick.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L20) (`ANIM_DURATION`, `UpdateInitialTransforms`, `cs`)<br>[osu-app/src/hidden.rs](../crates/osu-app/src/hidden.rs#L15) (`ANIM_DURATION`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L157)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L16) (`ANIM_DURATION`) |
| `DrawableSpinner.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L16)<br>[osu-app/src/input.rs](../crates/osu-app/src/input.rs#L73) (`SpinsPerMinute`, `completedFullSpins`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L496) (`Progress`, `SpinsPerMinute`, `UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L33) (`Progress`, `UpdateAfterChildren`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1409) (`CurrentBonusScore`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L27) (`Update`, `progressUnclamped`, `spinning_sample_modulated_base_frequency`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L534) (`Update`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L502) (`SpinnerBonusMaxSampleInfo`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L198) (`CheckForResult`, `CurrentBonusScore`, `MaximumBonusScore`, `Progress`, `Update`, `completedFullSpins`, ...)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L206) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L785)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L215) (`updateBonusScore`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L36) |
| `DrawableSpinnerTick.cs` | [osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L372)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L452) (`TriggerResult`) |
| `SliderInputManager.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L607) (`PostProcessHeadJudgement`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L211) (`PostProcessHeadJudgement`, `updateTracking`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L176) (`IsMouseInFollowArea`, `PostProcessHeadJudgement`, `Tracking`, `TryJudgeNestedObject`, `Update`, `getFollowRadius`, ...)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L763) (`PostProcessHeadJudgement`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L913) (`updateTracking`)<br>[osu-lazer/src/playfield/slider_dev.rs](../crates/osu-lazer/src/playfield/slider_dev.rs#L25) (`TryJudgeNestedObject`, `Update`, `getFollowRadius`) |
| `SpinnerSpinHistory.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L121) (`ReportDelta`, `TotalRotation`) |

## osu/osu.Game.Rulesets.Osu/Objects/Drawables/Connections

| Lazer file | Ported to |
|---|---|
| `FollowPointConnection.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L220)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L29) (`SPACING`)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L24) (`GetFadeTimes`, `PREEMPT`, `SPACING`, `scheduleRefresh`)<br>[osu-lazer/tests/it/settings_effects.rs](../crates/osu-lazer/tests/it/settings_effects.rs#L263) (`scheduleRefresh`) |
| `FollowPointLifetimeEntry.cs` | [osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L29) (`refreshLifetimes`) |
| `FollowPointRenderer.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1310) |

## osu/osu.Game.Rulesets.Osu/Replays

| Lazer file | Ported to |
|---|---|
| `OsuAutoGenerator.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L15) (`MIN_FRAME_SEPARATION_FOR_ALTERNATING`, `cs`) |
| `OsuAutoGeneratorBase.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L17) (`SPIN_RADIUS`, `cs`) |
| `OsuFramedReplayInputHandler.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L253) (`CollectReplayInputs`) |
| `OsuReplayFrame.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L39) (`cs`) |

## osu/osu.Game.Rulesets.Osu/Scoring

| Lazer file | Ported to |
|---|---|
| `OsuHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L24) (`GetHealthIncreaseFor`, `currentComboResult`, `getHealthIncreaseFor`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L109) (`getHealthIncreaseFor`) |
| `OsuHitWindows.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L10) (`MISS_WINDOW`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L130) (`GREAT_WINDOW_RANGE`, `MEH_WINDOW_RANGE`, `OK_WINDOW_RANGE`, `SetDifficulty`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1184) |
| `OsuLegacyHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L167) (`EnumerateNestedHitObjects`, `GetHealthIncreaseFor`) |
| `OsuScoreMultiplierCalculatorV2.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L144)<br>[osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L323)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L374) (`doubleTimeMultiplier`, `easyMultiplier`, `flashlightMultiplier`, `halfTimeMultiplier`, `hiddenMultiplier`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L193) (`flashlightMultiplier`, `hiddenMultiplier`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L366)<br>[osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L332) (`CalculateFor`, `doubleTimeMultiplier`, `easyMultiplier`, `flashlightMultiplier`, `halfTimeMultiplier`)<br>[osu-practice/src/replay_setup.rs](../crates/osu-practice/src/replay_setup.rs#L64) |

## osu/osu.Game.Rulesets.Osu/Skinning

| Lazer file | Ported to |
|---|---|
| `FollowCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L414)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L626)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L927) (`updateStateTransforms`) |
| `SliderBody.cs` | [osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L38) (`DefaultDrawableSliderPath`) |
| `SnakingSliderBody.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L361) (`UpdateProgress`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L621) (`Refresh`, `UpdateProgress`, `setRange`) |

## osu/osu.Game.Rulesets.Osu/Skinning/Argon

| Lazer file | Ported to |
|---|---|
| `ArgonCursor.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L28) |
| `ArgonCursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L314)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L753) |
| `ArgonFollowCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L319)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L580) |
| `ArgonFollowPoint.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L636) |
| `ArgonJudgementPiece.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1233)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L822) (`PlayAnimation`, `cs`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L574) (`RingExplosion`) |
| `ArgonJudgementPieceSliderTickMiss.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L880) |
| `ArgonMainCirclePiece.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L63) (`updateStateTransforms`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L13) (`BORDER_THICKNESS`, `GRADIENT_THICKNESS`, `INNER_FILL_SIZE`, `INNER_GRADIENT_SIZE`, `OUTER_GRADIENT_SIZE`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L90) (`FlashPiece`)<br>[osu-lazer/src/argon/main_circle_piece.rs](../crates/osu-lazer/src/argon/main_circle_piece.rs#L51) (`updateStateTransforms`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L113) (`FlashPiece`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L1060) (`cs`) |
| `ArgonReverseArrow.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L596)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L612) (`Update`) |
| `ArgonSliderBall.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L566) |
| `ArgonSliderBody.cs` | [osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L180) |
| `ArgonSliderScorePoint.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L559) |
| `ArgonSpinner.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L674)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L87) (`LoadComplete`) |
| `ArgonSpinnerDisc.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L770)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L288) (`Update`, `updateStateTransforms`) |
| `ArgonSpinnerProgressArc.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L439) (`Update`, `load`)<br>[osu-ui/src/emit.rs](../crates/osu-ui/src/emit.rs#L174) (`ProgressFill`)<br>[osu-ui/src/node.rs](../crates/osu-ui/src/node.rs#L245) (`ProgressFill`)<br>[osu-ui/src/tree.rs](../crates/osu-ui/src/tree.rs#L1404) (`ProgressFill`) |
| `ArgonSpinnerRingArc.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L405) (`Update`, `load`) |
| `ArgonSpinnerTicks.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L368) (`load`) |

## osu/osu.Game.Rulesets.Osu/Skinning/Default

| Lazer file | Ported to |
|---|---|
| `CirclePiece.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L938)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L165) |
| `DefaultApproachCircle.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L526) |
| `DefaultFollowCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L484) |
| `DefaultReverseArrow.cs` | [osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L651) (`Update`) |
| `DefaultSliderBall.cs` | [osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L805) (`trackingChanged`) |
| `DefaultSpinner.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L119) (`LoadComplete`) |
| `DefaultSpinnerDisc.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L355) (`Update`, `updateDiscColour`, `updateStateTransforms`) |
| `DrawableSliderPath.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L201)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L34) (`BORDER_PORTION`, `GRADIENT_PORTION`) |
| `ExplodePiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L89) |
| `FlashPiece.cs` | [osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L136) (`Update`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L53) |
| `GlowPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L38) |
| `KiaiFlash.cs` | [osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L101) (`OnNewBeat`)<br>[osu-lazer/tests/it/circle_states.rs](../crates/osu-lazer/tests/it/circle_states.rs#L105) |
| `MainCirclePiece.cs` | [osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L92)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L64) (`updateStateTransforms`) |
| `NumberPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L68) |
| `SpinnerFill.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L145) (`AccentColour`) |
| `SpinnerRotationTracker.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L31) (`Rotation`, `Update`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L33) (`Rotation`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L191) (`AddRotation`, `Tracking`, `lastAngle`, `mousePosition`)<br>[osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L322) (`AddRotation`) |
| `SpinnerSpmCalculator.cs` | [osu-lazer/src/spm.rs](../crates/osu-lazer/src/spm.rs#L5) (`SetRotation`, `resetState`, `spm_count_duration`) |
| `SpinnerTicks.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L174) (`AccentColour`) |
| `TrianglesPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L11) |

## osu/osu.Game.Rulesets.Osu/Skinning/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyApproachCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L127)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L252) |
| `LegacyCursor.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L707) (`Expand`)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L28) (`Expand`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L406) (`cs`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L31) (`REVOLUTION_DURATION`, `pressed_scale`) |
| `LegacyCursorParticles.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L101) (`cs`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L736)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L731)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L747)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L319) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L817) (`Update`)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L29) (`SpewDirection`, `handleInput`) |
| `LegacyCursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L310) (`Update`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L758) (`cs`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L34) (`cs`, `disjoint_trail_time_separation`, `lastTrailTime`) |
| `LegacyFollowCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L195)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L122)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L841) (`OnSliderPress`) |
| `LegacyMainCirclePiece.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L568) (`LoadComplete`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L14) (`cs`, `updateStateTransforms`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L94)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L91) (`LoadComplete`, `load`, `updateStateTransforms`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L297) (`load`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L409) (`LoadComplete`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L48) |
| `LegacyNewStyleSpinner.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L531)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L696)<br>[osu-skin/tests/synthetic.rs](../crates/osu-skin/tests/synthetic.rs#L678) |
| `LegacyOldStyleSpinner.cs` | [osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L387) (`getMetreHeight`) |
| `LegacyReverseArrow.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L165)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L366) (`load`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L422) (`Update`) |
| `LegacySliderBall.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L188)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L356) (`cs`)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L80) (`UpdateAfterChildren`, `load`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L369) (`onHitObjectApplied`) |
| `LegacySliderBody.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L135) (`lighten`)<br>[osu-lazer/src/legacy/slider.rs](../crates/osu-lazer/src/legacy/slider.rs#L49) (`GetBodyAccentColour`, `LegacyDrawableSliderPath`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L666)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L73) (`LegacyDrawableSliderPath`) |
| `LegacySpinner.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L577) (`UpdateStateTransforms`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L513) (`Size`, `bonusCounter`, `onCompletedChanged`, `spin`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L859)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L460) (`UpdateStateTransforms`)<br>[osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L99) (`LoadComplete`, `cs`, `onCompletedChanged`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L25) (`SPRITE_SCALE`) |
| `OsuLegacySkinTransformer.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L240) (`cs`)<br>[osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L168) (`IsProvidingLegacyResources`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L109)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L613)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L173)<br>[osu-app/tests/it/map_skin_compare.rs](../crates/osu-app/tests/it/map_skin_compare.rs#L140) (`IsProvidingLegacyResources`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L310) (`cs`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L21) (`GetDrawableComponent`, `LEGACY_CIRCLE_RADIUS`, `MAX_FOLLOW_CIRCLE_AREA_SIZE`, `hasHitCircle`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L343) (`GetConfig`) |

## osu/osu.Game.Rulesets.Osu/Statistics

| Lazer file | Ported to |
|---|---|
| `AccuracyHeatmap.cs` | [osu-lazer/src/results/heatmap.rs](../crates/osu-lazer/src/results/heatmap.rs#L30) (`FindRelativeHitPosition`) |

## osu/osu.Game.Rulesets.Osu/UI

| Lazer file | Ported to |
|---|---|
| `ClickAction.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L117) (`Ignore`) |
| `DrawableOsuRuleset.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L415) (`CreateResumeOverlay`)<br>[osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L236) (`load`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L616)<br>[osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L484) (`load`)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L251) (`CreateResumeOverlay`)<br>[osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L136) (`GameplayStartTime`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L58) (`GameplayStartTime`)<br>[osu-app/tests/it/resume_tests.rs](../crates/osu-app/tests/it/resume_tests.rs#L1679) (`CreateResumeOverlay`, `GameplayStartTime`)<br>[osu-lazer/src/delayed_resume.rs](../crates/osu-lazer/src/delayed_resume.rs#L270) (`CreateResumeOverlay`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L371) (`cs`)<br>[osu-lazer/tests/it/stable_tools.rs](../crates/osu-lazer/tests/it/stable_tools.rs#L206) |
| `LegacyHitPolicy.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1290) (`CheckHittable`, `HandleHit`) |
| `OsuPlayfield.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1276) (`cs`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1131) (`OsuHitObjectLifetimeEntry`)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L15) (`BASE_SIZE`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/playfield/border.rs](../crates/osu-lazer/src/playfield/border.rs#L41) (`ApplyCircleSizeToPlayfieldBorder`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L192) (`onNewResult`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L215) (`onDrawableHitObjectLoaded`, `onNewResult`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L95) (`RegisterPool`) |
| `OsuPlayfieldAdjustmentContainer.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L753)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L201)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L119) (`ScalingContainer`)<br>[osu-render/src/layout.rs](../crates/osu-render/src/layout.rs#L20) |
| `OsuResumeOverlay.cs` | [osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L42) (`cs`)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L426) (`LocalCursor`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L347) (`OsuClickToResumeCursor`, `cs`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L366) (`cs`)<br>[osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L128) (`OsuClickToResumeCursor`, `PopIn`, `PopOut`, `cs`) |
| `ReplayAnalysisOverlay.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L89) (`initialise`, `requireDisplay`) |
| `ReplayAnalysisSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L279)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L347) (`DisplayLength`) |
| `StartTimeOrderedHitPolicy.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1329) (`CheckHittable`, `HandleHit`) |

## osu/osu.Game.Rulesets.Osu/UI/Cursor

| Lazer file | Ported to |
|---|---|
| `CursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L303) (`AddTrail`, `addPart`, `cs`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L774) (`addPart`)<br>[osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L504)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L30) (`AddTrail`, `CursorScale`, `FadeDuration`, `OnMouseMove`, `TrailDrawNode`, `TrailPart`, ...)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L433) (`cs`)<br>[osu-lazer/tests/it/skin_sweep.rs](../crates/osu-lazer/tests/it/skin_sweep.rs#L436) |
| `OsuCursor.cs` | [osu-app/src/app/window_events.rs](../crates/osu-app/src/app/window_events.rs#L245) (`CalculateCursorScale`)<br>[osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L475)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L697) (`CalculateCursorScale`, `CurrentRotation`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L25) (`DefaultCursor`, `SIZE`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L181) (`CurrentExpandedScale`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L383) (`CalculateCursorScale`) |
| `OsuCursorContainer.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L621)<br>[osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L654)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L66) (`downCount`, `updateExpandedState`) |
| `SkinnableCursor.cs` | [osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L27) (`pressed_scale`, `released_scale`) |

## osu/osu.Game.Rulesets.Osu/UI/ReplayAnalysis

| Lazer file | Ported to |
|---|---|
| `AnalysisFrameEntry.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L51) |
| `AnalysisMarker.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L453) (`OnApply`) |
| `ClickMarker.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L155) (`load`) |
| `CursorPathContainer.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L316) (`Update`, `load`) |
| `FrameMarker.cs` | [osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L226) |

## osu/osu.Game.Rulesets.Osu/Utils

| Lazer file | Ported to |
|---|---|
| `OsuHitObjectGenerationUtils.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L120) (`CalculatePossibleMovementBounds`, `FlipSliderInPlaceHorizontally`, `GeneratePositionInfos`, `IsHitObjectOnBeat`, `ObjectPositionInfo`, `RandomGaussian`, ...) |

## osu/osu.Game/Audio

| Lazer file | Ported to |
|---|---|
| `HitSampleInfo.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L108) (`LookupNames`, `With`)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L24) (`LookupNames`) |

## osu/osu.Game/Audio/Effects

| Lazer file | Ported to |
|---|---|
| `AudioFilter.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L32) (`MAX_LOWPASS_CUTOFF`)<br>[osu-audio/src/filter.rs](../crates/osu-audio/src/filter.rs#L18) (`Cutoff`, `MAX_LOWPASS_CUTOFF`, `getInitialCutoff`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L22) (`Cutoff`, `MAX_LOWPASS_CUTOFF`, `getInitialCutoff`) |

## osu/osu.Game/Beatmaps

| Lazer file | Ported to |
|---|---|
| `Beatmap.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L326) (`Bookmarks`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L66) (`Bookmarks`) |
| `BeatmapDifficulty.cs` | [osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L7)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L620) |
| `BeatmapDifficultyCache.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1180) (`cs`)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L25) (`cs`) |
| `BeatmapImporter.cs` | [osu-app/src/dropped.rs](../crates/osu-app/src/dropped.rs#L58) (`HandledExtensions`) |
| `BeatmapInfo.cs` | [osu-core/src/song.rs](../crates/osu-core/src/song.rs#L96) (`Difficulty`, `MD5Hash`) |
| `BeatmapInfoExtensions.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L719) (`cs`)<br>[osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L296) (`Match`)<br>[osu-lazer/src/song_select/query_tests.rs](../crates/osu-lazer/src/song_select/query_tests.rs#L476) (`AllowGameplayWithRuleset`) |
| `BeatmapManager.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1003) (`CanHide`)<br>[osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L241) (`Delete`, `DeleteVideos`, `RestoreAll`, `UndeleteAll`) |
| `BeatmapMetadata.cs` | [osu-core/src/song.rs](../crates/osu-core/src/song.rs#L87) (`ArtistUnicode`, `BackgroundFile`, `Source`, `Tags`, `TitleUnicode`, `UserTags`)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L628) |
| `BeatmapMetadataInfoExtensions.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L287) (`Match`) |
| `BeatmapOnlineStatus.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L804) (`GrantsPerformancePoints`) |
| `BeatmapPanelBackgroundTextureLoaderStore.cs` | [osu-app/src/panel_pictures.rs](../crates/osu-app/src/panel_pictures.rs#L33) (`limitTextureUploadSize`, `minimum_display_ratio`) |
| `BeatmapSetInfo.cs` | [osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L606) (`Protected`) |
| `FramedBeatmapClock.cs` | [osu-app/src/app/new_play.rs](../crates/osu-app/src/app/new_play.rs#L67)<br>[osu-app/src/audio_render.rs](../crates/osu-app/src/audio_render.rs#L33) (`WINDOWS_BASE_AUDIO_OFFSET`, `updatePlatformOffset`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L243) (`cs`)<br>[osu-app/src/offsets.rs](../crates/osu-app/src/offsets.rs#L82) (`cs`)<br>[osu-app/tests/it/practice_timing.rs](../crates/osu-app/tests/it/practice_timing.rs#L189) (`TotalAppliedOffset`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L26) (`WINDOWS_BASE_AUDIO_OFFSET`, `cs`)<br>[osu-lazer/tests/it/spinner_glow_pixels.rs](../crates/osu-lazer/tests/it/spinner_glow_pixels.rs#L34)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L426) (`updatePlatformOffset`) |
| `IBeatmap.cs` | [osu-app/src/loader.rs](../crates/osu-app/src/loader.rs#L49) (`cs`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L251) (`cs`) |
| `IBeatmapDifficultyInfo.cs` | [osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L54) (`DifficultyRange`, `DifficultyRangeInt`, `InverseDifficultyRange`) |
| `IBeatmapInfo.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L130) |
| `WorkingBeatmap.cs` | [osu-app/src/app/new_play.rs](../crates/osu-app/src/app/new_play.rs#L84) (`cs`)<br>[osu-app/src/loader.rs](../crates/osu-app/src/loader.rs#L23) (`GetVirtualTrack`, `cs`)<br>[osu-audio/src/voice_tests.rs](../crates/osu-audio/src/voice_tests.rs#L692) (`LoadTrack`) |
| `WorkingBeatmapCache.cs` | [osu-app/src/loader.rs](../crates/osu-app/src/loader.rs#L18) (`GetBeatmapTrack`, `cs`)<br>[osu-app/src/menu_screen/preview.rs](../crates/osu-app/src/menu_screen/preview.rs#L22) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L98) (`GetBeatmapTrack`)<br>[osu-audio/src/music.rs](../crates/osu-audio/src/music.rs#L102) (`cs`)<br>[osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L10) (`cs`) |

## osu/osu.Game/Beatmaps/ControlPoints

| Lazer file | Ported to |
|---|---|
| `ControlPointInfo.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L94) (`Add`, `BinarySearch`, `DeepClone`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L263) (`TimingPointAt`) |
| `DifficultyControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L35) |
| `EffectControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L55) |
| `SampleControlPoint.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L207) (`ApplyTo`, `DEFAULT`) |
| `TimingControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L12) |

## osu/osu.Game/Beatmaps/Drawables

| Lazer file | Ported to |
|---|---|
| `DifficultyIcon.cs` | [osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L84) (`cs`) |
| `DifficultySpectrumDisplay.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L832) |
| `StarRatingDisplay.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L561) |
| `UpdateableOnlineBeatmapSetCover.cs` | [osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L191) (`ctor`) |

## osu/osu.Game/Beatmaps/Formats

| Lazer file | Ported to |
|---|---|
| `Decoder.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L343) (`GetDecoder`) |
| `LegacyBeatmapDecoder.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L86) (`handleTimingPoints`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L82)<br>[osu-app/tests/it/menu_flow.rs](../crates/osu-app/tests/it/menu_flow.rs#L154)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L430) (`applyDefaults`, `handleEditor`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L29) (`CONTROL_POINT_LENIENCY`, `EARLY_VERSION_TIMING_OFFSET`, `ParseStreamInto`, `applySamples`, `defaultSampleBank`, `handleEditor`, ...)<br>[osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L242) (`handleTimingPoint`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L129) (`applyDifficultyRestrictions`, `handleDifficulty`, `handleMetadata`, `handleTimingControlPoint`)<br>[osu-menu/src/header.rs](../crates/osu-menu/src/header.rs#L81)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L273) (`EARLY_VERSION_TIMING_OFFSET`) |
| `LegacyBeatmapEncoder.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L31) (`FIRST_LAZER_VERSION`) |
| `LegacyDecoder.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L242) (`StripComments`)<br>[osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L225) (`CleanFilename`, `ParseStreamInto`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L54) (`HandleColours`, `MAX_COMBO_COLOUR_COUNT`, `ParseStreamInto`, `Section`, `ShouldSkipLine`, `SplitKeyVal`, ...) |
| `LegacyStoryboardDecoder.cs` | [osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L149) (`handleEvents`) |
| `Parsing.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L33) (`MAX_COORDINATE_VALUE`, `MAX_PARSE_VALUE`)<br>[osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L185) (`MAX_COORDINATE_VALUE`, `MAX_PARSE_VALUE`, `ParseDouble`, `ParseFloat`, `ParseInt`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L462) (`ParseFloat`) |

## osu/osu.Game/Beatmaps/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyControlPointInfo.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L164) (`Add`, `CheckAlreadyExisting`) |
| `LegacyHitSoundType.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L347) |
| `LegacyMods.cs` | [osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L303) |
| `LegacySampleBank.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L219)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L17) |

## osu/osu.Game/Beatmaps/Timing

| Lazer file | Ported to |
|---|---|
| `BreakPeriod.cs` | [osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L13) (`MIN_BREAK_DURATION`) |

## osu/osu.Game/Collections

| Lazer file | Ported to |
|---|---|
| `BeatmapCollection.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L142)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1429) (`ID`) |
| `CollectionToggleMenuItem.cs` | [osu-lazer/src/results/collections.rs](../crates/osu-lazer/src/results/collections.rs#L122) (`cs`) |
| `DeleteCollectionDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L730) |
| `DrawableCollectionList.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L121) |
| `DrawableCollectionListItem.cs` | [osu-lazer/src/results/collections.rs](../crates/osu-lazer/src/results/collections.rs#L261) (`cs`)<br>[osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L41) (`ItemTextBox`, `MatchingFilter`, `button_width`, `item_height`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L395) (`DeleteButton`) |
| `ManageCollectionsDialog.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L47) (`PopOut`, `cs`, `enter_duration`) |

## osu/osu.Game/Configuration

| Lazer file | Ported to |
|---|---|
| `BackgroundSource.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L335) |
| `HUDVisibilityMode.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L323)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L754) |
| `IntroSequence.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L331)<br>[osu-lazer/src/main_menu/intro_circles.rs](../crates/osu-lazer/src/main_menu/intro_circles.rs#L179) (`Start`) |
| `OsuConfigManager.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L314) (`cs`)<br>[osu-app/tests/it/settings_io.rs](../crates/osu-app/tests/it/settings_io.rs#L52) (`InitialiseDefaults`)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L30)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L21)<br>[osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L151) (`InitialiseDefaults`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L214) (`InitialiseDefaults`, `cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L37)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1323) |
| `RandomSelectAlgorithm.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L313)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L1576) (`Random`) |
| `ReleaseStream.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L325)<br>[osu-update/src/release.rs](../crates/osu-update/src/release.rs#L45) |
| `ScalingMode.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L611) (`Gameplay`)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L317)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L376)<br>[osu-lazer/src/screen_scaling.rs](../crates/osu-lazer/src/screen_scaling.rs#L1) |
| `ScreenshotFormat.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L327) |
| `SeasonalBackgroundMode.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L337) |
| `SessionStatics.cs` | [osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L142) (`LastAppliedOffsetScore`) |
| `ToolbarClockDisplayMode.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L38) |

## osu/osu.Game/Database

| Lazer file | Ported to |
|---|---|
| `LegacyCollectionImporter.cs` | [osu-app/src/stable_collections.rs](../crates/osu-app/src/stable_collections.rs#L15) (`cs`)<br>[osu-app/tests/it/collections_dialog_stable_import.rs](../crates/osu-app/tests/it/collections_dialog_stable_import.rs#L22) (`cs`)<br>[osu-library/src/stable_collections.rs](../crates/osu-library/src/stable_collections.rs#L45) (`cs`) |
| `LegacyScoreImporter.cs` | [osu-app/src/stable_scores.rs](../crates/osu-app/src/stable_scores.rs#L10) (`GetStableImportPaths`, `ImportFromStablePath`) |
| `StandardisedScoreMigrationTools.cs` | [osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L159) (`cs`) |

## osu/osu.Game/Extensions

| Lazer file | Ported to |
|---|---|
| `DrawableExtensions.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L207) (`Shake`) |
| `LanguageExtensions.cs` | [osu-lazer/src/lang.rs](../crates/osu-lazer/src/lang.rs#L54) (`TryParseCultureCode`) |

## osu/osu.Game/Graphics

| Lazer file | Ported to |
|---|---|
| `HSPAColour.cs` | [osu-app/src/legacy/mod.rs](../crates/osu-app/src/legacy/mod.rs#L235) (`ToColor4`)<br>[osu-lazer/src/argon/colour.rs](../crates/osu-lazer/src/argon/colour.rs#L60) (`ToColor4`) |
| `OsuColour.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L77) (`Blue0`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L796) (`ForHitResult`)<br>[osu-lazer/src/colour.rs](../crates/osu-lazer/src/colour.rs#L43) (`GreySeaFoam`, `GreySeaFoamDark`, `GreySeaFoamDarker`, `Red`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L22) (`ForModType`, `Orange0`, `Orange1`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L435) (`Yellow`)<br>[osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L37) (`Gray5`)<br>[osu-lazer/src/replay_timeline.rs](../crates/osu-lazer/src/replay_timeline.rs#L35) (`ForHitResult`)<br>[osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L34) (`ForRank`)<br>[osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L120) (`Blue`, `ForStarDifficulty`, `ForStarDifficultyText`, `STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF`, `STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF`)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L84) (`ForBeatmapSetOnlineStatus`) |
| `OsuFont.cs` | [osu-app/src/practice_ui.rs](../crates/osu-app/src/practice_ui.rs#L13) (`cs`) |
| `OsuIcon.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L57) (`Settings`)<br>[osu-ui/src/icons.rs](../crates/osu-ui/src/icons.rs#L71) (`OsuIconStore`) |
| `ParticleExplosion.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L256)<br>[osu-lazer/src/legacy/judgement.rs](../crates/osu-lazer/src/legacy/judgement.rs#L43) (`LoadComplete`, `ParticlePart`, `Restart`) |
| `ParticleSpewer.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L83)<br>[osu-lazer/src/playfield/particles.rs](../crates/osu-lazer/src/playfield/particles.rs#L38) (`FallingParticle`, `IsPresent`, `ParticleSpewerDrawNode`, `Update`) |
| `ScreenshotManager.cs` | [osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L55) (`cs`) |

## osu/osu.Game/Graphics/Backgrounds

| Lazer file | Ported to |
|---|---|
| `Background.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L547) (`BlurTo`, `cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L52) (`BlurTo`, `blurSigma`, `calculateBlurDownscale`)<br>[osu-render/tests/it/pictures.rs](../crates/osu-render/tests/it/pictures.rs#L142) (`BlurTo`) |
| `BeatmapBackground.cs` | [osu-app/src/menu_images.rs](../crates/osu-app/src/menu_images.rs#L56) (`cs`) |
| `SeasonalBackgroundLoader.cs` | [osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L70) (`cs`) |
| `SkinBackground.cs` | [osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L152) (`Equals`) |
| `Triangles.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L495)<br>[osu-render/src/builder.rs](../crates/osu-render/src/builder.rs#L1056) (`Draw`)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L198) (`CreateTriangle`, `Reset`, `TrianglesDrawNode`, `Update`, `getRandomPosition`) |
| `TrianglesV2.cs` | [osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L394) (`LoadComplete`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L996)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L122) (`CreateTriangle`, `Reset`, `TrianglesDrawNode`, `Update`, `addTriangles`, `createTriangle`) |

## osu/osu.Game/Graphics/Carousel

| Lazer file | Ported to |
|---|---|
| `Carousel.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L144) (`Activate`, `CurrentSelection`, `OnPressed`, `ScrollToSelection`, `Selection`, `Update`, ...)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L970) (`OnKeyDown`)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L11) (`offsetX`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L23) (`ScrollContainer`, `offsetX`) |
| `CarouselItem.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L61) |

## osu/osu.Game/Graphics/Containers

| Lazer file | Ported to |
|---|---|
| `BeatSyncedContainer.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1410) (`cs`)<br>[osu-app/src/menu_screen/preview.rs](../crates/osu-app/src/menu_screen/preview.rs#L362) (`cs`)<br>[osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L41) (`Update`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L91) (`Update`)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L76) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L283) (`Update`)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L41) |
| `HoldToConfirmContainer.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L11) (`AbortConfirm`, `BeginConfirm`)<br>[osu-app/tests/it/play_keys.rs](../crates/osu-app/tests/it/play_keys.rs#L5) (`BeginConfirm`)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L486) (`AbortConfirm`, `BeginConfirm`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L229) (`BeginConfirm`) |
| `LinkFlowContainer.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L441) (`AddLink`)<br>[osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L455) (`AddLink`) |
| `LogoTrackingContainer.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L408) (`cs`) |
| `OsuClickableContainer.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L493) (`load`) |
| `OsuFocusedOverlayContainer.cs` | [osu-app/src/lazer_profile.rs](../crates/osu-app/src/lazer_profile.rs#L307) (`OnPressed`)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L356) (`OnPressed`)<br>[osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L1027) (`OnPressed`) |
| `OsuHoverContainer.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L466) (`fadeIn`, `fadeOut`) |
| `OsuScrollContainer.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L284) (`OsuScrollbar`) |
| `OsuTextFlowContainer.cs` | [osu-ui/src/textflow.rs](../crates/osu-ui/src/textflow.rs#L128) (`AddArbitraryDrawable`, `ArbitraryDrawableWrapper`) |
| `ParallaxContainer.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L455) (`Update`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L347) (`Update`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L160) (`DEFAULT_PARALLAX_AMOUNT`, `Update`, `parallax_duration`) |
| `ReverseChildIDFillFlowContainer.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L1949) |
| `ScalingContainer.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L498) (`updateSize`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L1649)<br>[osu-lazer/src/screen_scaling.rs](../crates/osu-lazer/src/screen_scaling.rs#L134) (`updateSize`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L102)<br>[osu-lazer/src/ui_scale.rs](../crates/osu-lazer/src/ui_scale.rs#L1) (`ScalingDrawSizePreservingFillContainer`)<br>[osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L129) |
| `SectionsContainer.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L532) (`ScrollTo`, `Update`) |
| `ShakeContainer.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L117) (`ShakeDuration`) |
| `ShearAligningWrapper.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L421) (`Update`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L214) (`Update`) |
| `UprightAspectMaintainingContainer.cs` | [osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L149) (`keepUprightAndUnstretched`) |
| `UserDimContainer.cs` | [osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L5) (`BACKGROUND_FADE_DURATION`, `BREAK_LIGHTEN_AMOUNT`, `cs`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L541) (`UpdateVisuals`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L43) |
| `WaveContainer.cs` | [osu-lazer/src/drawer.rs](../crates/osu-lazer/src/drawer.rs#L19) (`SHADOW_OPACITY`)<br>[osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L70) (`APPEAR_DURATION`, `DISAPPEAR_DURATION`, `SHADOW_OPACITY`) |

## osu/osu.Game/Graphics/Cursor

| Lazer file | Ported to |
|---|---|
| `MenuCursorContainer.cs` | [osu-app/src/hub.rs](../crates/osu-app/src/hub.rs#L173)<br>[osu-app/src/lazer_replay.rs](../crates/osu-app/src/lazer_replay.rs#L30) (`cs`)<br>[osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1608) (`cs`)<br>[osu-app/src/menu_cursor.rs](../crates/osu-app/src/menu_cursor.rs#L26) (`cs`)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L16) (`OnMouseMove`, `playTapSample`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1321) (`Cursor`) |
| `OsuTooltipContainer.cs` | [osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L56)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L21) (`OsuTooltip`)<br>[osu-lazer/tests/it/tooltip.rs](../crates/osu-lazer/tests/it/tooltip.rs#L6) (`OsuTooltip`)<br>[osu-ui/src/tooltip.rs](../crates/osu-ui/src/tooltip.rs#L195) (`AppearDelay`) |

## osu/osu.Game/Graphics/Sprites

| Lazer file | Ported to |
|---|---|
| `GlowingDrawable.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L397)<br>[osu-ui/src/tree.rs](../crates/osu-ui/src/tree.rs#L1822) (`ComputeScreenSpaceDrawQuad`) |
| `OsuSpriteText.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L314) |

## osu/osu.Game/Graphics/UserInterface

| Lazer file | Ported to |
|---|---|
| `BackButton.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L121) (`PopIn`) |
| `DialogButton.cs` | [osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L138) (`LoadComplete`, `OnClick`, `selectionChanged`, `updateColour`) |
| `DrawableOsuMenuItem.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L76) (`updateState`) |
| `FPSCounter.cs` | [osu-app/src/fps_view.rs](../crates/osu-app/src/fps_view.rs#L120) (`cs`)<br>[osu-lazer/src/fps_counter.rs](../crates/osu-lazer/src/fps_counter.rs#L20) (`Update`, `idle_background_alpha`, `min_time_between_updates`, `spike_time_ms`)<br>[osu-lazer/tests/it/fps_counter.rs](../crates/osu-lazer/tests/it/fps_counter.rs#L3) (`Update`) |
| `FocusedTextBox.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L312)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L2104) (`OnPressed`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L447) (`OnPressed`)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L146) (`HoldFocus`) |
| `HotkeyDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L1095) |
| `HoverClickSounds.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L139) (`OnClick`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L488) (`OnClick`) |
| `HoverSampleDebounceComponent.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L130) (`OnHover`) |
| `HoverSampleSet.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L17) |
| `HoverSounds.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L89) (`PlayHoverSample`, `load`)<br>[osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L701)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L470) (`OnHover`) |
| `IconButton.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L999) |
| `LineGraph.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L76) (`GetYPosition`, `applyPath`) |
| `LoadingButton.cs` | [osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L104) (`load`) |
| `LoadingLayer.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L1083) |
| `LoadingSpinner.cs` | [osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L145) (`cs`) |
| `MenuItemType.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L22) |
| `Nub.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L356) |
| `OsuButton.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L549)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L316) |
| `OsuContextMenu.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L85) |
| `OsuDropdown.cs` | [osu-lazer/src/osu_dropdown.rs](../crates/osu-lazer/src/osu_dropdown.rs#L49) |
| `OsuMenu.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L89) (`cs`) |
| `OsuMenuItemSpacer.cs` | [osu-lazer/src/song_select/context_menu.rs](../crates/osu-lazer/src/song_select/context_menu.rs#L61) |
| `OsuSliderBar.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L527) (`DisplayAsPercentage`, `TooltipText`)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L818) (`TooltipText`) |
| `OsuTabControl.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L1556) |
| `OsuTextBox.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L234)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L35) (`LeftRightPadding`, `OnFocus`, `OnFocusLost`, `PlayFeedbackSample`, `sampleLastPlaybackTime`)<br>[osu-lazer/src/text_edit.rs](../crates/osu-lazer/src/text_edit.rs#L129) (`FeedbackSampleType`, `LengthLimit`, `NotifyInputError`, `OnCaretMoved`, `OnImeComposition`, `OnImeResult`, ...) |
| `RollingCounter.cs` | [osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L28) |
| `RoundedSliderBar.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L517) |
| `ScoreCounter.cs` | [osu-lazer/src/hud/counters.rs](../crates/osu-lazer/src/hud/counters.rs#L69) |
| `SearchTextBox.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L417) (`Current`) |
| `SegmentedGraph.cs` | [osu-ui/src/emit.rs](../crates/osu-ui/src/emit.rs#L571)<br>[osu-ui/src/segmented.rs](../crates/osu-ui/src/segmented.rs#L11) (`SegmentInfo`, `recalculateTiers`) |
| `ShearedButton.cs` | [osu-lazer/src/mod_select/add_preset.rs](../crates/osu-lazer/src/mod_select/add_preset.rs#L215)<br>[osu-lazer/src/mod_select/sheared_button.rs](../crates/osu-lazer/src/mod_select/sheared_button.rs#L15) (`CORNER_RADIUS`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L29) (`CORNER_RADIUS`) |
| `ShearedFilterTextBox.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1611) |
| `ShearedNub.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L31) (`CORNER_RADIUS`, `HEIGHT`, `updateDisplay`) |
| `ShearedRangeSlider.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1243) (`cs`) |
| `ShearedSliderBar.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1105) (`Update`, `UpdateAfterChildren`, `updateGlow`) |
| `ShearedToggleButton.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L120) (`LoadComplete`, `UpdateActiveState`) |
| `ShowMoreButton.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L126) (`ChevronIcon`) |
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
| `LineBufferedReader.cs` | [osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L49)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L415) |

## osu/osu.Game/IO/Legacy

| Lazer file | Ported to |
|---|---|
| `SerializationReader.cs` | [osu-library/src/stable_collections.rs](../crates/osu-library/src/stable_collections.rs#L147) (`cs`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L389) (`ReadByteArray`, `ReadString`) |

## osu/osu.Game/Input

| Lazer file | Ported to |
|---|---|
| `ConfineMouseTracker.cs` | [osu-app/tests/it/input_modes.rs](../crates/osu-app/tests/it/input_modes.rs#L102) (`updateConfineMode`) |
| `GameIdleTracker.cs` | [osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L333) (`cs`) |
| `IdleTracker.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L593) (`cs`)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L436) (`cs`) |
| `OsuConfineMouseMode.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L339) |

## osu/osu.Game/Input/Bindings

| Lazer file | Ported to |
|---|---|
| `GlobalActionContainer.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L187) (`cs`)<br>[osu-app/src/keys.rs](../crates/osu-app/src/keys.rs#L253) (`globalKeyBindings`)<br>[osu-lazer/src/actions.rs](../crates/osu-lazer/src/actions.rs#L60) (`Prioritised`, `songSelectKeyBindings`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L895) (`songSelectKeyBindings`) |

## osu/osu.Game/Localisation

| Lazer file | Ported to |
|---|---|
| `CommonStrings.cs` | [osu-lazer/src/song_select/collections.rs](../crates/osu-lazer/src/song_select/collections.rs#L136) (`ItemsCount`) |
| `DeleteConfirmationContentStrings.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L84) |
| `GeneralSettingsStrings.cs` | [osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L31) (`CheckingForUpdates`, `RunningLatestRelease`) |
| `MaintenanceSettingsStrings.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L501) (`AllOffsetsReset`, `DeletedAllModPresets`, `NoVideosFoundToDelete`, `RestoredAllDeletedModPresets`) |
| `ModSelectOverlayStrings.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L346) (`UnrankedExplanation`) |
| `NotificationsStrings.cs` | [osu-app/src/screenshot.rs](../crates/osu-app/src/screenshot.rs#L173) (`ScreenshotSaved`)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L27) (`DownloadingUpdate`, `UpdateReadyToInstall`)<br>[osu-lazer/tests/it/notification_toast.rs](../crates/osu-lazer/tests/it/notification_toast.rs#L29) (`ScreenshotSaved`) |
| `RulesetSettingsStrings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L434) (`HitAnimationsOsuTooltip`) |

## osu/osu.Game/Online

| Lazer file | Ported to |
|---|---|
| `DownloadState.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L90) |

## osu/osu.Game/Online/API

| Lazer file | Ported to |
|---|---|
| `APIAccess.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1328) (`LocalUser`) |
| `APIMod.cs` | [osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L106) (`ToMod`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L45) |
| `LocalUserState.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1419) (`cs`) |

## osu/osu.Game/Online/Chat

| Lazer file | Ported to |
|---|---|
| `DrawableLinkCompiler.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L431) (`cs`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L329) (`cs`) |

## osu/osu.Game/Online/Leaderboards

| Lazer file | Ported to |
|---|---|
| `DrawableRank.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L47) (`GetRankLetterColour`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L55) (`GetRankLetter`) |
| `LeaderboardSortMode.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L93) |
| `UpdateableRank.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L255) (`cs`) |

## osu/osu.Game/Online/Placeholders

| Lazer file | Ported to |
|---|---|
| `MessagePlaceholder.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L703) |

## osu/osu.Game/Overlays

| Lazer file | Ported to |
|---|---|
| `BeatmapListingOverlay.cs` | [osu-lazer/src/beatmap_listing.rs](../crates/osu-lazer/src/beatmap_listing.rs#L230) |
| `DialogOverlay.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L647) (`PopIn`)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L650)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L33) (`OnPressed`, `Push`, `closeOnMouseUp`, `cs`)<br>[osu-lazer/tests/it/dialog_behaviour.rs](../crates/osu-lazer/tests/it/dialog_behaviour.rs#L50) (`cs`) |
| `FullscreenOverlay.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L962) |
| `HoldToConfirmOverlay.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L104) (`audioVolume`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1044) |
| `MarqueeContainer.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L297) (`UpdateAfterChildren`) |
| `MusicController.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L59) (`NextTrack`, `getBeatmapSets`, `prev`)<br>[osu-app/src/menu_screen/preview.rs](../crates/osu-app/src/menu_screen/preview.rs#L375) (`TogglePause`, `prev`)<br>[osu-lazer/src/music.rs](../crates/osu-lazer/src/music.rs#L2) (`cs`)<br>[osu-lazer/src/track_audio.rs](../crates/osu-lazer/src/track_audio.rs#L204) (`Duck`, `DuckMomentarily`) |
| `NotificationOverlay.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L565) (`cs`)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L455) (`cs`)<br>[osu-lazer/src/changelog.rs](../crates/osu-lazer/src/changelog.rs#L91) (`load`)<br>[osu-lazer/src/drawer.rs](../crates/osu-lazer/src/drawer.rs#L17) (`TRANSITION_LENGTH`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L40) (`TRANSITION_LENGTH`, `WIDTH`)<br>[osu-lazer/src/notification/panel.rs](../crates/osu-lazer/src/notification/panel.rs#L39) (`load`) |
| `NotificationOverlayToastTray.cs` | [osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L47) (`Post`, `cs`, `load`)<br>[osu-lazer/tests/it/notification.rs](../crates/osu-lazer/tests/it/notification.rs#L220) (`forwardNotification`) |
| `OverlayColourProvider.cs` | [osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L36) |
| `OverlayColourScheme.cs` | [osu-lazer/src/changelog.rs](../crates/osu-lazer/src/changelog.rs#L25) (`Purple`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L46) (`Green`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L56) (`Purple`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L63) (`Aquamarine`) |
| `OverlayHeader.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L1078) (`cs`) |
| `RevertToDefaultButton.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L803) |
| `SettingsOverlay.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L415) (`ShowAtControl`) |
| `SettingsPanel.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L241) (`CONTENT_MARGINS`)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L270) (`CONTENT_PADDING`)<br>[osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L225) (`PopInSampleName`, `cs`) |
| `SettingsSearchTextBox.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L166)<br>[osu-lazer/src/text_box_view.rs](../crates/osu-lazer/src/text_box_view.rs#L151) |
| `SettingsToolboxGroup.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L25) |
| `UserProfileOverlay.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L62) |
| `VolumeOverlay.cs` | [osu-audio/src/samples.rs](../crates/osu-audio/src/samples.rs#L345) (`IsMuted`)<br>[osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L32) (`Adjust`, `Show`, `offset`, `schedulePopOut`) |
| `WaveOverlayContainer.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L64) (`HORIZONTAL_PADDING`, `PopIn`) |

## osu/osu.Game/Overlays/BeatmapListing

| Lazer file | Ported to |
|---|---|
| `SearchCategory.cs` | [osu-mirror/src/lib.rs](../crates/osu-mirror/src/lib.rs#L124) (`Any`) |

## osu/osu.Game/Overlays/Dialog

| Lazer file | Ported to |
|---|---|
| `PopupDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L27) (`ENTER_DURATION`, `PopIn`, `PopOut`) |
| `PopupDialogDangerousButton.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L454) (`DangerousConfirmContainer`, `cs`, `load`)<br>[osu-lazer/tests/it/dialog_behaviour.rs](../crates/osu-lazer/tests/it/dialog_behaviour.rs#L78) (`DangerousConfirmContainer`, `cs`) |

## osu/osu.Game/Overlays/Mods

| Lazer file | Ported to |
|---|---|
| `BeatmapAttributeTooltip.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L221) (`SetContent`, `updateDisplay`) |
| `IncompatibilityDisplayingModPanel.cs` | [osu-lazer/src/mod_select/button_tooltip.rs](../crates/osu-lazer/src/mod_select/button_tooltip.rs#L16) (`cs`) |
| `IncompatibilityDisplayingTooltip.cs` | [osu-lazer/src/mod_select/button_tooltip.rs](../crates/osu-lazer/src/mod_select/button_tooltip.rs#L64) (`cs`) |
| `ModButtonTooltip.cs` | [osu-lazer/src/mod_select/button_tooltip.rs](../crates/osu-lazer/src/mod_select/button_tooltip.rs#L2) (`cs`) |
| `ModCustomisationHeader.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L998) (`cs`) |
| `ModCustomisationPanel.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1033) (`cs`)<br>[osu-lazer/tests/it/mod_select_panel.rs](../crates/osu-lazer/tests/it/mod_select_panel.rs#L3) (`updateMods`) |
| `ModPanel.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1782) (`FilterTerms`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L397) (`updateFilterState`) |
| `ModPresetPanel.cs` | [osu-lazer/src/mod_select/preset_column.rs](../crates/osu-lazer/src/mod_select/preset_column.rs#L102) (`cs`)<br>[osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L29) (`FilterTerms`, `updateActiveState`) |
| `ModPresetRow.cs` | [osu-lazer/src/mod_select/preset_tooltip.rs](../crates/osu-lazer/src/mod_select/preset_tooltip.rs#L22) |
| `ModPresetTooltip.cs` | [osu-lazer/src/mod_select/preset_tooltip.rs](../crates/osu-lazer/src/mod_select/preset_tooltip.rs#L103) (`SetContent`) |
| `ModSelectColumn.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L890) (`ReceivePositionalInputAtSubTree`, `cs`)<br>[osu-lazer/src/mod_select/preset_column.rs](../crates/osu-lazer/src/mod_select/preset_column.rs#L21) (`WIDTH`) |
| `ModSelectOverlay.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L52) (`OnKeyDown`, `cs`, `distance`, `preselectMod`, `setTextBoxFocus`, `textSearchStartsActive`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1615) (`PopOut`) |
| `ModSelectPanel.cs` | [osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L15) (`CORNER_RADIUS`, `UpdateState`, `cs`) |
| `RankingInformationDisplay.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L207) (`EffectCounter`, `cs`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L419) (`HEIGHT`) |
| `ShearedOverlayContainer.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L48) (`PADDING`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L499) (`PopIn`, `PopOut`) |
| `UserModSelectOverlay.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L336) (`ComputeNewModsFromSelection`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L817) (`OnPressed`) |

## osu/osu.Game/Overlays/Mods/Input

| Lazer file | Ported to |
|---|---|
| `ClassicModHotkeyHandler.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1808) (`HandleModHotkeyPressed`, `mod_type_lookup`) |
| `ModSelectHotkeyStyle.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L319)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L427) (`Classic`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L259) |
| `SequentialModHotkeyHandler.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1798) (`Create`, `HandleModHotkeyPressed`) |

## osu/osu.Game/Overlays/Music

| Lazer file | Ported to |
|---|---|
| `MusicKeyBindingHandler.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1636) (`OnPressed`) |

## osu/osu.Game/Overlays/Notifications

| Lazer file | Ported to |
|---|---|
| `Notification.cs` | [osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L43) (`CORNER_RADIUS`, `cs`)<br>[osu-lazer/tests/it/notification_toast.rs](../crates/osu-lazer/tests/it/notification_toast.rs#L96) (`cs`) |
| `SimpleNotification.cs` | [osu-app/src/notice.rs](../crates/osu-app/src/notice.rs#L40) (`cs`) |

## osu/osu.Game/Overlays/OSD

| Lazer file | Ported to |
|---|---|
| `SpeedChangeToast.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L586) |

## osu/osu.Game/Overlays/Profile

| Lazer file | Ported to |
|---|---|
| `ProfileSection.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L66) |
| `UserGraph.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L329) (`UserGraphTooltip`, `UserGraphTooltipContent`, `UserLineGraph`) |

## osu/osu.Game/Overlays/Profile/Header

| Lazer file | Ported to |
|---|---|
| `BottomHeaderContainer.cs` | [osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L409) |
| `TopHeaderContainer.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L92) (`content_height`, `updateCoverState`) |

## osu/osu.Game/Overlays/Profile/Header/Components

| Lazer file | Ported to |
|---|---|
| `ExtendedDetails.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L264) (`getHitsPerPlay`)<br>[osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L70) (`updateStatistics`) |
| `MainDetails.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L90)<br>[osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L223) (`ScoreRankInfo`) |
| `MessageUserButton.cs` | [osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L295) |
| `ProfileActionsButton.cs` | [osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L326) |
| `ProfileHeaderButton.cs` | [osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L250) |
| `ProfileValueDisplay.cs` | [osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L201) |
| `RankGraph.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L269) (`GetTooltipContent`) |
| `ToggleCoverButton.cs` | [osu-lazer/src/profile_overlay/header.rs](../crates/osu-lazer/src/profile_overlay/header.rs#L348) |
| `TotalPlayTime.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L252) (`updateTime`) |

## osu/osu.Game/Overlays/Profile/Sections

| Lazer file | Ported to |
|---|---|
| `BeatmapMetadataContainer.cs` | [osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L314) |
| `PaginatedProfileSubsection.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L116) (`InitialItemsCount`, `ItemsPerPage`)<br>[osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L172) (`CreateContent`) |
| `ProfileItemContainer.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L124)<br>[osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L261) |
| `ProfileSubsectionHeader.cs` | [osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L47) (`load`) |

## osu/osu.Game/Overlays/Profile/Sections/Historical

| Lazer file | Ported to |
|---|---|
| `ChartProfileSubsection.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L426) (`fillZeroValues`) |
| `ProfileLineChart.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L88) (`createColumnTicks`, `createRowTicks`, `getTickInterval`) |
| `UserHistoryGraph.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L379) (`GetTooltipContent`) |

## osu/osu.Game/Overlays/Profile/Sections/Ranks

| Lazer file | Ported to |
|---|---|
| `DrawableProfileScore.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L120) (`performance_width`)<br>[osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L298) (`CreateDrawableAccuracy`, `createDrawablePerformance`, `load`) |
| `DrawableProfileWeightedScore.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L247)<br>[osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L366) (`CreateRightContent`) |
| `PaginatedScoreContainer.cs` | [osu-lazer/src/profile_overlay.rs](../crates/osu-lazer/src/profile_overlay.rs#L289) (`CreateDrawableItem`) |

## osu/osu.Game/Overlays/Settings

| Lazer file | Ported to |
|---|---|
| `MultiplierSettingsSlider.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1427) |
| `RulesetSettingsSubsection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L83) (`CreateHeader`) |
| `SettingsButton.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L237) |
| `SettingsButtonV2.cs` | [osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L265) |
| `SettingsEnumDropdown.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1452) |
| `SettingsItemV2.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L348) |
| `SettingsNumberBox.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1527) |
| `SettingsSection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L47) |
| `SettingsSubsection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L79) |
| `SidebarIconButton.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L924) (`load`) |

## osu/osu.Game/Overlays/Settings/Sections/Audio

| Lazer file | Ported to |
|---|---|
| `AudioDevicesSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L372) (`updateItems`) |
| `VolumeSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L468) (`cs`) |

## osu/osu.Game/Overlays/Settings/Sections/Gameplay

| Lazer file | Ported to |
|---|---|
| `AudioSettings.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L644) (`cs`) |
| `BeatmapSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L1168) |

## osu/osu.Game/Overlays/Settings/Sections/General

| Lazer file | Ported to |
|---|---|
| `InstallationSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L213) |
| `LanguageSettings.cs` | [osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L581)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L194) |
| `UpdateSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L199) |

## osu/osu.Game/Overlays/Settings/Sections/Graphics

| Lazer file | Ported to |
|---|---|
| `LayoutSettings.cs` | [osu-app/src/game.rs](../crates/osu-app/src/game.rs#L215)<br>[osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L35) (`bindPreviewEvent`, `updateScalingModeVisibility`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L187) (`updateScalingModeVisibility`)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L488) |
| `VideoSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L248) |

## osu/osu.Game/Overlays/Settings/Sections/Input

| Lazer file | Ported to |
|---|---|
| `KeyBindingConflictPopover.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L242) |
| `KeyBindingPanel.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L128) (`CreateSections`) |
| `KeyBindingRow.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L33) (`KeyBindingConflictInfo`) |
| `MouseSettings.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L505) (`LoadComplete`, `updateConfineMouseModeSettingVisibility`) |
| `VariantBindingsSubsection.cs` | [osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L132) |

## osu/osu.Game/Overlays/Settings/Sections/Maintenance

| Lazer file | Ported to |
|---|---|
| `CollectionsSettings.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L367) (`deleteAllCollections`) |
| `MassDeleteConfirmationDialog.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L731) |
| `ModPresetSettings.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L389) (`deleteAllModPresets`, `undeleteModPresets`) |

## osu/osu.Game/Overlays/Toolbar

| Lazer file | Ported to |
|---|---|
| `AnalogClockDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L1066) (`UpdateDisplay`) |
| `DigitalClockDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L1048) (`UpdateDisplay`) |
| `Toolbar.cs` | [osu-app/src/lazer_toolbar.rs](../crates/osu-app/src/lazer_toolbar.rs#L153) (`PopIn`)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L31) (`HEIGHT`, `PopIn`, `PopOut`, `transition_time`) |
| `ToolbarButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L33) (`PADDING`) |
| `ToolbarClock.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L48) (`LoadComplete`, `cycleDisplayMode`) |
| `ToolbarMusicButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L646) (`load`) |
| `ToolbarNotificationButton.cs` | [osu-app/src/game.rs](../crates/osu-app/src/game.rs#L1337)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L198) (`cs`) |
| `ToolbarOverlayToggleButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L945) (`cs`) |
| `ToolbarRulesetSelector.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L399) (`cs`) |
| `ToolbarUserButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L674) (`load`) |

## osu/osu.Game/Overlays/Volume

| Lazer file | Ported to |
|---|---|
| `MasterVolumeMeter.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L943) (`muteAdjustment`) |
| `MuteButton.cs` | [osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L731) (`cs`)<br>[osu-lazer/tests/it/volume_overlay.rs](../crates/osu-lazer/tests/it/volume_overlay.rs#L145) (`cs`) |
| `ScrollAdjustsVolume.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1402)<br>[osu-app/src/scroll_input.rs](../crates/osu-app/src/scroll_input.rs#L35) (`cs`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L249) (`OnScroll`) |
| `VolumeMeter.cs` | [osu-lazer/src/volume.rs](../crates/osu-lazer/src/volume.rs#L34) (`LABEL_SIZE`, `acceleration_multiplier`, `adjust`, `adjustFromDrag`, `adjust_step`, `max_acceleration`, ...) |

## osu/osu.Game/Rulesets/Difficulty

| Lazer file | Ported to |
|---|---|
| `DifficultyCalculator.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L345) (`Calculate`, `CalculateTimed`) |
| `PerformanceBreakdown.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L94)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L408) |

## osu/osu.Game/Rulesets/Difficulty/Preprocessing

| Lazer file | Ported to |
|---|---|
| `DifficultyHitObject.cs` | [osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L34) (`BaseObject`, `Next`, `Previous`) |

## osu/osu.Game/Rulesets/Difficulty/Skills

| Lazer file | Ported to |
|---|---|
| `HarmonicSkill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L1595) (`CountTopWeightedObjectDifficulties`, `DifficultyValue`) |
| `Skill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L1169) (`ObjectDifficulties`, `Process`) |
| `VariableLengthStrainSkill.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L385) (`GetCurrentStrainPeaks`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L35) (`CountTopWeightedStrains`, `GetCurrentStrainPeaks`, `StrainPeak`, `saveCurrentPeak`) |

## osu/osu.Game/Rulesets/Difficulty/Utils

| Lazer file | Ported to |
|---|---|
| `DiffUtils.cs` | [osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L25) (`BPMToMilliseconds`, `Erf`, `ErfInv`, `Logistic`, `MillisecondsToBPM`, `Norm`, ...) |

## osu/osu.Game/Rulesets/Judgements

| Lazer file | Ported to |
|---|---|
| `DrawableJudgement.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L229)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L512) (`runAnimation`) |
| `Judgement.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L19) (`DEFAULT_MAX_HEALTH_INCREASE`, `HealthIncreaseFor`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1230) (`MinResult`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L169) (`MinResult`) |
| `JudgementResult.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L249) (`GameplayRate`, `TimeOffset`) |

## osu/osu.Game/Rulesets/Mods

| Lazer file | Ported to |
|---|---|
| `MetronomeBeat.cs` | [osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L222) |
| `Mod.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L243) (`Icon`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L146) (`GetSettingTooltipText`, `ResetSettingsToDefaults`, `SettingDescription`, `UsesDefaultConfiguration`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L78) (`AdjustRank`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L104) (`ExtendedIconInformation`, `Ranked`) |
| `ModAccuracyChallenge.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L144)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1599) (`ApplyToScoreProcessor`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L218) (`SettingDescription`) |
| `ModAutoplay.cs` | [osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L316) |
| `ModBarrelRoll.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L233) (`SettingDescription`) |
| `ModCinema.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L130) (`ApplyToDrawableRuleset`, `ApplyToPlayer`) |
| `ModDaycore.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L105) (`cs`) |
| `ModDifficultyAdjust.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L74) (`ApplySettings`) |
| `ModDoubleTime.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L26)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L430)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L116) |
| `ModEasy.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L584) (`ApplyToDifficulty`)<br>[osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L60) (`ApplyToDifficulty`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L238) (`IncompatibleMods`) |
| `ModEasyWithExtraLives.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L222) (`Retries`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L405) (`PerformFail`, `Retries`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L520) (`Retries`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L210) (`SettingDescription`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L139) (`Retries`) |
| `ModExtensions.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L74) (`AsOrdered`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L93) (`AsOrdered`) |
| `ModFailCondition.cs` | [osu-app/src/args.rs](../crates/osu-app/src/args.rs#L177)<br>[osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L52) (`Restart`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L22) (`RestartOnFail`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L136) (`Restart`) |
| `ModFlashlight.cs` | [osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L18) (`BreakTimeScale`, `GetComboScaleFor`) |
| `ModHalfTime.cs` | [osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L368) (`SpeedChange`) |
| `ModHardRock.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L67) (`ApplyToDifficulty`) |
| `ModHidden.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L131) (`cs`) |
| `ModMuted.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L253) (`GetSettingTooltipText`) |
| `ModNightcore.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L70) (`cs`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L786) |
| `ModNoFail.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L408) (`PerformFail`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L264) (`IncompatibleMods`) |
| `ModPerfect.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L95) |
| `ModPreset.cs` | [osu-lazer/src/mod_select/presets.rs](../crates/osu-lazer/src/mod_select/presets.rs#L19) (`Mods`) |
| `ModRateAdjust.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L191) (`SettingDescription`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L128) (`ExtendedIconInformation`) |
| `ModRelax.cs` | [osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L289) |
| `ModScoreV2.cs` | [osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L171) |
| `ModSuddenDeath.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L91) |
| `ModTimeRamp.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L244) (`ApplyToRate`, `SettingDescription`) |
| `ModType.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L10) (`Humanize`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L81) |
| `ModWithVisibilityAdjustment.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L650)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L132)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L135) (`FirstObject`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L153) (`FirstObject`) |

## osu/osu.Game/Rulesets/Objects

| Lazer file | Ported to |
|---|---|
| `HitObject.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L599) (`Position`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L492) (`ApplyDefaults`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L311) (`Samples`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L456) (`CreateHitSampleInfo`, `CreateSlidingSamples`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L108) (`MaximumJudgementOffset`, `StartTime`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L23) (`StartTime`) |
| `PathControlPoint.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L123) (`Position`)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L26) |
| `SliderEventGenerator.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L674) (`Generate`) |
| `SliderPath.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L149) (`PositionAt`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L880)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L54) |

## osu/osu.Game/Rulesets/Objects/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableHitObject.cs` | [osu-app/src/legacy/mod.rs](../crates/osu-app/src/legacy/mod.rs#L220) (`UpdateComboColour`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L267) (`UpdateComboColour`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L454) (`updateState`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L27) (`CalculateSamplePlaybackBalance`, `MINIMUM_SAMPLE_VOLUME`)<br>[osu-app/src/sounds/player.rs](../crates/osu-app/src/sounds/player.rs#L188) (`UpdateState`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L159) (`CalculateSamplePlaybackBalance`, `updateState`)<br>[osu-core/src/golden.rs](../crates/osu-core/src/golden.rs#L167) (`MINIMUM_SAMPLE_VOLUME`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1566) (`ApplyResult`, `UpdateState`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L254) (`ApplyResult`, `HitStateUpdateTime`, `UpdateInitialTransforms`, `UpdateResult`, `UpdateState`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L227) (`OnApply`)<br>[osu-lazer/src/legacy/spinner.rs](../crates/osu-lazer/src/legacy/spinner.rs#L214) (`OnApply`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L48) (`UpdateInitialTransforms`, `UpdateState`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L166) (`ApplyResult`, `HitStateUpdateTime`, `LoadComplete`, `Update`, `UpdateAfterChildren`, `UpdateSubTreeMasking`, ...)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L281) (`HitStateUpdateTime`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L63) (`Apply`, `ApplyResult`, `HitStateUpdateTime`, `OnApply`, `OnFree`, `UpdateSubTreeMasking`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L61) (`OnApply`) |

## osu/osu.Game/Rulesets/Objects/Legacy

| Lazer file | Ported to |
|---|---|
| `ConvertHitObjectParser.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L540) (`Parse`, `convertPathString`, `convertPathType`, `convertPoints`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L353) (`SampleBankInfo`, `convertSoundType`, `readCustomSampleBanks`) |
| `ConvertSlider.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L39) (`Distance`, `NodeSamples`, `Velocity`, `base_scoring_distance`) |
| `LegacyRulesetExtensions.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L387) (`GetPrecisionAdjustedBeatLength`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L109) (`CalculateScaleFromCircleSize`)<br>[osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L13) (`CalculateDifficultyPeppyStars`) |

## osu/osu.Game/Rulesets/Objects/Pooling

| Lazer file | Ported to |
|---|---|
| `PoolableDrawableWithLifetime.cs` | [osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L169) (`RemoveWhenNotAlive`) |
| `PooledDrawableWithLifetimeContainer.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L761) (`CheckChildrenLife`)<br>[osu-lazer/src/replay_analysis/mod.rs](../crates/osu-lazer/src/replay_analysis/mod.rs#L347) |

## osu/osu.Game/Rulesets/Objects/Types

| Lazer file | Ported to |
|---|---|
| `IHasComboInformation.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L102) (`NewCombo`) |
| `PathType.cs` | [osu-core/src/path.rs](../crates/osu-core/src/path.rs#L14) |

## osu/osu.Game/Rulesets/Replays

| Lazer file | Ported to |
|---|---|
| `AutoGenerator.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L13) (`KEY_UP_DELAY`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L33) (`KEY_UP_DELAY`) |
| `FramedReplayInputHandler.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L197) (`SetFrameFromTime`) |

## osu/osu.Game/Rulesets/Scoring

| Lazer file | Ported to |
|---|---|
| `DrainingHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L13) (`ApplyBeatmap`, `ComputeDrainRate`, `Update`, `min_health_target`, `minimum_health_error`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L808) (`Update`) |
| `HealthProcessor.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L123) (`Health`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L517) (`ApplyResultInternal`, `TriggerFailure`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L485) (`Health`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L258) (`Health`) |
| `HitEvent.cs` | [osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L11)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L103) |
| `HitEventExtensions.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L589) (`CalculateUnstableRate`)<br>[osu-judge/src/events.rs](../crates/osu-judge/src/events.rs#L61) (`CalculateUnstableRate`)<br>[osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L187) (`AffectsUnstableRate`, `CalculateAverageHitError`, `CalculateMedianHitError`, `CalculateUnstableRate`)<br>[osu-practice/src/practice_report.rs](../crates/osu-practice/src/practice_report.rs#L39) (`CalculateUnstableRate`)<br>[osu-practice/src/replay_analysis.rs](../crates/osu-practice/src/replay_analysis.rs#L74) (`AffectsUnstableRate`) |
| `HitResult.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L71)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L786) (`GetDescription`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L9)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L26)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L43) (`GetDescription`, `IsHit`, `IsTick`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L132) (`Great`) |
| `HitWindows.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L99) (`WindowFor`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L27) (`CanBeHit`, `ResultFor`)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L41) (`ResultFor`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L58) (`ResultFor`)<br>[osu-lazer/tests/it/circle_states.rs](../crates/osu-lazer/tests/it/circle_states.rs#L43) (`ResultFor`) |
| `JudgementProcessor.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L446) (`cs`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L440) (`SimulateAutoplay`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L280) (`EnumerateHitObjects`, `SimulateAutoplay`) |
| `LegacyDrainingHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L82) (`ComputeDrainRate`, `GetHealthIncreaseFor`, `HpMultiplierNormal`) |
| `ScoreMultiplierCalculator.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L369) (`CalculateFor`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L375) (`CalculateFor`) |
| `ScoreProcessor.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L118) (`GetDisplayScore`, `TotalScore`)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L119) (`RankFromScore`)<br>[osu-app/src/screens.rs](../crates/osu-app/src/screens.rs#L305) (`RankFromScore`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L153) (`Accuracy`, `ApplyResultInternal`, `COMBO_EXPONENT`, `Combo`, `GetBaseScoreForResult`, `GetBonusScoreChange`, ...)<br>[osu-lazer/src/hud/feed.rs](../crates/osu-lazer/src/hud/feed.rs#L172) (`HighestCombo`)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L943) (`cs`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L65) (`AccuracyCutoffFromRank`)<br>[osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L206) (`COMBO_EXPONENT`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L501) (`Accuracy`) |

## osu/osu.Game/Rulesets/Scoring/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyScoreAttributes.cs` | [osu-pp/src/diff/legacy.rs](../crates/osu-pp/src/diff/legacy.rs#L108) (`AccuracyScore`, `BonusScore`, `BonusScoreRatio`, `ComboScore`, `MaxCombo`) |

## osu/osu.Game/Rulesets/UI

| Lazer file | Ported to |
|---|---|
| `DrawableRuleset.cs` | [osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L134) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1145)<br>[osu-app/src/offscreen.rs](../crates/osu-app/src/offscreen.rs#L72) (`GameplayStartTime`)<br>[osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L317)<br>[osu-app/tests/it/resume_input.rs](../crates/osu-app/tests/it/resume_input.rs#L113) (`cs`)<br>[osu-audio/src/samples.rs](../crates/osu-audio/src/samples.rs#L319) (`cs`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L296) (`GameplayStartTime`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L308) (`GameplayStartTime`) |
| `FrameStabilityContainer.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L391) (`UpdateSubTree`)<br>[osu-app/src/timed.rs](../crates/osu-app/src/timed.rs#L219) (`UpdateSubTree`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L256) (`applyFrameStability`, `updateClock`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L16) (`applyFrameStability`, `updateClock`)<br>[osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L249) (`applyFrameStability`)<br>[osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L585) (`UpdateSubTree`)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L178) (`UpdateSubTree`) |
| `GameplayCursorContainer.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L25) |
| `HitObjectContainer.cs` | [osu-lazer/src/hit_object_order.rs](../crates/osu-lazer/src/hit_object_order.rs#L22) (`Compare`) |
| `JudgementPooler.cs` | [osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L384) (`DrawableJudgementPool`) |
| `ModIcon.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L1351) (`updateExtendedInformation`)<br>[osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L322) (`updateExtendedInformation`)<br>[osu-lazer/src/profile_overlay/sections.rs](../crates/osu-lazer/src/profile_overlay/sections.rs#L385)<br>[osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L126) (`load`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L36) (`MOD_ICON_SIZE`) |
| `ModSwitchTiny.cs` | [osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L405) (`updateExtendedInformation`) |
| `ModTooltip.cs` | [osu-lazer/src/song_select/footer_tooltips.rs](../crates/osu-lazer/src/song_select/footer_tooltips.rs#L71) (`SetContent`) |
| `Playfield.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L143) (`DisplayJudgements`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L468) (`GamefieldToScreenSpace`) |
| `PlayfieldBorder.cs` | [osu-lazer/src/playfield/border.rs](../crates/osu-lazer/src/playfield/border.rs#L69) (`updateStyle`) |
| `PlayfieldBorderStyle.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L315) |
| `ReplayRecorder.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L186) (`RecordFrame`) |
| `RulesetInputManager.cs` | [osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L457) (`cs`)<br>[osu-app/src/timed.rs](../crates/osu-app/src/timed.rs#L180) (`Handle`) |

## osu/osu.Game/Scoring

| Lazer file | Ported to |
|---|---|
| `HitResultDisplayStatistic.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L267) |
| `Score.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L166) (`Files`)<br>[osu-lazer/tests/it/song_select_score_rows.rs](../crates/osu-lazer/tests/it/song_select_score_rows.rs#L148) (`IsPerfect`) |
| `ScoreInfo.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L216) (`HitEvents`)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1219) (`HitEvents`)<br>[osu-app/src/lazer_scores.rs](../crates/osu-app/src/lazer_scores.rs#L7)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L86) (`HitEvents`)<br>[osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L207) (`HitEvents`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L179)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L956)<br>[osu-pp/src/diff/perf.rs](../crates/osu-pp/src/diff/perf.rs#L36) (`LegacyTotalScore`)<br>[osu-pp/src/legacy_score.rs](../crates/osu-pp/src/legacy_score.rs#L35) (`Accuracy`, `LegacyTotalScore`, `MaxCombo`, `TotalScore`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L503) (`LegacyTotalScore`) |
| `ScoreInfoExtensions.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L301) (`GetDisplayScore`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L295) (`GetDisplayScore`, `convertStandardisedToClassic`, `getDisplayScore`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L242) (`convertStandardisedToClassic`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L243) (`GetMaximumAchievableCombo`, `GetStatisticsForDisplay`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L107) (`IsPerfect`, `OrderByCriteria`) |
| `ScoreManager.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1421) (`GetBindableTotalScore`) |
| `ScoreRank.cs` | [osu-app/src/lazer_scores.rs](../crates/osu-app/src/lazer_scores.rs#L55)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L13) |

## osu/osu.Game/Scoring/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyReplaySoloScoreInfo.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L150) (`FromScore`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L74) |
| `LegacyScoreDecoder.cs` | [osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L379) (`Parse`)<br>[osu-app/src/stable_scores.rs](../crates/osu-app/src/stable_scores.rs#L240) (`Parse`)<br>[osu-practice/src/replay_setup.rs](../crates/osu-practice/src/replay_setup.rs#L198) (`Parse`)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L425) (`Parse`, `readCompressedData`, `readLegacyReplay`) |
| `LegacyScoreEncoder.cs` | [osu-app/src/replays.rs](../crates/osu-app/src/replays.rs#L7)<br>[osu-replay/src/lib.rs](../crates/osu-replay/src/lib.rs#L609) (`Encode`, `compress`, `replayStringContent`) |

## osu/osu.Game/Screens

| Lazer file | Ported to |
|---|---|
| `BackgroundScreen.cs` | [osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L164) (`Update`, `x_movement_amount`) |
| `Loader.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L330) (`getIntroSequence`) |
| `OsuScreen.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L518) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L896) (`OnExiting`)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L501) (`cs`)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L293) (`cs`)<br>[osu-lazer/tests/it/player_loader_slice.rs](../crates/osu-lazer/tests/it/player_loader_slice.rs#L488) (`OnExiting`)<br>[osu-lazer/tests/it/results_slice.rs](../crates/osu-lazer/tests/it/results_slice.rs#L381) (`OnExiting`) |
| `OsuScreenStack.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1515) (`cs`)<br>[osu-app/src/lazer_select/play_background.rs](../crates/osu-app/src/lazer_select/play_background.rs#L5) (`setParallax`) |

## osu/osu.Game/Screens/Backgrounds

| Lazer file | Ported to |
|---|---|
| `BackgroundScreenBeatmap.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L684) (`cs`)<br>[osu-app/src/lazer_select/play_background.rs](../crates/osu-app/src/lazer_select/play_background.rs#L58) (`DimmableBackground`, `cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L30) (`cs`) |
| `BackgroundScreenDefault.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1565) (`LoadComplete`)<br>[osu-app/src/menu_bg.rs](../crates/osu-app/src/menu_bg.rs#L253) (`Next`)<br>[osu-app/src/offscreen_screens.rs](../crates/osu-app/src/offscreen_screens.rs#L147) (`Next`)<br>[osu-lazer/src/main_menu/background.rs](../crates/osu-lazer/src/main_menu/background.rs#L12) (`Next`, `background_count`, `createBackground`, `displayNext`, `getBackgroundTextureName`) |

## osu/osu.Game/Screens/Edit

| Lazer file | Ported to |
|---|---|
| `BookmarkController.cs` | [osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L467) (`cs`) |

## osu/osu.Game/Screens/Footer

| Lazer file | Ported to |
|---|---|
| `ScreenBackButton.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L45) (`BUTTON_WIDTH`) |
| `ScreenFooter.cs` | [osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L52)<br>[osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L367) (`UpdateSubTreeMasking`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L31) (`HEIGHT`, `PopOut`, `RegisterActiveOverlayContainer`, `clearActiveOverlayContainer`, `delay_per_button`, `transition_duration`, ...)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L296) (`StartTrackingLogo`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L29) (`HEIGHT`) |
| `ScreenFooterButton.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L35) (`AppearFromBottom`, `CORNER_RADIUS`, `DisappearToBottom`, `OnClick`, `UpdateDisplay`) |
| `ScreenStackFooter.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L186) (`cs`) |

## osu/osu.Game/Screens/Menu

| Lazer file | Ported to |
|---|---|
| `ButtonArea.cs` | [osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L537) (`ButtonSystemState`) |
| `ButtonSystem.cs` | [osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L375) (`OnKeyDown`, `OnPressed`, `SetOsuLogo`, `StopSamplePlayback`, `goBack`, `onOsuLogo`, ...) |
| `HoldToExitGameOverlay.cs` | [osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L174) (`Abort`, `OnPressed`, `OnReleased`) |
| `IntroCircles.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L197) (`load`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1420)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L114) (`LogoArriving`) |
| `IntroScreen.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L192) (`AllowGlobalTrackControl`, `LogoArriving`, `OnResuming`, `StartTrack`, `cs`, `ensureEventuallyArrivingAtMenu`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1387) (`OnResuming`, `StartTrack`, `load`)<br>[osu-app/tests/it/menu_sounds.rs](../crates/osu-app/tests/it/menu_sounds.rs#L93) (`OnResuming`)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L380) (`cs`)<br>[osu-library/src/lib.rs](../crates/osu-library/src/lib.rs#L536) (`load`) |
| `IntroTriangles.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L667) (`cs`)<br>[osu-lazer/src/main_menu/intro.rs](../crates/osu-lazer/src/main_menu/intro.rs#L356) (`TrianglesIntroSequence`)<br>[osu-lazer/src/main_menu/intro_any.rs](../crates/osu-lazer/src/main_menu/intro_any.rs#L186) |
| `IntroWelcome.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L686) (`LogoArriving`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1426) (`LogoArriving`) |
| `LogoVisualisation.cs` | [osu-lazer/src/main_menu/intro_welcome.rs](../crates/osu-lazer/src/main_menu/intro_welcome.rs#L75)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L120) (`VisualisationDrawNode`, `updateAmplitudes`) |
| `MainMenu.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L439) (`HideOverlaysOnEnter`, `OnExiting`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L421) (`cs`)<br>[osu-app/tests/it/menu_sounds.rs](../crates/osu-app/tests/it/menu_sounds.rs#L111) (`OnExiting`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L239)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L242) (`LogoArriving`, `OnEntering`, `OnSuspending`, `cs`)<br>[osu-lazer/tests/it/main_menu_slice.rs](../crates/osu-lazer/tests/it/main_menu_slice.rs#L297) |
| `MainMenuButton.cs` | [osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L295) (`HandlePositionalInput`, `LoadComplete`, `OnHover`, `OnHoverLost`, `OnNewBeat`, `Update`, ...) |
| `MenuSideFlashes.cs` | [osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L86) (`OnNewBeat`) |
| `MenuTipDisplay.cs` | [osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L515) (`LoadComplete`)<br>[osu-lazer/src/main_menu/tips.rs](../crates/osu-lazer/src/main_menu/tips.rs#L119) (`ShowNextTip`) |
| `OsuLogo.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L72) (`cs`)<br>[osu-lazer/src/main_menu/intro_circles.rs](../crates/osu-lazer/src/main_menu/intro_circles.rs#L293) (`PlayIntro`)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L289) (`AppendAnimatingAction`, `HandlePositionalInput`, `OnNewBeat`, `PlayIntro`) |
| `SongTicker.cs` | [osu-app/src/offscreen_screens.rs](../crates/osu-app/src/offscreen_screens.rs#L134)<br>[osu-lazer/src/main_menu/ticker.rs](../crates/osu-lazer/src/main_menu/ticker.rs#L22) (`show`) |

## osu/osu.Game/Screens/OnlinePlay/Matchmaking/RankedPlay

| Lazer file | Ported to |
|---|---|
| `ResultsScreen.cs` | [osu-app/src/app/window_events.rs](../crates/osu-app/src/app/window_events.rs#L52) (`OnPressed`)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1176) (`cs`)<br>[osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L1528) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L689) (`OnExiting`, `cs`)<br>[osu-app/src/menu_screen/stable_impl.rs](../crates/osu-app/src/menu_screen/stable_impl.rs#L424)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L314) (`OnRetry`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L70)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L29) (`cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L41) |

## osu/osu.Game/Screens/Play

| Lazer file | Ported to |
|---|---|
| `ArgonKeyCounter.cs` | [osu-lazer/src/hud/keys.rs](../crates/osu-lazer/src/hud/keys.rs#L14) (`Activate`, `Deactivate`, `load`) |
| `BeatmapMetadataDisplay.cs` | [osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L213) (`cs`) |
| `BreakOverlay.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L281) (`Update`, `updateDisplay`) |
| `BreakTracker.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L332) (`IsBreakTime`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L542) (`cs`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L294) (`cs`, `updateBreakTime`) |
| `ComboEffects.cs` | [osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L41) (`firstBreakTime`, `onComboChange`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L194)<br>[osu-app/src/sounds/player.rs](../crates/osu-app/src/sounds/player.rs#L237) (`cs`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L255) |
| `DelayedResumeOverlay.cs` | [osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L618) (`Update`)<br>[osu-lazer/src/delayed_resume.rs](../crates/osu-lazer/src/delayed_resume.rs#L21) (`PopIn`, `PopOut`, `Update`, `countdown_time`, `inner_size`, `load`, ...) |
| `FailAnimationContainer.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L476) (`Start`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L88) (`Start`, `cs`)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L727) (`Start`)<br>[osu-app/src/sounds/mod.rs](../crates/osu-app/src/sounds/mod.rs#L40) (`load`)<br>[osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L24) (`duration`)<br>[osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L865) (`Start`, `Stop`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L155) (`Start`, `Update`, `applyToPlayfield`, `duration`) |
| `FailOverlay.cs` | [osu-app/tests/it/esc_play.rs](../crates/osu-app/tests/it/esc_play.rs#L99)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L264) (`load`) |
| `GameplayClockContainer.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L649) (`cs`) |
| `GameplayMenuOverlay.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L400) (`updateInfoText`)<br>[osu-app/src/app/window_events.rs](../crates/osu-app/src/app/window_events.rs#L36) (`OnPressed`)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L166) (`Handle`, `OnPressed`, `PopIn`, `PopOut`, `updateInfoText`) |
| `GameplayScrollWheelHandling.cs` | [osu-app/src/app/window_events.rs](../crates/osu-app/src/app/window_events.rs#L141)<br>[osu-app/src/scroll_input.rs](../crates/osu-app/src/scroll_input.rs#L40) (`cs`) |
| `HUDOverlay.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L66) (`cs`)<br>[osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L1174) (`updateVisibility`)<br>[osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L79)<br>[osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L148) (`LoadComplete`)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L219) (`cs`, `updateVisibility`) |
| `HotkeyRetryOverlay.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L416)<br>[osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L57) (`OnPressed`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L136) |
| `LocalUserPlayingState.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L1191) |
| `MasterGameplayClockContainer.cs` | [osu-app/src/app/new_play.rs](../crates/osu-app/src/app/new_play.rs#L154) (`findEarliestStartTime`)<br>[osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L131) (`MINIMUM_SKIP_TIME`)<br>[osu-app/tests/it/play_keys.rs](../crates/osu-app/tests/it/play_keys.rs#L131) (`Skip`)<br>[osu-app/tests/it/storyboard_lead_in.rs](../crates/osu-app/tests/it/storyboard_lead_in.rs#L3) (`findEarliestStartTime`)<br>[osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L30) (`findEarliestStartTime`) |
| `PauseOverlay.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L650)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L719) |
| `Player.cs` | [osu-app/src/app/attach.rs](../crates/osu-app/src/app/attach.rs#L89) (`load`)<br>[osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L108) (`Pause`, `cs`, `onFail`, `updateGameplayState`)<br>[osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L136) (`Pause`, `PauseCooldownActive`, `RestartCount`, `Resume`, `cs`, `updatePauseOnFocusLostState`)<br>[osu-app/src/app/outcome.rs](../crates/osu-app/src/app/outcome.rs#L4) (`PauseCooldownActive`, `PauseCooldownDuration`, `cs`)<br>[osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L322) (`Pause`, `Restart`)<br>[osu-app/src/app/restart_tests.rs](../crates/osu-app/src/app/restart_tests.rs#L88) (`PauseCooldownActive`)<br>[osu-app/src/app/retry_sync_tests.rs](../crates/osu-app/src/app/retry_sync_tests.rs#L5) (`Restart`)<br>[osu-app/src/app/window_events.rs](../crates/osu-app/src/app/window_events.rs#L167) (`OnDeactivated`, `Pause`, `updatePauseOnFocusLostState`)<br>[osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L75) (`cs`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L19) (`createOverlayComponents`, `cs`)<br>[osu-app/src/game.rs](../crates/osu-app/src/game.rs#L1082) (`cs`)<br>[osu-app/src/game/tests.rs](../crates/osu-app/src/game/tests.rs#L225) (`OnEntering`)<br>[osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L636)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L529) (`CreateResults`, `cs`)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L55) (`OnExiting`, `cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L925) (`cs`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L150) (`IsBreakTime`, `cs`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L379) (`Exit`, `cs`)<br>[osu-app/src/screens.rs](../crates/osu-app/src/screens.rs#L1085) (`cs`)<br>[osu-app/tests/it/break_fail_oracle_audio.rs](../crates/osu-app/tests/it/break_fail_oracle_audio.rs#L131) (`OnExiting`)<br>[osu-app/tests/it/hud_score_health.rs](../crates/osu-app/tests/it/hud_score_health.rs#L112) (`cs`)<br>[osu-app/tests/it/input_modes.rs](../crates/osu-app/tests/it/input_modes.rs#L65) (`updateGameplayState`)<br>[osu-app/tests/it/resume_tests.rs](../crates/osu-app/tests/it/resume_tests.rs#L318) (`Pause`, `PauseCooldownActive`, `cs`, `updatePauseOnFocusLostState`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L116) (`Exit`, `Pause`, `Restart`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L654) (`CheckModsAllowFailure`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1591)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L224) (`CheckModsAllowFailure`)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L381) (`createOverlayComponents`, `cs`)<br>[osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L535) (`IsBreakTime`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L328) (`cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L162) (`BackgroundParallaxAmount`) |
| `PlayerLoader.cs` | [osu-app/src/app/attach.rs](../crates/osu-app/src/app/attach.rs#L133) (`cs`)<br>[osu-app/src/app/new_play.rs](../crates/osu-app/src/app/new_play.rs#L37) (`cs`, `prepareNewPlayer`)<br>[osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L83) (`ContentIn`)<br>[osu-app/src/game.rs](../crates/osu-app/src/game.rs#L1320) (`cs`, `prepareNewPlayer`)<br>[osu-app/src/game/tests.rs](../crates/osu-app/src/game/tests.rs#L159) (`OnSuspending`)<br>[osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L372) (`Update`, `cs`)<br>[osu-app/src/lazer_volume.rs](../crates/osu-app/src/lazer_volume.rs#L136) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L622) (`BACKGROUND_BLUR`, `OnExiting`, `OnSuspending`, `cs`)<br>[osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L163) (`prepareNewPlayer`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L349) (`OnExiting`, `QuickRestart`, `contentIn`, `prepareNewPlayer`)<br>[osu-app/src/updater.rs](../crates/osu-app/src/updater.rs#L681) (`cs`)<br>[osu-app/tests/it/play_keys.rs](../crates/osu-app/tests/it/play_keys.rs#L143) (`prepareNewPlayer`)<br>[osu-app/tests/it/resume_tests.rs](../crates/osu-app/tests/it/resume_tests.rs#L1422) (`prepareNewPlayer`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L168) (`OnExiting`)<br>[osu-audio/src/music.rs](../crates/osu-audio/src/music.rs#L38) (`prepareNewPlayer`)<br>[osu-lazer/src/notification.rs](../crates/osu-lazer/src/notification.rs#L141) (`cs`)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L388) (`contentIn`, `cs`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L39) |
| `ReplayPlayer.cs` | [osu-app/src/app/frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs#L547)<br>[osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L39) (`OnPressed`, `SeekInDirection`, `StepFrame`)<br>[osu-app/src/app/new_play.rs](../crates/osu-app/src/app/new_play.rs#L191) (`load`)<br>[osu-app/src/app/play_control.rs](../crates/osu-app/src/app/play_control.rs#L652) (`OnReleased`)<br>[osu-app/src/lazer_replay.rs](../crates/osu-app/src/lazer_replay.rs#L77) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L821)<br>[osu-app/src/offscreen.rs](../crates/osu-app/src/offscreen.rs#L120) (`StepFrame`)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L75) (`SeekInDirection`) |
| `ResumeOverlay.cs` | [osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L18) (`TRANSITION_TIME`) |
| `ScrollingMessage.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L81) (`Update`) |
| `SkipOverlay.cs` | [osu-app/src/app/sensitivity.rs](../crates/osu-app/src/app/sensitivity.rs#L711)<br>[osu-app/tests/it/skip_click.rs](../crates/osu-app/tests/it/skip_click.rs#L5) (`Button`)<br>[osu-lazer/src/hud/skip.rs](../crates/osu-lazer/src/hud/skip.rs#L44) (`LoadComplete`, `Update`) |
| `SoloPlayer.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L1184) (`cs`) |
| `SquareGraph.cs` | [osu-lazer/src/hud/default_progress.rs](../crates/osu-lazer/src/hud/default_progress.rs#L245) (`Column`, `Progress`, `RecreateGraph`, `recalculateValues`) |
| `SubmittingPlayer.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L339) (`cs`)<br>[osu-app/src/app/outcome.rs](../crates/osu-app/src/app/outcome.rs#L77) (`cs`)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L184) (`cs`) |

## osu/osu.Game/Screens/Play/Break

| Lazer file | Ported to |
|---|---|
| `BreakArrows.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L355) (`BreakArrows`, `Hide`, `Show`) |

## osu/osu.Game/Screens/Play/HUD

| Lazer file | Ported to |
|---|---|
| `ArgonAccuracyCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L159) |
| `ArgonComboCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L191)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L989) (`load`) |
| `ArgonHealthDisplay.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L230)<br>[osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L81) (`Update`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L538) (`onNewJudgement`)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L189) (`Flash`, `HealthChanged`, `finishMissDisplay`, `triggerMissDisplay`, `updateContentSize`, `updatePathProgress`) |
| `ArgonScoreCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L213) |
| `ArgonSongProgress.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L271) |
| `ArgonSongProgressGraph.cs` | [osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L55) (`Objects`) |
| `ArgonWedgePiece.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L913) |
| `DefaultHealthDisplay.cs` | [osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L328) (`Flash`) |
| `DefaultKeyCounter.cs` | [osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L421) (`load`, `updateGlowSprite`) |
| `DrawableGameplayLeaderboard.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L171) (`Update`, `cs`, `updateState`) |
| `DrawableGameplayLeaderboardScore.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L497) (`Update`, `cs`, `load`, `onExpanded`) |
| `FailingLayer.cs` | [osu-lazer/src/hud/failing.rs](../crates/osu-lazer/src/hud/failing.rs#L50) (`updateState`) |
| `GameplayScoreCounter.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L1172)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L858)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L444) (`load`, `updateDisplayScore`) |
| `HealthDisplay.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L534) (`onNewJudgement`)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L257) (`FinishInitialAnimation`, `startInitialAnimation`)<br>[osu-lazer/src/hud/legacy/health.rs](../crates/osu-lazer/src/hud/legacy/health.rs#L140) (`startInitialAnimation`) |
| `HoldForMenuButton.cs` | [osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L95) (`HoldButton`)<br>[osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L49) (`HoldButton`)<br>[osu-app/tests/it/resume_tests.rs](../crates/osu-app/tests/it/resume_tests.rs#L1722) (`cs`) |
| `InputTrigger.cs` | [osu-app/tests/it/key_overlay.rs](../crates/osu-app/tests/it/key_overlay.rs#L46) (`Activate`) |
| `KeyCounter.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L118) (`Activate`)<br>[osu-lazer/src/hud/textures.rs](../crates/osu-lazer/src/hud/textures.rs#L3) |
| `KeyCounterDisplay.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L231) (`cs`)<br>[osu-lazer/tests/no_alloc/hud.rs](../crates/osu-lazer/tests/no_alloc/hud.rs#L229) (`ConfigVisibility`) |
| `ModDisplay.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L166) (`ShowExtendedInformation`, `cs`)<br>[osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L196) (`updateDisplay`)<br>[osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L142) (`cs`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L34) (`MOD_ICON_SCALE`, `cs`) |
| `PerformancePointsCounter.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L559) (`cs`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L589) (`onJudgementChanged`) |
| `ReplayOverlay.cs` | [osu-app/src/app/keys_overlays.rs](../crates/osu-app/src/app/keys_overlays.rs#L21) (`OnPressed`)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L485) |
| `ReplaySettingsOverlay.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L363) |
| `SongProgressInfo.cs` | [osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L117) (`Update`, `formatTime`) |
| `SpectatorList.cs` | [osu-lazer/src/hud/spectators.rs](../crates/osu-lazer/src/hud/spectators.rs#L44) (`updateAppearance`) |

## osu/osu.Game/Screens/Play/HUD/ArgonHealthDisplayParts

| Lazer file | Ported to |
|---|---|
| `ArgonHealthDisplayBar.cs` | [osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L157) (`ApplyState`) |

## osu/osu.Game/Screens/Play/HUD/HitErrorMeters

| Lazer file | Ported to |
|---|---|
| `BarHitErrorMeter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L390)<br>[osu-lazer/src/hud/hit_error.rs](../crates/osu-lazer/src/hud/hit_error.rs#L225) (`JudgementLine`, `OnNewJudgement`, `createColourBars`, `getRelativeJudgementPosition`) |
| `LegacyBarHitErrorMeter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L313)<br>[osu-lazer/src/hud/legacy/hit_error.rs](../crates/osu-lazer/src/hud/legacy/hit_error.rs#L104) (`JudgementLine`, `OnNewJudgement`, `getRelativeJudgementPosition`) |

## osu/osu.Game/Screens/Play/Leaderboards

| Lazer file | Ported to |
|---|---|
| `GameplayLeaderboardScore.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L1059) |
| `SoloGameplayLeaderboardProvider.cs` | [osu-app/src/offscreen.rs](../crates/osu-app/src/offscreen.rs#L177)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L565) (`cs`)<br>[osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L309) (`cs`)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L478) |

## osu/osu.Game/Screens/Play/PlayerSettings

| Lazer file | Ported to |
|---|---|
| `BeatmapOffsetControl.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L496) (`OnPressed`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L551) (`cs`)<br>[osu-app/src/offsets.rs](../crates/osu-app/src/offsets.rs#L18) (`OnPressed`, `cs`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L194) (`GetOffsetExplanatoryText`, `applySuggestedOffset`, `computeSuggestedOffset`, `cs`, `currentChanged`, `scoreChanged`) |
| `PlaybackSettings.cs` | [osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L255) |

## osu/osu.Game/Screens/Ranking

| Lazer file | Ported to |
|---|---|
| `CollectionPopover.cs` | [osu-lazer/src/results/collections.rs](../crates/osu-lazer/src/results/collections.rs#L155) (`cs`) |
| `PanelState.cs` | [osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L30) |
| `ReplayDownloadButton.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L825) (`OnPressed`)<br>[osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L219) (`OnPressed`)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L350) (`OnPressed`)<br>[osu-lazer/tests/it/results_slice.rs](../crates/osu-lazer/tests/it/results_slice.rs#L331) (`cs`) |
| `RetryButton.cs` | [osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L306) (`cs`) |
| `ScorePanel.cs` | [osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L316) (`cs`) |
| `SoloResultsScreen.cs` | [osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L61) (`cs`) |

## osu/osu.Game/Screens/Ranking/Contracted

| Lazer file | Ported to |
|---|---|
| `ContractedPanelMiddleContent.cs` | [osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L502) |

## osu/osu.Game/Screens/Ranking/Expanded

| Lazer file | Ported to |
|---|---|
| `ExpandedPanelMiddleContent.cs` | [osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L204) (`load`)<br>[osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L350) (`cs`)<br>[osu-lazer/tests/it/results_slice.rs](../crates/osu-lazer/tests/it/results_slice.rs#L407) (`load`) |
| `PlayedOnText.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1295) (`cs`)<br>[osu-lazer/src/replay_overlay.rs](../crates/osu-lazer/src/replay_overlay.rs#L91) (`updateDisplay`) |

## osu/osu.Game/Screens/Ranking/Expanded/Accuracy

| Lazer file | Ported to |
|---|---|
| `AccuracyCircle.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L498) (`inverseEasing`) |

## osu/osu.Game/Screens/Ranking/Expanded/Statistics

| Lazer file | Ported to |
|---|---|
| `PerformanceStatistic.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L227) (`cs`)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L228) (`setPerformanceValue`)<br>[osu-lazer/src/results/statistics.rs](../crates/osu-lazer/src/results/statistics.rs#L179) (`cs`) |

## osu/osu.Game/Screens/Ranking/Statistics

| Lazer file | Ported to |
|---|---|
| `AverageHitError.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L244) |
| `HitEventTimingDistributionGraph.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L329) (`Bar`, `UpdateOffset`, `load`, `updateDisplay`) |
| `PerformanceBreakdownChart.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L1370) (`computePerformance`)<br>[osu-app/src/menu_screen/results_comparisons.rs](../crates/osu-app/src/menu_screen/results_comparisons.rs#L120) (`computePerformance`)<br>[osu-lazer/src/results/perf_chart.rs](../crates/osu-lazer/src/results/perf_chart.rs#L124) (`LoadComplete`, `setPerformance`)<br>[osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L79) (`computePerformance`)<br>[osu-pp/src/lib.rs](../crates/osu-pp/src/lib.rs#L417) (`computePerformance`) |
| `StatisticsPanel.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L11) (`cs`, `populateStatistics`)<br>[osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L166) (`cs`) |

## osu/osu.Game/Screens/RankingV2/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyRankingPanel.cs` | [osu-app/src/screens.rs](../crates/osu-app/src/screens.rs#L737) |

## osu/osu.Game/Screens/Select

| Lazer file | Ported to |
|---|---|
| `BeatmapCarousel.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L376) (`Filter`, `GetScrollTarget`, `GetSpacingBetweenPanels`, `HandleFilterCompleted`, `HandleItemActivated`, `HandleItemSelected`, ...)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L120) (`Filter`, `cs`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L483) (`cs`)<br>[osu-lazer/tests/it/song_select_logic.rs](../crates/osu-lazer/tests/it/song_select_logic.rs#L35) (`NextRandom`) |
| `BeatmapCarouselFilterGrouping.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L850) (`Run`)<br>[osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L414) (`ShouldGroupBeatmapsTogether`) |
| `BeatmapCarouselFilterMatching.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L312) (`CheckCriteriaMatch`, `cs`)<br>[osu-lazer/tests/it/song_select_logic.rs](../crates/osu-lazer/tests/it/song_select_logic.rs#L153)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L230) (`Filter`) |
| `BeatmapCarouselFilterSorting.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L447) (`compare`, `compareDifficulty`) |
| `BeatmapClearScoresDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L736) |
| `BeatmapDetailsArea.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L39) (`Header`, `load`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L830) (`cs`) |
| `BeatmapLeaderboardScore.cs` | [osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L293) (`cs`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L35) (`HEIGHT`, `IHasContextMenu`, `OnHover`, `RankLabel`, `ScoreComponentLabel`, `avatar_size`, ...) |
| `BeatmapLeaderboardWedge.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1267) (`cs`)<br>[osu-app/src/menu_screen/frame.rs](../crates/osu-app/src/menu_screen/frame.rs#L55) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L652) (`cs`)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L30) (`SPACING_BETWEEN_SCORES`, `SetScores`, `cs`, `load`, `updateScores`) |
| `BeatmapMetadataWedge.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L445) (`updateDisplay`)<br>[osu-lazer/src/song_select/details_metadata.rs](../crates/osu-lazer/src/song_select/details_metadata.rs#L27) (`MetadataDisplay`, `TagsLine`, `load`, `updateDisplay`) |
| `BeatmapTitleWedge.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L47) (`Statistic`, `UpdateDisplay`, `cs`, `updateDisplay`) |
| `CollectionDropdown.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1842) (`DrawableCollectionMenuItem`, `collectionsChanged`, `load`, `selectionChanged`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L643) (`selectionChanged`)<br>[osu-lazer/tests/it/song_select_collections.rs](../crates/osu-lazer/tests/it/song_select_collections.rs#L124) (`DrawableCollectionMenuItem`) |
| `FilterControl.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L933) (`load`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L27) (`AddToSearch`, `CreateCriteria`, `DifficultyRangeSlider`, `corner_radius`, `cs`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L27) (`HEIGHT_FROM_SCREEN_TOP`)<br>[osu-lazer/tests/it/song_select_sort_group.rs](../crates/osu-lazer/tests/it/song_select_sort_group.rs#L79) |
| `FilterCriteria.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L415) (`AllowConvertedBeatmaps`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L294) (`AllowConvertedBeatmaps`)<br>[osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L117) (`MatchMode`, `OptionalRange`, `OptionalTextFilter`, `SearchText`)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L26) (`OptionalRange`, `OptionalTextFilter`, `SearchText`) |
| `FilterQueryParser.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L309) (`ApplyQueries`, `tryUpdateCriteriaRange`, `tryUpdateLengthRange`)<br>[osu-lazer/src/song_select/query_dates.rs](../crates/osu-lazer/src/song_select/query_dates.rs#L142) (`TryUpdateCriteriaSet`, `tryParseBool`, `tryUpdateCriteriaRange`, `tryUpdateDateAgoRange`, `tryUpdateRankedDateRange`)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L61) (`tryUpdateCriteriaRange`, `tryUpdateLengthRange`) |
| `FooterButtonMods.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L257)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L30) (`BAR_HEIGHT`, `duration`, `mod_display_portion`, `updateDisplay`) |
| `FooterButtonOptions.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L993) (`beatmapChanged`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L415) (`Popover`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L520) (`Popover`, `beatmapChanged`)<br>[osu-lazer/src/song_select/options_popover.rs](../crates/osu-lazer/src/song_select/options_popover.rs#L122) (`Action`, `GetPopover`, `Popover`, `beatmapChanged`) |
| `FooterButtonRandom.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L511) (`updateText`) |
| `ISongSelect.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1308) (`PresentScore`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1082) (`AddToSearch`) |
| `LeftSideInteractionContainer.cs` | [osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L304) (`cs`)<br>[osu-lazer/tests/it/song_select_volume.rs](../crates/osu-lazer/tests/it/song_select_volume.rs#L25) (`cs`) |
| `LocalScoreDeleteDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L714) |
| `ModSpeedHotkeyHandler.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L518) (`ChangeSpeed`)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L118)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L459) (`ChangeSpeed`) |
| `NoResultsPlaceholder.cs` | [osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L35) (`cs`, `load`) |
| `Panel.cs` | [osu-lazer/src/song_select/panel.rs](../crates/osu-lazer/src/song_select/panel.rs#L13) (`CORNER_RADIUS`, `DURATION`, `active_x_offset`)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L309) (`ReceivePositionalInputAt`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L537) (`ReceivePositionalInputAt`) |
| `PanelBeatmap.cs` | [osu-lazer/src/song_select/panel_beatmap.rs](../crates/osu-lazer/src/song_select/panel_beatmap.rs#L12) (`HEIGHT`) |
| `PanelBeatmapSet.cs` | [osu-lazer/src/song_select/panel_background.rs](../crates/osu-lazer/src/song_select/panel_background.rs#L18) (`PrepareForUse`)<br>[osu-lazer/src/song_select/panel_set.rs](../crates/osu-lazer/src/song_select/panel_set.rs#L13) (`HEIGHT`, `cs`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L195) (`ContextMenuItems`)<br>[osu-lazer/tests/it/song_select_panel_menu.rs](../crates/osu-lazer/tests/it/song_select_panel_menu.rs#L13) (`ContextMenuItems`) |
| `PanelBeatmapStandalone.cs` | [osu-lazer/src/song_select/panel_standalone.rs](../crates/osu-lazer/src/song_select/panel_standalone.rs#L22) (`HEIGHT`, `SpreadDisplay`, `cs`)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L284) |
| `PanelGroup.cs` | [osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L16) (`HEIGHT`) |
| `PanelLocalRankDisplay.cs` | [osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L59) (`localScoresChanged`)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L152) (`cs`) |
| `PanelSetBackground.cs` | [osu-lazer/src/song_select/panel_background.rs](../crates/osu-lazer/src/song_select/panel_background.rs#L20) (`loadContentIfRequired`) |
| `SoloSongSelect.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1870) (`OnStart`, `cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L556) (`cs`)<br>[osu-app/tests/it/lazer_mods.rs](../crates/osu-app/tests/it/lazer_mods.rs#L46) (`OnStart`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L145) (`cs`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L1137) (`OnStart`)<br>[osu-lazer/tests/it/song_select_sort_group.rs](../crates/osu-lazer/tests/it/song_select_sort_group.rs#L147) (`OnStart`) |
| `SongSelect.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L521) (`cs`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L427) (`OnEntering`, `cs`)<br>[osu-app/src/menu_screen/preview.rs](../crates/osu-app/src/menu_screen/preview.rs#L323) (`cs`)<br>[osu-app/src/menu_screen/tests.rs](../crates/osu-app/src/menu_screen/tests.rs#L192) (`cs`)<br>[osu-app/src/screen_flow.rs](../crates/osu-app/src/screen_flow.rs#L271) (`OnExiting`, `startRequested`)<br>[osu-app/tests/it/screen_flow.rs](../crates/osu-app/tests/it/screen_flow.rs#L31) (`startRequested`)<br>[osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L60)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L26) (`updateBackgroundDim`)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L929) (`OnPressed`, `requestRecommendedSelection`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L379) (`CreateFooterButtons`, `Delete`, `cs`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L25) (`CORNER_RADIUS_HIDE_OFFSET`, `CreateFooterButtons`, `OnPressed`, `SELECTION_DEBOUNCE`, `Update`, `cs`, ...)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L80) (`SELECTION_DEBOUNCE`, `cs`)<br>[osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L21) (`WEDGE_CONTENT_MARGIN`) |
| `WedgeBackground.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L83) |

## osu/osu.Game/Screens/Select/Filter

| Lazer file | Ported to |
|---|---|
| `Operator.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L126) (`cs`) |
| `SortMode.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L755) (`cs`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L1491) |

## osu/osu.Game/Skinning

| Lazer file | Ported to |
|---|---|
| `ArgonProSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L255) (`GetSample`) |
| `ArgonSkin.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L23) (`SetDefaultConfiguration`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L26)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L253) (`GetSample`)<br>[osu-app/tests/it/skin_sounds.rs](../crates/osu-app/tests/it/skin_sounds.rs#L3) (`GetSample`)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L38) (`Configuration`) |
| `BeatmapSkinProvidingContainer.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L211) (`AllowTextureLookup`)<br>[osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L3)<br>[osu-app/tests/it/lazer_field.rs](../crates/osu-app/tests/it/lazer_field.rs#L545)<br>[osu-app/tests/it/map_skin_compare.rs](../crates/osu-app/tests/it/map_skin_compare.rs#L127)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L97) |
| `DefaultLegacySkin.cs` | [osu-app/tools/extract-lazer-assets/Program.cs](../crates/osu-app/tools/extract-lazer-assets/Program.cs#L34)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L95) (`cs`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L256) (`SetDefaultConfiguration`) |
| `ISkin.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L204) (`HasFont`) |
| `ISkinSource.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L416) (`GetConfig`)<br>[osu-lazer/src/hud/legacy/skin.rs](../crates/osu-lazer/src/hud/legacy/skin.rs#L577) (`GetConfig`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L199) (`FindProvider`, `GetConfig`, `HasFont`) |
| `LegacyAccuracyCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L177) |
| `LegacyBeatmapSkin.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L202) (`cs`)<br>[osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L189)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L381) (`GetSample`)<br>[osu-app/tests/it/map_skin_sounds.rs](../crates/osu-app/tests/it/map_skin_sounds.rs#L1)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L83) (`GetComboColour`) |
| `LegacyColourCompatibility.cs` | [osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L79) (`DisallowZeroAlpha`)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L17) (`DisallowZeroAlpha`) |
| `LegacyDefaultComboCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L210)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L836)<br>[osu-lazer/src/hud/legacy/counters.rs](../crates/osu-lazer/src/hud/legacy/counters.rs#L198) (`DisplayedCount`, `updateCount`, `updateLayout`) |
| `LegacyFont.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L68) |
| `LegacyHealthDisplay.cs` | [osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L124) (`LegacyMarker`, `Update`, `getFillColour`)<br>[osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L16)<br>[osu-lazer/src/hud/legacy/health.rs](../crates/osu-lazer/src/hud/legacy/health.rs#L194) (`LegacyMarker`, `cs`)<br>[osu-lazer/src/hud/legacy/skin.rs](../crates/osu-lazer/src/hud/legacy/skin.rs#L160) (`load`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L345) (`load`) |
| `LegacyJudgementPieceNew.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L255) |
| `LegacyJudgementPieceOld.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L244) (`PlayAnimation`)<br>[osu-lazer/src/legacy/judgement.rs](../crates/osu-lazer/src/legacy/judgement.rs#L326) (`PlayAnimation`) |
| `LegacyKeyCounter.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L23) (`transition_duration`) |
| `LegacyKeyCounterDisplay.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L34)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L855)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L358) |
| `LegacyKiaiFlashingDrawable.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L541) (`OnNewBeat`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L75)<br>[osu-lazer/src/legacy/circle.rs](../crates/osu-lazer/src/legacy/circle.rs#L36) (`flash_opacity`) |
| `LegacyScoreCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L163)<br>[osu-lazer/tests/it/settings_hud.rs](../crates/osu-lazer/tests/it/settings_hud.rs#L200) (`cs`) |
| `LegacySkin.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L66) (`STABLE_MAGIC_SCALE_FACTOR`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L332) (`GetSample`, `STABLE_MAGIC_SCALE_FACTOR`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L236) (`getLegacyLookupNames`)<br>[osu-lazer/src/hud/legacy/skin.rs](../crates/osu-lazer/src/hud/legacy/skin.rs#L310) (`GetConfig`, `GetTexture`)<br>[osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L336) (`cs`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L282) (`GetDrawableComponent`, `getJudgementAnimation`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L278) (`GetComboColour`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L15) (`AllowHighResolutionSprites`, `GetSample`, `GetTexture`, `UseCustomSampleBanks`)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L69) (`getFallbackSampleNames`)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L7) (`STABLE_MAGIC_SCALE_FACTOR`) |
| `LegacySkinDecoder.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L194) (`ParseLine`) |
| `LegacySkinExtensions.cs` | [osu-lazer/src/legacy/skin.rs](../crates/osu-lazer/src/legacy/skin.rs#L123) (`GetTextures`, `WithMaximumSize`)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L241) (`GetAnimation`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L25) (`GetAnimation`, `GetFontPrefix`, `getFrameLength`)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L61) (`WithMaximumSize`) |
| `LegacySkinTransformer.cs` | [osu-app/src/legacy/beatmap.rs](../crates/osu-app/src/legacy/beatmap.rs#L172) (`cs`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L385) (`GetSample`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L224) (`GetSample`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L384) (`GetSample`) |
| `LegacySongProgress.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L192) |
| `LegacySpriteText.cs` | [osu-lazer/src/hud/legacy/text.rs](../crates/osu-lazer/src/hud/legacy/text.rs#L70) (`cs`)<br>[osu-render/src/lazer_font.rs](../crates/osu-render/src/lazer_font.rs#L257) (`cs`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L377)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L85) (`LegacyGlyphStore`) |
| `MaxDimensionLimitedTextureLoaderStore.cs` | [osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L12) (`max_supported_texture_size`) |
| `PausableSkinnableSound.cs` | [osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L199) |
| `RealmBackedResourceStore.cs` | [osu-skin/src/files.rs](../crates/osu-skin/src/files.rs#L13) (`getPathForFile`, `initialiseFileCache`) |
| `Skin.cs` | [osu-app/src/settings.rs](../crates/osu-app/src/settings.rs#L497)<br>[osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L954) (`cs`)<br>[osu-lazer/tests/it/legacy_store_reload.rs](../crates/osu-lazer/tests/it/legacy_store_reload.rs#L4) (`Dispose`)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L302)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L875)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L59) |
| `SkinComboColourLookup.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L306) |
| `SkinConfiguration.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L43) (`DEFAULT_COMBO_COLOURS`, `LATEST_VERSION`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L23) (`AllowDefaultComboColoursFallback`) |
| `SkinCustomColourLookup.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L286) |
| `SkinImporter.cs` | [osu-app/src/own_skins.rs](../crates/osu-app/src/own_skins.rs#L82) |
| `SkinInfo.cs` | [osu-app/src/lazer_db.rs](../crates/osu-app/src/lazer_db.rs#L16) (`ARGON_SKIN`) |
| `SkinManager.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L339) (`Delete`)<br>[osu-app/src/sounds/mod.rs](../crates/osu-app/src/sounds/mod.rs#L88) (`AllSources`)<br>[osu-app/tests/it/lazer_field.rs](../crates/osu-app/tests/it/lazer_field.rs#L514) (`AllSources`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L101) (`AllSources`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L293) (`AllSources`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L3) (`AllSources`) |
| `SkinProvidingContainer.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L632) (`GetConfig`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L783) (`AllowColourLookup`) |
| `TrianglesSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L257) (`GetSample`) |

## osu/osu.Game/Skinning/Components

| Lazer file | Ported to |
|---|---|
| `BoxElement.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L929) |

## osu/osu.Game/Storyboards

| Lazer file | Ported to |
|---|---|
| `Storyboard.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L57) (`EarliestEventTime`)<br>[osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L36) (`EarliestEventTime`) |
| `StoryboardSprite.cs` | [osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L106) (`StartTime`) |

## osu/osu.Game/Storyboards/Commands

| Lazer file | Ported to |
|---|---|
| `StoryboardCommandGroup.cs` | [osu-core/src/storyboard_start.rs](../crates/osu-core/src/storyboard_start.rs#L77) (`AddCommand`) |

## osu/osu.Game/Users/Drawables

| Lazer file | Ported to |
|---|---|
| `ClickableAvatar.cs` | [osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L62) (`cs`) |
| `DrawableAvatar.cs` | [osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L73) (`LoadComplete`) |
| `DrawableFlag.cs` | [osu-skin/src/lazer_resources.rs](../crates/osu-skin/src/lazer_resources.rs#L387) (`cs`) |
| `UpdateableFlag.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L795) |

## osu/osu.Game/Utils

| Lazer file | Ported to |
|---|---|
| `ColourUtils.cs` | [osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L147) (`SampleFromLinearGradient`) |
| `FormatUtils.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L386) (`RoundBPM`)<br>[osu-lazer/src/song_select/star.rs](../crates/osu-lazer/src/song_select/star.rs#L184) (`FloorToDecimalDigits`) |
| `ModUtils.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L38) (`FormatScoreMultiplier`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L304) (`CalculateRateWithMods`, `CheckCompatibleSet`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L156) (`FormatScoreMultiplier`) |
| `OrdinalSortByCaseStringComparer.cs` | [osu-lazer/src/song_select/filter.rs](../crates/osu-lazer/src/song_select/filter.rs#L404) (`Compare`) |
| `PeriodTracker.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L52)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L397) (`IsInAny`, `nearestIndex`) |
| `SupportedExtensions.cs` | [osu-app/src/maintenance.rs](../crates/osu-app/src/maintenance.rs#L40) (`VIDEO_EXTENSIONS`) |
