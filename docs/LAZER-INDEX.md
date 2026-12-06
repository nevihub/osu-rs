# Lazer index

Where each lazer and osu-framework file was ported to. Made by `tools/readme/lazer_index.py` from the `// lazer:` marks in the code; don't edit by hand.

2093 marks, 1781 matched to 477 upstream files. The other 312 describe behaviour without naming a class.

## osu-framework/osu.Framework

| Lazer file | Ported to |
|---|---|
| `Game.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L11)<br>[osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L378) (`Rulesets`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L8)<br>[osu-app/src/lazer_play.rs](../crates/osu-app/src/lazer_play.rs#L7)<br>[osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L136)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L124)<br>[osu-app/src/legacy_flashlight.rs](../crates/osu-app/src/legacy_flashlight.rs#L4)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1700) (`FadeTo`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L648)<br>[osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L4)<br>[osu-audio/src/lib.rs](../crates/osu-audio/src/lib.rs#L121)<br>[osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L4)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L3) (`Rulesets`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L3)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L3) (`Rulesets`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L10)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L3)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L4)<br>[osu-core/src/stacking.rs](../crates/osu-core/src/stacking.rs#L3) (`Rulesets`)<br>[osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L3)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L3)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L3)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L3)<br>[osu-lazer/src/actions.rs](../crates/osu-lazer/src/actions.rs#L3)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L3) (`Rulesets`)<br>[osu-lazer/src/argon/colour.rs](../crates/osu-lazer/src/argon/colour.rs#L28)<br>[osu-lazer/src/argon/main_circle_piece.rs](../crates/osu-lazer/src/argon/main_circle_piece.rs#L1) (`Rulesets`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L57) (`Rulesets`)<br>[osu-lazer/src/argon/samples.rs](../crates/osu-lazer/src/argon/samples.rs#L3)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L4)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L13)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L3) (`Rulesets`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L4) (`Rulesets`)<br>[osu-lazer/src/break_tracker.rs](../crates/osu-lazer/src/break_tracker.rs#L9) (`Rulesets`)<br>[osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L3)<br>[osu-lazer/src/colour.rs](../crates/osu-lazer/src/colour.rs#L3)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L5)<br>[osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L3)<br>[osu-lazer/src/dialog_slice.rs](../crates/osu-lazer/src/dialog_slice.rs#L4)<br>[osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L4)<br>[osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L4)<br>[osu-lazer/src/hud/counter_text.rs](../crates/osu-lazer/src/hud/counter_text.rs#L3)<br>[osu-lazer/src/hud/counters.rs](../crates/osu-lazer/src/hud/counters.rs#L3)<br>[osu-lazer/src/hud/default_progress.rs](../crates/osu-lazer/src/hud/default_progress.rs#L3)<br>[osu-lazer/src/hud/failing.rs](../crates/osu-lazer/src/hud/failing.rs#L3)<br>[osu-lazer/src/hud/feed.rs](../crates/osu-lazer/src/hud/feed.rs#L63)<br>[osu-lazer/src/hud/fonts.rs](../crates/osu-lazer/src/hud/fonts.rs#L6)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L3)<br>[osu-lazer/src/hud/hit_error.rs](../crates/osu-lazer/src/hud/hit_error.rs#L3)<br>[osu-lazer/src/hud/hold.rs](../crates/osu-lazer/src/hud/hold.rs#L3)<br>[osu-lazer/src/hud/keys.rs](../crates/osu-lazer/src/hud/keys.rs#L3)<br>[osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L3)<br>[osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L3)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L3)<br>[osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L3)<br>[osu-lazer/src/hud/skip.rs](../crates/osu-lazer/src/hud/skip.rs#L3)<br>[osu-lazer/src/hud/spectators.rs](../crates/osu-lazer/src/hud/spectators.rs#L4)<br>[osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L4)<br>[osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L4)<br>[osu-lazer/src/main_menu/beat.rs](../crates/osu-lazer/src/main_menu/beat.rs#L3)<br>[osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L4)<br>[osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L4)<br>[osu-lazer/src/main_menu/intro.rs](../crates/osu-lazer/src/main_menu/intro.rs#L4)<br>[osu-lazer/src/main_menu/intro_slice.rs](../crates/osu-lazer/src/main_menu/intro_slice.rs#L7)<br>[osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L3)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L3)<br>[osu-lazer/src/main_menu/mod.rs](../crates/osu-lazer/src/main_menu/mod.rs#L4)<br>[osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L3)<br>[osu-lazer/src/main_menu/slice.rs](../crates/osu-lazer/src/main_menu/slice.rs#L7)<br>[osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L4) (`Rulesets`)<br>[osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L4)<br>[osu-lazer/src/mod_select/layer.rs](../crates/osu-lazer/src/mod_select/layer.rs#L4)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L4)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L3)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L3)<br>[osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L4)<br>[osu-lazer/src/mod_select/slice.rs](../crates/osu-lazer/src/mod_select/slice.rs#L4)<br>[osu-lazer/src/mod_select/table.rs](../crates/osu-lazer/src/mod_select/table.rs#L3) (`Rulesets`)<br>[osu-lazer/src/number_format.rs](../crates/osu-lazer/src/number_format.rs#L3)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L4)<br>[osu-lazer/src/player_loader/disclaimer.rs](../crates/osu-lazer/src/player_loader/disclaimer.rs#L3)<br>[osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L3)<br>[osu-lazer/src/player_loader/metadata.rs](../crates/osu-lazer/src/player_loader/metadata.rs#L4)<br>[osu-lazer/src/player_loader/mod.rs](../crates/osu-lazer/src/player_loader/mod.rs#L3)<br>[osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L4)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L4)<br>[osu-lazer/src/player_loader/slice.rs](../crates/osu-lazer/src/player_loader/slice.rs#L7)<br>[osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L4)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L5)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L4)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L5) (`Rulesets`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L4) (`Rulesets`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L3) (`Rulesets`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L3) (`Rulesets`)<br>[osu-lazer/src/popover.rs](../crates/osu-lazer/src/popover.rs#L4)<br>[osu-lazer/src/report.rs](../crates/osu-lazer/src/report.rs#L74)<br>[osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L4)<br>[osu-lazer/src/results/buttons.rs](../crates/osu-lazer/src/results/buttons.rs#L3)<br>[osu-lazer/src/results/counter.rs](../crates/osu-lazer/src/results/counter.rs#L3)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L3)<br>[osu-lazer/src/results/expanded.rs](../crates/osu-lazer/src/results/expanded.rs#L4)<br>[osu-lazer/src/results/mod.rs](../crates/osu-lazer/src/results/mod.rs#L3)<br>[osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L3)<br>[osu-lazer/src/results/panel_list.rs](../crates/osu-lazer/src/results/panel_list.rs#L3)<br>[osu-lazer/src/results/screen.rs](../crates/osu-lazer/src/results/screen.rs#L3)<br>[osu-lazer/src/results/scroll.rs](../crates/osu-lazer/src/results/scroll.rs#L3)<br>[osu-lazer/src/results/slice.rs](../crates/osu-lazer/src/results/slice.rs#L6)<br>[osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L3) (`Rulesets`)<br>[osu-lazer/src/results/statistics.rs](../crates/osu-lazer/src/results/statistics.rs#L3)<br>[osu-lazer/src/results/stats_panel.rs](../crates/osu-lazer/src/results/stats_panel.rs#L3)<br>[osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L3) (`Rulesets`)<br>[osu-lazer/src/screen_fx.rs](../crates/osu-lazer/src/screen_fx.rs#L5)<br>[osu-lazer/src/selection.rs](../crates/osu-lazer/src/selection.rs#L4)<br>[osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L4)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L4)<br>[osu-lazer/src/settings/keys.rs](../crates/osu-lazer/src/settings/keys.rs#L3)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L4)<br>[osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L4)<br>[osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L3)<br>[osu-lazer/src/settings/slice.rs](../crates/osu-lazer/src/settings/slice.rs#L4)<br>[osu-lazer/src/slice.rs](../crates/osu-lazer/src/slice.rs#L22)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L9)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L4)<br>[osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L3)<br>[osu-lazer/src/song_select/data.rs](../crates/osu-lazer/src/song_select/data.rs#L4)<br>[osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L3)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L3)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L3)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L4)<br>[osu-lazer/src/song_select/footer_slice.rs](../crates/osu-lazer/src/song_select/footer_slice.rs#L5)<br>[osu-lazer/src/song_select/footer_tooltips.rs](../crates/osu-lazer/src/song_select/footer_tooltips.rs#L6)<br>[osu-lazer/src/song_select/grouping.rs](../crates/osu-lazer/src/song_select/grouping.rs#L3)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L7)<br>[osu-lazer/src/song_select/menu.rs](../crates/osu-lazer/src/song_select/menu.rs#L4)<br>[osu-lazer/src/song_select/options_popover.rs](../crates/osu-lazer/src/song_select/options_popover.rs#L3)<br>[osu-lazer/src/song_select/options_slice.rs](../crates/osu-lazer/src/song_select/options_slice.rs#L6)<br>[osu-lazer/src/song_select/panel.rs](../crates/osu-lazer/src/song_select/panel.rs#L3)<br>[osu-lazer/src/song_select/panel_beatmap.rs](../crates/osu-lazer/src/song_select/panel_beatmap.rs#L3)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L3)<br>[osu-lazer/src/song_select/panel_set.rs](../crates/osu-lazer/src/song_select/panel_set.rs#L3)<br>[osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L3)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L4)<br>[osu-lazer/src/song_select/slice.rs](../crates/osu-lazer/src/song_select/slice.rs#L6)<br>[osu-lazer/src/song_select/star.rs](../crates/osu-lazer/src/song_select/star.rs#L3)<br>[osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L4)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L4)<br>[osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L4)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L4)<br>[osu-lazer/src/sound.rs](../crates/osu-lazer/src/sound.rs#L3)<br>[osu-lazer/src/text.rs](../crates/osu-lazer/src/text.rs#L3)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L5)<br>[osu-lazer/src/toolbar_slice.rs](../crates/osu-lazer/src/toolbar_slice.rs#L5)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L9)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L1) (`Rulesets`)<br>[osu-lazer/src/triangles/mod.rs](../crates/osu-lazer/src/triangles/mod.rs#L3) (`Rulesets`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L3) (`Rulesets`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L4) (`Rulesets`)<br>[osu-library/src/mod_stars.rs](../crates/osu-library/src/mod_stars.rs#L3)<br>[osu-menu/src/colour.rs](../crates/osu-menu/src/colour.rs#L5)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L3)<br>[osu-pp/src/diff/eval.rs](../crates/osu-pp/src/diff/eval.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L7) (`Rulesets`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L3) (`Rulesets`)<br>[osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L3)<br>[osu-render/src/layout.rs](../crates/osu-render/src/layout.rs#L13) (`Rulesets`)<br>[osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L210) (`Rulesets`)<br>[osu-render/src/ui.wgsl](../crates/osu-render/src/ui.wgsl#L255) (`Resources`)<br>[osu-ui/src/text.rs](../crates/osu-ui/src/text.rs#L6)<br>[osu-ui/src/tooltip.rs](../crates/osu-ui/src/tooltip.rs#L7)<br>[osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L3) |

## osu-framework/osu.Framework/Audio

| Lazer file | Ported to |
|---|---|
| `AudioManager.cs` | [osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L398) |
| `BassAmplitudeProcessor.cs` | [osu-audio/src/levels.rs](../crates/osu-audio/src/levels.rs#L3) (`cs`) |
| `BassRelativeFrequencyHandler.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L35) (`SetFrequency`) |

## osu-framework/osu.Framework/Audio/Sample

| Lazer file | Ported to |
|---|---|
| `SampleChannelBass.cs` | [osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L134) (`Frequency`) |
| `SampleStore.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L293)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L4) |

## osu-framework/osu.Framework/Audio/Track

| Lazer file | Ported to |
|---|---|
| `TrackBass.cs` | [osu-stretch/src/lib.rs](../crates/osu-stretch/src/lib.rs#L427) (`cs`) |

## osu-framework/osu.Framework/Bindables

| Lazer file | Ported to |
|---|---|
| `BindableDouble.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L25)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L108)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L409) |

## osu-framework/osu.Framework/Extensions

| Lazer file | Ported to |
|---|---|
| `ExtensionMethods.cs` | [osu-skin/src/files.rs](../crates/osu-skin/src/files.rs#L8) (`ToStandardisedPath`) |

## osu-framework/osu.Framework/Graphics

| Lazer file | Ported to |
|---|---|
| `DrawColourInfo.cs` | [osu-ui/src/segmented.rs](../crates/osu-ui/src/segmented.rs#L89) |
| `Drawable.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L642) (`IsPresent`) |
| `Easing.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L18) (`InSine`, `Out`) |

## osu-framework/osu.Framework/Graphics/Colour

| Lazer file | Ported to |
|---|---|
| `ColourInfo.cs` | [osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L386) (`AverageColour`) |
| `SRGBColour.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L107) (`operator`) |

## osu-framework/osu.Framework/Graphics/Containers

| Lazer file | Ported to |
|---|---|
| `CircularContainer.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L278) |
| `CompositeDrawable.cs` | [osu-lazer/src/player_loader/screen.rs](../crates/osu-lazer/src/player_loader/screen.rs#L680) (`RequiresChildrenUpdate`) |
| `DelayedLoadWrapper.cs` | [osu-lazer/src/results/widgets.rs](../crates/osu-lazer/src/results/widgets.rs#L4) (`cs`) |
| `DrawSizePreservingFillContainer.cs` | [osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L100)<br>[osu-lazer/src/slice.rs](../crates/osu-lazer/src/slice.rs#L23) (`cs`) |
| `ScrollContainer.cs` | [osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L7) (`cs`) |
| `SearchContainer.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1294) (`checkTerm`, `matchSubTree`) |
| `VisibilityContainer.cs` | [osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L66) (`State`)<br>[osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L80) (`Hide`, `Show`) |

## osu-framework/osu.Framework/Graphics/Cursor

| Lazer file | Ported to |
|---|---|
| `IHasCustomTooltip.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L377) |

## osu-framework/osu.Framework/Graphics/Lines

| Lazer file | Ported to |
|---|---|
| `Path.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L167)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L117)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L262) (`ChangeExtension`) |
| `SmoothPath.cs` | [osu-render/src/scene.rs](../crates/osu-render/src/scene.rs#L239) (`validateTexture`)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L109) (`validateTexture`) |

## osu-framework/osu.Framework/Graphics/Performance

| Lazer file | Ported to |
|---|---|
| `LifetimeEntryManager.cs` | [osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L131) (`cs`, `getState`) |

## osu-framework/osu.Framework/Graphics/Pooling

| Lazer file | Ported to |
|---|---|
| `DrawablePool.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L117)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L21) |
| `PoolableDrawable.cs` | [osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L288) (`Return`) |

## osu-framework/osu.Framework/Graphics/Primitives

| Lazer file | Ported to |
|---|---|
| `RectangleF.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L224)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L61) |

## osu-framework/osu.Framework/Graphics/Sprites

| Lazer file | Ported to |
|---|---|
| `FontAwesome.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L55) (`Solid`) |

## osu-framework/osu.Framework/Graphics/Textures

| Lazer file | Ported to |
|---|---|
| `Texture.cs` | [osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L35) (`DisplayHeight`, `DisplayWidth`) |

## osu-framework/osu.Framework/Graphics/UserInterface

| Lazer file | Ported to |
|---|---|
| `TextBox.cs` | [osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L184) (`addCharacter`, `removeCharacters`, `updateCaretVisibility`) |

## osu-framework/osu.Framework/Input

| Lazer file | Ported to |
|---|---|
| `PassThroughInputManager.cs` | [osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L234) (`syncReleasedInputs`) |

## osu-framework/osu.Framework/Platform/Apple/Native

| Lazer file | Ported to |
|---|---|
| `Class.cs` | [osu-lazer/src/lib.rs](../crates/osu-lazer/src/lib.rs#L2) (`Method`) |

## osu-framework/osu.Framework/Platform/Windows/Native

| Lazer file | Ported to |
|---|---|
| `Explorer.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L451) |
| `Input.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L319) |

## osu-framework/osu.Framework/Threading

| Lazer file | Ported to |
|---|---|
| `ScheduledDelegate.cs` | [osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L574) (`RunTaskInternal`) |

## osu-framework/osu.Framework/Timing

| Lazer file | Ported to |
|---|---|
| `InterpolatingFramedClock.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L69) (`ProcessFrame`) |

## osu-framework/osu.Framework/Utils

| Lazer file | Ported to |
|---|---|
| `Blur.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L462) (`KernelSize`) |
| `CircularArcProperties.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L23) |
| `Interpolation.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L53) (`ValueAt`)<br>[osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L11) (`DampContinuously`, `ValueAt`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L34) (`Damp`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L72) (`DampContinuously`, `ValueAt`)<br>[osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L439) (`GenericInterpolation`)<br>[osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L310) (`Lerp`)<br>[osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L339) (`Damp`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L360) (`Damp`)<br>[osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L106) (`Lerp`) |
| `PathApproximator.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L3) (`BSplineToBezier`, `BSplineToPiecewiseLinear`, `BezierToPiecewiseLinear`, `CatmullToPiecewiseLinear`, `CircularArcToPiecewiseLinear`, `LinearToPiecewiseLinear`, ...) |
| `Precision.cs` | [osu-core/src/approx.rs](../crates/osu-core/src/approx.rs#L13) (`AlmostEquals`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L21) (`DOUBLE_EPSILON`)<br>[osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L102) (`AlmostEquals`)<br>[osu-lazer/src/spm.rs](../crates/osu-lazer/src/spm.rs#L8) (`DOUBLE_EPSILON`) |
| `RNG.cs` | [osu-app/src/shell.rs](../crates/osu-app/src/shell.rs#L65) (`Next`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L494) (`Next`) |

## osu/osu.Desktop/Windows

| Lazer file | Ported to |
|---|---|
| `Icons.cs` | [osu-lazer/src/results/textures.rs](../crates/osu-lazer/src/results/textures.rs#L3) |

## osu/osu.Game

| Lazer file | Ported to |
|---|---|
| `OsuGame.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1231)<br>[osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L86)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L272)<br>[osu-app/src/overlay.rs](../crates/osu-app/src/overlay.rs#L336) (`cs`)<br>[osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L26) (`SHEAR`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L18) (`SHEAR`)<br>[osu-lazer/src/screen_fx.rs](../crates/osu-lazer/src/screen_fx.rs#L15) (`SIDE_OVERLAY_OFFSET_RATIO`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L33) (`SCREEN_EDGE_MARGIN`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L22) (`SHEAR`) |
| `OsuGameBase.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L284)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L12) (`SFX_STEREO_STRENGTH`)<br>[osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L14) (`SAMPLE_DEBOUNCE_TIME`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L219) |

## osu/osu.Game.Rulesets.Osu

| Lazer file | Ported to |
|---|---|
| `OsuRuleset.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L129) (`GetBeatmapAttributesForDisplay`) |
| `OsuSkinComponents.cs` | [osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L137) (`Cursor`, `CursorTrail`, `FollowPoint`, `SliderBall`, `SliderFollowCircle`, `SliderScorePoint`, ...) |

## osu/osu.Game.Rulesets.Osu/Beatmaps

| Lazer file | Ported to |
|---|---|
| `OsuBeatmapConverter.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L382) (`ConvertHitObject`) |
| `OsuBeatmapProcessor.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L454) (`PostProcess`, `PreProcess`)<br>[osu-core/src/stacking.rs](../crates/osu-core/src/stacking.rs#L13) (`ApplyStacking`) |

## osu/osu.Game.Rulesets.Osu/Difficulty

| Lazer file | Ported to |
|---|---|
| `OsuDifficultyAttributes.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L50) |
| `OsuDifficultyCalculator.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L82) (`CreateDifficultyAttributes`, `SumCognitionDifficulty`) |
| `OsuPerformanceCalculator.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L115)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L67) (`DifficultyToPerformance`, `PERFORMANCE_BASE_MULTIPLIER`, `PERFORMANCE_NORM_EXPONENT`) |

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
| `Aim.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L300) (`DifficultyValue`, `GetDifficultSliders`, `getReducedStrainPeaks`) |
| `Flashlight.cs` | [osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L109) (`GetSize`)<br>[osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L77) (`DifficultyToPerformance`)<br>[osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L641) (`DifficultyValue`) |
| `Reading.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L545) (`GetTransformedDifficulties`) |
| `Speed.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L476) (`RelevantObjectCount`) |

## osu/osu.Game.Rulesets.Osu/Judgements

| Lazer file | Ported to |
|---|---|
| `OsuSpinnerJudgementResult.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L223) (`TotalRotation`) |

## osu/osu.Game.Rulesets.Osu/Mods

| Lazer file | Ported to |
|---|---|
| `InputBlockingMod.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1805)<br>[osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L378) (`checkCorrectAction`, `flash_duration`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L157)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L86) (`ApplyToDrawableRuleset`, `Update`, `checkCorrectAction`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L263) (`checkCorrectAction`) |
| `OsuModAlternate.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L72)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L145) (`CheckValidNewAction`) |
| `OsuModAutopilot.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L38)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L420) (`ApplyToDrawableRuleset`, `Update`) |
| `OsuModBlinds.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2335) (`ApplyToDrawableRuleset`) |
| `OsuModClassic.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L194) (`applyEarlyFading`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L394) (`ApplyToDrawableHitObject`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L28) (`cs`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1038) (`blockInputToObjectsUnderSliderHead`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L79) (`applyEarlyFading`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L369) (`usingHiddenFading`) |
| `OsuModDifficultyAdjust.cs` | [osu-app/src/practice.rs](../crates/osu-app/src/practice.rs#L154)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L294)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L200) (`SettingDescription`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L979)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L130) (`ExtendedIconInformation`) |
| `OsuModDoubleTime.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L446) |
| `OsuModFlashlight.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L288) (`OsuFlashlight`)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L16) (`DefaultFlashlightSize`, `default_follow_delay`, `scale_animation_speed`) |
| `OsuModHardRock.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L462) (`ApplyToHitObject`)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L3) (`cs`) |
| `OsuModHidden.cs` | [osu-app/src/hidden.rs](../crates/osu-app/src/hidden.rs#L13) (`FADE_OUT_DURATION_MULTIPLIER`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L12) (`OnlyFadeApproachCircles`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L511)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L479) (`ApplyToBeatmap`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L14) (`FADE_OUT_DURATION_MULTIPLIER`, `OnlyFadeApproachCircles`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L243)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L121) (`OnlyFadeApproachCircles`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L23) (`FADE_OUT_DURATION_MULTIPLIER`) |
| `OsuModMirror.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L469) (`ApplyToHitObject`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L460) (`ApplyToHitObject`) |
| `OsuModRandom.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L486) (`ApplyToBeatmap`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L482) (`ApplyToBeatmap`, `getRandomOffset`, `getRelativeTargetAngle`, `shouldApplyFlowChange`, `shouldStartNewSection`) |
| `OsuModRelax.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L136) (`IncompatibleMods`)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L11) (`ApplyToPlayer`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L30) (`ApplyToPlayer`, `RELAX_LENIENCY`, `Update`, `changeState`, `handleHitCircle`) |
| `OsuModSingleTap.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L74)<br>[osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L147) (`CheckValidNewAction`) |
| `OsuModSpunOut.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L819) (`onSpinnerUpdate`) |
| `OsuModStrictTracking.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1588) (`ApplyToDrawableHitObject`) |
| `OsuModTargetPractice.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L491) (`ApplyToBeatmap`)<br>[osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L618) (`ApplyToBeatmap`, `clampToPlayfield`, `generateBeats`, `getBeatsForTimingPoint`, `getClosestHitObject`, `getSamplesAtTime`, ...)<br>[osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L469) (`ApplyToDifficulty`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L378) (`ApplyNormalVisibilityState`, `ApplyToHealthProcessor`)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L11) (`ApplyNormalVisibilityState`, `undim_duration`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L366) (`ApplyNormalVisibilityState`) |
| `OsuModTraceable.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L139) (`applySliderState`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L471) (`applySliderState`, `applyTraceableState`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L914) (`applySliderState`) |

## osu/osu.Game.Rulesets.Osu/Objects

| Lazer file | Ported to |
|---|---|
| `OsuHitObject.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L8) (`OBJECT_RADIUS`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L34) (`PREEMPT_MIN`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L231) (`ApplyDefaultsToSelf`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L47) (`PREEMPT_MIN`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L21) (`PREEMPT_MIN`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L16) (`OBJECT_DIMENSIONS`, `OBJECT_RADIUS`) |
| `Slider.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L88) (`CreateNestedHitObjects`, `Duration`, `PopulateNodeSamples`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L488) (`UpdateNestedSamples`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L42) (`ClassicSliderBehaviour`, `CreateHitWindows`, `CreateJudgement`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L329) (`CreateJudgement`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L653)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L224) (`ApplyDefaultsToSelf`) |
| `SliderEndCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L788) (`ApplyDefaultsToSelf`) |
| `SliderHeadCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L62)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1448) (`CreateJudgement`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L321) |
| `SliderRepeat.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L66) |
| `SliderTailCircle.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L68)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1451) (`CreateJudgement`) |
| `SliderTick.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L64) (`ApplyDefaultsToSelf`) |
| `Spinner.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L196)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L497) (`CreateSpinningSamples`) |
| `SpinnerTick.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1481) (`MaximumJudgementOffset`) |

## osu/osu.Game.Rulesets.Osu/Objects/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableHitCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L81) (`UpdateHitStateTransforms`, `UpdateInitialTransforms`, `UpdateStartTimeStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L291) (`CheckForResult`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L208) (`CheckForResult`, `HitReceptor`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L205) (`CheckForResult`, `LifetimeEnd`, `Shake`, `UpdateHitStateTransforms`, `UpdateStartTimeStateTransforms`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L553) (`CheckForResult`) |
| `DrawableOsuHitObject.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L24) (`applyDim`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1380) (`MissForcefully`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L73) (`applyDim`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L93) (`ApplyRepeatFadeIn`, `applyDim`) |
| `DrawableOsuJudgement.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L282) (`ApplyHitAnimations`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1051) (`ApplyHitAnimations`) |
| `DrawableSlider.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L14) (`UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L459) (`Update`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L448) (`DimmablePieces`, `DisplayResult`, `UpdateAfterChildren`, `UpdateHitStateTransforms`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L70) (`PlaySamples`, `Update`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L182) (`CheckForResult`, `Tracking`, `Update`, `UpdateAfterChildren`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L125) (`Shake`, `Update`, `UpdateAfterChildren`) |
| `DrawableSliderBall.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L12) (`FOLLOW_AREA`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L901) (`UpdateProgress`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L24) (`FOLLOW_AREA`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L28) (`FOLLOW_AREA`) |
| `DrawableSliderHead.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L585)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L174) (`HitAction`, `ResultFor`) |
| `DrawableSliderRepeat.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L950) (`UpdateSnakingPosition`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L424) (`UpdateSnakingPosition`) |
| `DrawableSliderTick.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L20) (`ANIM_DURATION`, `UpdateInitialTransforms`)<br>[osu-app/src/hidden.rs](../crates/osu-app/src/hidden.rs#L15) (`ANIM_DURATION`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L151)<br>[osu-lazer/src/argon/visibility.rs](../crates/osu-lazer/src/argon/visibility.rs#L16) (`ANIM_DURATION`) |
| `DrawableSpinner.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L16)<br>[osu-app/src/input.rs](../crates/osu-app/src/input.rs#L67) (`SpinsPerMinute`, `completedFullSpins`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L485) (`Progress`, `SpinsPerMinute`, `UpdateHitStateTransforms`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L32) (`Progress`, `UpdateAfterChildren`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1241) (`CurrentBonusScore`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L26) (`Update`, `progressUnclamped`, `spinning_sample_modulated_base_frequency`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L534) (`Update`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L502) (`SpinnerBonusMaxSampleInfo`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L198) (`CheckForResult`, `CurrentBonusScore`, `MaximumBonusScore`, `Progress`, `Update`, `completedFullSpins`, ...)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L206) (`Update`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L600)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L210) (`updateBonusScore`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L36) |
| `DrawableSpinnerTick.cs` | [osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L432) (`TriggerResult`) |
| `SliderInputManager.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L444) (`PostProcessHeadJudgement`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L211) (`PostProcessHeadJudgement`, `updateTracking`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L176) (`IsMouseInFollowArea`, `PostProcessHeadJudgement`, `Tracking`, `TryJudgeNestedObject`, `Update`, `getFollowRadius`, ...)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L578) (`PostProcessHeadJudgement`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L605) (`updateTracking`) |
| `SpinnerSpinHistory.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L121) (`ReportDelta`, `TotalRotation`) |

## osu/osu.Game.Rulesets.Osu/Objects/Drawables/Connections

| Lazer file | Ported to |
|---|---|
| `FollowPointConnection.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L214)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L29) (`SPACING`)<br>[osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L22) (`GetFadeTimes`, `PREEMPT`, `SPACING`, `scheduleRefresh`) |
| `FollowPointLifetimeEntry.cs` | [osu-lazer/src/playfield/follow_points.rs](../crates/osu-lazer/src/playfield/follow_points.rs#L27) (`refreshLifetimes`) |
| `FollowPointRenderer.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1142) |

## osu/osu.Game.Rulesets.Osu/Replays

| Lazer file | Ported to |
|---|---|
| `OsuAutoGenerator.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L15) (`MIN_FRAME_SEPARATION_FOR_ALTERNATING`) |
| `OsuAutoGeneratorBase.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L17) (`SPIN_RADIUS`) |
| `OsuFramedReplayInputHandler.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L179) (`CollectReplayInputs`) |

## osu/osu.Game.Rulesets.Osu/Scoring

| Lazer file | Ported to |
|---|---|
| `OsuHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L24) (`GetHealthIncreaseFor`, `currentComboResult`, `getHealthIncreaseFor`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L105) (`getHealthIncreaseFor`) |
| `OsuHitWindows.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L10) (`MISS_WINDOW`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L130) (`GREAT_WINDOW_RANGE`, `MEH_WINDOW_RANGE`, `OK_WINDOW_RANGE`, `SetDifficulty`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1127) |
| `OsuLegacyHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L156) (`EnumerateNestedHitObjects`, `GetHealthIncreaseFor`) |
| `OsuScoreMultiplierCalculatorV2.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L347) (`doubleTimeMultiplier`, `easyMultiplier`, `halfTimeMultiplier`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L189)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L317) |

## osu/osu.Game.Rulesets.Osu/Skinning

| Lazer file | Ported to |
|---|---|
| `FollowCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L403)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L462)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L619) (`updateStateTransforms`) |
| `SliderBody.cs` | [osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L34) (`DefaultDrawableSliderPath`) |
| `SnakingSliderBody.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L358) (`UpdateProgress`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L390) (`Refresh`, `UpdateProgress`, `setRange`) |

## osu/osu.Game.Rulesets.Osu/Skinning/Argon

| Lazer file | Ported to |
|---|---|
| `ArgonCursor.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L28) |
| `ArgonCursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L313)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L704)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L102) |
| `ArgonFollowCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L316)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L531) |
| `ArgonFollowPoint.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L587) |
| `ArgonJudgementPiece.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1066)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L806) (`PlayAnimation`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L487) (`RingExplosion`) |
| `ArgonJudgementPieceSliderTickMiss.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L830) |
| `ArgonMainCirclePiece.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L63) (`updateStateTransforms`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L13) (`BORDER_THICKNESS`, `GRADIENT_THICKNESS`, `INNER_FILL_SIZE`, `INNER_GRADIENT_SIZE`, `OUTER_GRADIENT_SIZE`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L89) (`FlashPiece`)<br>[osu-lazer/src/argon/main_circle_piece.rs](../crates/osu-lazer/src/argon/main_circle_piece.rs#L51) (`updateStateTransforms`)<br>[osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L110) (`FlashPiece`) |
| `ArgonReverseArrow.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L547)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L484) (`Update`) |
| `ArgonSliderBall.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L517) |
| `ArgonSliderBody.cs` | [osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L163) |
| `ArgonSliderScorePoint.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L510) |
| `ArgonSpinner.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L625)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L82) (`LoadComplete`) |
| `ArgonSpinnerDisc.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L607)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L281) (`Update`, `updateStateTransforms`) |
| `ArgonSpinnerProgressArc.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L432) (`Update`, `load`)<br>[osu-ui/src/emit.rs](../crates/osu-ui/src/emit.rs#L170) (`ProgressFill`)<br>[osu-ui/src/node.rs](../crates/osu-ui/src/node.rs#L223) (`ProgressFill`)<br>[osu-ui/src/tree.rs](../crates/osu-ui/src/tree.rs#L1284) (`ProgressFill`) |
| `ArgonSpinnerRingArc.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L398) (`Update`, `load`) |
| `ArgonSpinnerTicks.cs` | [osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L361) (`load`) |

## osu/osu.Game.Rulesets.Osu/Skinning/Default

| Lazer file | Ported to |
|---|---|
| `CirclePiece.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L778)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L160) |
| `DefaultApproachCircle.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L477) |
| `DefaultFollowCircle.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L459) |
| `DefaultReverseArrow.cs` | [osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L520) (`Update`) |
| `DefaultSliderBall.cs` | [osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L539) (`trackingChanged`) |
| `DefaultSpinner.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L96) (`LoadComplete`) |
| `DefaultSpinnerDisc.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L331) (`Update`, `updateDiscColour`, `updateStateTransforms`) |
| `DrawableSliderPath.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L186)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L30) (`BORDER_PORTION`, `GRADIENT_PORTION`) |
| `ExplodePiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L89) |
| `FlashPiece.cs` | [osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L133) (`Update`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L53) |
| `GlowPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L38) |
| `KiaiFlash.cs` | [osu-lazer/src/argon/pieces.rs](../crates/osu-lazer/src/argon/pieces.rs#L98) (`OnNewBeat`) |
| `MainCirclePiece.cs` | [osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L91)<br>[osu-lazer/src/triangles/main_circle_piece.rs](../crates/osu-lazer/src/triangles/main_circle_piece.rs#L64) (`updateStateTransforms`) |
| `NumberPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L68) |
| `SpinnerFill.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L122) (`AccentColour`) |
| `SpinnerRotationTracker.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L30) (`Rotation`, `Update`)<br>[osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L32) (`Rotation`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L191) (`AddRotation`, `Tracking`, `lastAngle`, `mousePosition`)<br>[osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L322) (`AddRotation`) |
| `SpinnerSpmCalculator.cs` | [osu-lazer/src/spm.rs](../crates/osu-lazer/src/spm.rs#L5) (`SetRotation`, `resetState`, `spm_count_duration`) |
| `SpinnerTicks.cs` | [osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L151) (`AccentColour`) |
| `TrianglesPiece.cs` | [osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L11) |

## osu/osu.Game.Rulesets.Osu/Skinning/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyApproachCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L121) |
| `LegacyCursor.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L685) (`Expand`)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L28) (`Expand`) |
| `LegacyCursorParticles.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L101)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L173)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L717)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L454)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L259) (`Update`) |
| `LegacyCursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L309) (`Update`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L741) |
| `LegacyFollowCircle.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L189) |
| `LegacyMainCirclePiece.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L543) (`LoadComplete`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L14) (`updateStateTransforms`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L47) |
| `LegacyNewStyleSpinner.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L520)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L404)<br>[osu-skin/tests/synthetic.rs](../crates/osu-skin/tests/synthetic.rs#L657) |
| `LegacyReverseArrow.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L159) |
| `LegacySliderBall.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L182)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L359) (`onHitObjectApplied`) |
| `LegacySliderBody.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L129) (`lighten`)<br>[osu-render/src/slider.wgsl](../crates/osu-render/src/slider.wgsl#L73) (`LegacyDrawableSliderPath`) |
| `LegacySpinner.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L552) (`UpdateStateTransforms`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L502) (`Size`, `bonusCounter`, `onCompletedChanged`, `spin`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L554)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L317) (`UpdateStateTransforms`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L24) (`SPRITE_SCALE`) |
| `OsuLegacySkinTransformer.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L103)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L331)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L173)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L20) (`GetDrawableComponent`, `LEGACY_CIRCLE_RADIUS`, `MAX_FOLLOW_CIRCLE_AREA_SIZE`, `hasHitCircle`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L343) (`GetConfig`) |

## osu/osu.Game.Rulesets.Osu/UI

| Lazer file | Ported to |
|---|---|
| `ClickAction.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L117) (`Ignore`) |
| `DrawableOsuRuleset.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L121) (`GameplayStartTime`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L57) (`GameplayStartTime`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L421) (`GameplayStartTime`) |
| `LegacyHitPolicy.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1231) (`CheckHittable`, `HandleHit`) |
| `OsuPlayfield.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L1120)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1073) (`OsuHitObjectLifetimeEntry`)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L14) (`BASE_SIZE`)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L173) (`onNewResult`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L381) (`onDrawableHitObjectLoaded`, `onNewResult`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L82) (`RegisterPool`) |
| `OsuPlayfieldAdjustmentContainer.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L191)<br>[osu-lazer/src/argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs#L114) (`ScalingContainer`)<br>[osu-render/src/layout.rs](../crates/osu-render/src/layout.rs#L20) |
| `OsuResumeOverlay.cs` | [osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L126) (`OsuClickToResumeCursor`) |
| `StartTimeOrderedHitPolicy.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1270) (`CheckHittable`, `HandleHit`) |

## osu/osu.Game.Rulesets.Osu/UI/Cursor

| Lazer file | Ported to |
|---|---|
| `CursorTrail.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L302) (`AddTrail`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L29) (`FadeDuration`, `OnMouseMove`, `TrailDrawNode`, `TrailPart`, `Update`, `addPart`, ...) |
| `OsuCursor.cs` | [osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L22) (`DefaultCursor`, `SIZE`)<br>[osu-lazer/src/playfield/cursor_trail.rs](../crates/osu-lazer/src/playfield/cursor_trail.rs#L116) (`CurrentExpandedScale`) |
| `OsuCursorContainer.cs` | [osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L43) (`downCount`, `updateExpandedState`) |
| `SkinnableCursor.cs` | [osu-lazer/src/playfield/cursor.rs](../crates/osu-lazer/src/playfield/cursor.rs#L24) (`pressed_scale`, `released_scale`) |

## osu/osu.Game.Rulesets.Osu/Utils

| Lazer file | Ported to |
|---|---|
| `OsuHitObjectGenerationUtils.cs` | [osu-core/src/generate.rs](../crates/osu-core/src/generate.rs#L94) (`CalculatePossibleMovementBounds`, `FlipSliderInPlaceHorizontally`, `GeneratePositionInfos`, `IsHitObjectOnBeat`, `ObjectPositionInfo`, `RandomGaussian`, ...) |

## osu/osu.Game/Audio

| Lazer file | Ported to |
|---|---|
| `HitSampleInfo.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L108) (`LookupNames`, `With`)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L24) (`LookupNames`) |
| `SampleInfo.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1697) |

## osu/osu.Game/Audio/Effects

| Lazer file | Ported to |
|---|---|
| `AudioFilter.cs` | [osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L31) (`MAX_LOWPASS_CUTOFF`) |

## osu/osu.Game/Beatmaps

| Lazer file | Ported to |
|---|---|
| `BeatmapDifficulty.cs` | [osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L7)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L615) |
| `BeatmapInfo.cs` | [osu-library/src/lib.rs](../crates/osu-library/src/lib.rs#L75) (`Difficulty`) |
| `BeatmapManager.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L500) (`CanHide`)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L288) (`ClearAllScores`) |
| `FramedBeatmapClock.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L426)<br>[osu-app/src/offsets.rs](../crates/osu-app/src/offsets.rs#L68) (`cs`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L23)<br>[osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L253) (`updatePlatformOffset`) |
| `IBeatmap.cs` | [osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L189) (`cs`) |
| `IBeatmapDifficultyInfo.cs` | [osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L54) (`DifficultyRange`, `DifficultyRangeInt`, `InverseDifficultyRange`) |
| `IBeatmapInfo.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L94) |

## osu/osu.Game/Beatmaps/ControlPoints

| Lazer file | Ported to |
|---|---|
| `ControlPointInfo.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L94) (`Add`, `BinarySearch`, `DeepClone`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L201) (`TimingPointAt`) |
| `DifficultyControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L35) |
| `EffectControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L55) |
| `SampleControlPoint.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L207) (`ApplyTo`, `DEFAULT`) |
| `TimingControlPoint.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L12) |

## osu/osu.Game/Beatmaps/Drawables

| Lazer file | Ported to |
|---|---|
| `StarRatingDisplay.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L480) |
| `UpdateableOnlineBeatmapSetCover.cs` | [osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L189) (`ctor`) |

## osu/osu.Game/Beatmaps/Formats

| Lazer file | Ported to |
|---|---|
| `LegacyBeatmapDecoder.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L85)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L492)<br>[osu-app/tests/it/menu_flow.rs](../crates/osu-app/tests/it/menu_flow.rs#L137)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L395) (`applyDefaults`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L29) (`CONTROL_POINT_LENIENCY`, `EARLY_VERSION_TIMING_OFFSET`, `ParseStreamInto`, `applySamples`, `defaultSampleBank`, `handleGeneral`, ...)<br>[osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L251) (`handleTimingPoint`)<br>[osu-library/src/osu_header.rs](../crates/osu-library/src/osu_header.rs#L84) (`applyDifficultyRestrictions`, `handleDifficulty`, `handleTimingControlPoint`)<br>[osu-menu/src/header.rs](../crates/osu-menu/src/header.rs#L75) |
| `LegacyBeatmapEncoder.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L31) (`FIRST_LAZER_VERSION`) |
| `LegacyDecoder.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L218) (`StripComments`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L54) (`HandleColours`, `MAX_COMBO_COLOUR_COUNT`, `ParseStreamInto`, `Section`, `ShouldSkipLine`, `SplitKeyVal`, ...) |
| `Parsing.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L33) (`MAX_COORDINATE_VALUE`, `MAX_PARSE_VALUE`) |

## osu/osu.Game/Beatmaps/Legacy

| Lazer file | Ported to |
|---|---|
| `LegacyControlPointInfo.cs` | [osu-core/src/timing.rs](../crates/osu-core/src/timing.rs#L137) (`Add`, `CheckAlreadyExisting`, `SamplePoints`) |
| `LegacyHitSoundType.cs` | [osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L347) |
| `LegacySampleBank.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L195)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L17) |

## osu/osu.Game/Beatmaps/Timing

| Lazer file | Ported to |
|---|---|
| `BreakPeriod.cs` | [osu-lazer/src/playfield/blinds.rs](../crates/osu-lazer/src/playfield/blinds.rs#L17) (`MIN_BREAK_DURATION`) |

## osu/osu.Game/Configuration

| Lazer file | Ported to |
|---|---|
| `OsuConfigManager.cs` | [osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L24)<br>[osu-lazer/src/player_loader/events.rs](../crates/osu-lazer/src/player_loader/events.rs#L151) (`InitialiseDefaults`)<br>[osu-lazer/src/settings/model.rs](../crates/osu-lazer/src/settings/model.rs#L196) (`InitialiseDefaults`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L28)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L605) |
| `RandomSelectAlgorithm.cs` | [osu-app/src/lazer_settings.rs](../crates/osu-app/src/lazer_settings.rs#L121)<br>[osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L1443) (`Random`) |
| `ToolbarClockDisplayMode.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L36) |

## osu/osu.Game/Extensions

| Lazer file | Ported to |
|---|---|
| `DrawableExtensions.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L205) (`Shake`) |

## osu/osu.Game/Graphics

| Lazer file | Ported to |
|---|---|
| `HSPAColour.cs` | [osu-app/src/legacy/mod.rs](../crates/osu-app/src/legacy/mod.rs#L228) (`ToColor4`)<br>[osu-lazer/src/argon/colour.rs](../crates/osu-lazer/src/argon/colour.rs#L60) (`ToColor4`) |
| `OsuColour.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L76) (`Blue0`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L747) (`ForHitResult`)<br>[osu-lazer/src/colour.rs](../crates/osu-lazer/src/colour.rs#L43)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L22) (`ForModType`)<br>[osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L36) (`ForRank`)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L42) (`ForRank`)<br>[osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L115) (`Blue`, `ForStarDifficulty`, `ForStarDifficultyText`, `STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF`, `STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF`)<br>[osu-lazer/src/song_select/widgets.rs](../crates/osu-lazer/src/song_select/widgets.rs#L82) (`ForBeatmapSetOnlineStatus`) |
| `OsuIcon.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L57) (`Settings`)<br>[osu-ui/src/icons.rs](../crates/osu-ui/src/icons.rs#L57) (`OsuIconStore`) |
| `ParticleExplosion.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L247) |
| `ParticleSpewer.cs` | [osu-app/src/cursor.rs](../crates/osu-app/src/cursor.rs#L83) |

## osu/osu.Game/Graphics/Backgrounds

| Lazer file | Ported to |
|---|---|
| `Background.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L340) (`BlurTo`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L45) (`BlurTo`, `blurSigma`, `calculateBlurDownscale`)<br>[osu-render/tests/it/pictures.rs](../crates/osu-render/tests/it/pictures.rs#L212) (`BlurTo`) |
| `Triangles.cs` | [osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L198) (`CreateTriangle`, `Reset`, `TrianglesDrawNode`, `Update`, `getRandomPosition`) |
| `TrianglesV2.cs` | [osu-ui/src/triangles.rs](../crates/osu-ui/src/triangles.rs#L122) (`CreateTriangle`, `Reset`, `TrianglesDrawNode`, `Update`, `addTriangles`, `createTriangle`) |

## osu/osu.Game/Graphics/Carousel

| Lazer file | Ported to |
|---|---|
| `Carousel.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L134) (`Activate`, `CurrentSelection`, `OnPressed`, `ScrollToSelection`, `Selection`, `Update`, ...)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L11) (`offsetX`)<br>[osu-lazer/src/song_select/view.rs](../crates/osu-lazer/src/song_select/view.rs#L20) (`ScrollContainer`, `offsetX`) |
| `CarouselItem.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L57) |

## osu/osu.Game/Graphics/Containers

| Lazer file | Ported to |
|---|---|
| `BeatSyncedContainer.cs` | [osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L41) (`Update`)<br>[osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L36) |
| `HoldToConfirmContainer.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L11) (`AbortConfirm`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L229) (`BeginConfirm`) |
| `OsuClickableContainer.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L428) (`load`) |
| `OsuTextFlowContainer.cs` | [osu-ui/src/textflow.rs](../crates/osu-ui/src/textflow.rs#L128) (`AddArbitraryDrawable`, `ArbitraryDrawableWrapper`) |
| `ParallaxContainer.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L455) (`Update`)<br>[osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L347) (`Update`) |
| `ScalingContainer.cs` | [osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L53) |
| `SectionsContainer.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L400) (`ScrollTo`, `Update`) |
| `ShakeContainer.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L87) (`ShakeDuration`) |
| `ShearAligningWrapper.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L107) (`Update`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L137) (`Update`) |
| `UprightAspectMaintainingContainer.cs` | [osu-lazer/src/hud/util.rs](../crates/osu-lazer/src/hud/util.rs#L150) (`keepUprightAndUnstretched`) |
| `UserDimContainer.cs` | [osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L5) (`BACKGROUND_FADE_DURATION`, `BREAK_LIGHTEN_AMOUNT`)<br>[osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L34)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L28) |

## osu/osu.Game/Graphics/Cursor

| Lazer file | Ported to |
|---|---|
| `MenuCursorContainer.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L71) (`Cursor`)<br>[osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L512) (`Cursor`)<br>[osu-lazer/src/cursor.rs](../crates/osu-lazer/src/cursor.rs#L15) (`playTapSample`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L603) (`Cursor`) |
| `OsuTooltipContainer.cs` | [osu-lazer/src/tooltip.rs](../crates/osu-lazer/src/tooltip.rs#L24) (`OsuTooltip`)<br>[osu-lazer/tests/it/tooltip.rs](../crates/osu-lazer/tests/it/tooltip.rs#L6) (`OsuTooltip`)<br>[osu-ui/src/tooltip.rs](../crates/osu-ui/src/tooltip.rs#L194) (`AppearDelay`) |

## osu/osu.Game/Graphics/Sprites

| Lazer file | Ported to |
|---|---|
| `GlowingDrawable.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L397)<br>[osu-ui/src/tree.rs](../crates/osu-ui/src/tree.rs#L1714) (`ComputeScreenSpaceDrawQuad`) |

## osu/osu.Game/Graphics/UserInterface

| Lazer file | Ported to |
|---|---|
| `DialogButton.cs` | [osu-lazer/src/button.rs](../crates/osu-lazer/src/button.rs#L133) (`LoadComplete`, `OnClick`, `selectionChanged`, `updateColour`) |
| `FocusedTextBox.cs` | [osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L291) (`OnPressed`) |
| `HotkeyDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L932) |
| `HoverClickSounds.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L87) (`OnClick`) |
| `HoverSampleDebounceComponent.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L68) (`OnHover`) |
| `HoverSampleSet.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L17) |
| `HoverSounds.cs` | [osu-lazer/src/hover.rs](../crates/osu-lazer/src/hover.rs#L79) (`PlayHoverSample`) |
| `IconButton.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L1007) |
| `LoadingLayer.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L1062) |
| `Nub.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L342) |
| `OsuButton.cs` | [osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L300) |
| `OsuSliderBar.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L513) (`DisplayAsPercentage`, `TooltipText`)<br>[osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L817) (`TooltipText`) |
| `OsuTextBox.cs` | [osu-lazer/src/mod_select/search.rs](../crates/osu-lazer/src/mod_select/search.rs#L30) (`LeftRightPadding`, `PlayFeedbackSample`, `sampleLastPlaybackTime`)<br>[osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L154) |
| `RollingCounter.cs` | [osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L28) |
| `RoundedSliderBar.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L503) |
| `ScoreCounter.cs` | [osu-lazer/src/hud/counters.rs](../crates/osu-lazer/src/hud/counters.rs#L69) |
| `SegmentedGraph.cs` | [osu-ui/src/emit.rs](../crates/osu-ui/src/emit.rs#L526)<br>[osu-ui/src/segmented.rs](../crates/osu-ui/src/segmented.rs#L11) (`SegmentInfo`, `recalculateTiers`) |
| `ShearedButton.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L20) (`CORNER_RADIUS`) |
| `ShearedFilterTextBox.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L746) |
| `ShearedNub.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L22) (`CORNER_RADIUS`, `HEIGHT`) |
| `ShearedSliderBar.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L452) (`Update`, `UpdateAfterChildren`) |

## osu/osu.Game/Graphics/UserInterfaceV2

| Lazer file | Ported to |
|---|---|
| `FormCheckBox.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L443) |
| `FormControlBackground.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L162) (`updateStyle`) |
| `FormFieldCaption.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L229) (`updateDisplay`) |
| `FormSliderBar.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L586) |
| `OsuPopover.cs` | [osu-lazer/src/popover.rs](../crates/osu-lazer/src/popover.rs#L17) (`PopIn`, `PopOut`, `fade_duration`, `scale_duration`) |
| `ShearedDropdown.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L209) |
| `SwitchButton.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L292) (`updateState`) |

## osu/osu.Game/IO

| Lazer file | Ported to |
|---|---|
| `LineBufferedReader.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L415) |

## osu/osu.Game/Input/Bindings

| Lazer file | Ported to |
|---|---|
| `GlobalActionContainer.cs` | [osu-app/src/keys.rs](../crates/osu-app/src/keys.rs#L255) (`globalKeyBindings`)<br>[osu-lazer/src/actions.rs](../crates/osu-lazer/src/actions.rs#L60) (`Prioritised`) |

## osu/osu.Game/Localisation

| Lazer file | Ported to |
|---|---|
| `ModSelectOverlayStrings.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L331) (`UnrankedExplanation`) |
| `RulesetSettingsStrings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L332) (`HitAnimationsOsuTooltip`) |

## osu/osu.Game/Online/Leaderboards

| Lazer file | Ported to |
|---|---|
| `DrawableRank.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L49) (`GetRankLetterColour`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L43) (`GetRankLetter`)<br>[osu-lazer/src/song_select/grouping.rs](../crates/osu-lazer/src/song_select/grouping.rs#L53) (`GetRankLetter`)<br>[osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L55) (`GetRankLetterColour`) |

## osu/osu.Game/Online/Placeholders

| Lazer file | Ported to |
|---|---|
| `MessagePlaceholder.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L276) |

## osu/osu.Game/Overlays

| Lazer file | Ported to |
|---|---|
| `DialogOverlay.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L31) (`OnPressed`, `Push`) |
| `MusicController.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L138) (`NextTrack`) |
| `OverlayColourProvider.cs` | [osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L36) |
| `OverlayColourScheme.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L36) (`Green`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L63) (`Aquamarine`) |
| `RevertToDefaultButton.cs` | [osu-lazer/src/player_loader/widgets.rs](../crates/osu-lazer/src/player_loader/widgets.rs#L811) |
| `SettingsPanel.cs` | [osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L255) (`CONTENT_PADDING`)<br>[osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L161) (`PopInSampleName`, `cs`) |
| `SettingsToolboxGroup.cs` | [osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L22) |

## osu/osu.Game/Overlays/Dialog

| Lazer file | Ported to |
|---|---|
| `PopupDialog.cs` | [osu-lazer/src/dialog.rs](../crates/osu-lazer/src/dialog.rs#L25) (`ENTER_DURATION`, `PopIn`, `PopOut`) |

## osu/osu.Game/Overlays/Mods

| Lazer file | Ported to |
|---|---|
| `BeatmapAttributeTooltip.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L221) (`SetContent`, `updateDisplay`) |
| `ModPanel.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1289) (`FilterTerms`)<br>[osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L333) (`updateFilterState`) |
| `ModSelectOverlay.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L42) (`OnKeyDown`, `cs`, `distance`, `preselectMod`, `setTextBoxFocus`) |
| `ModSelectPanel.cs` | [osu-lazer/src/mod_select/parts.rs](../crates/osu-lazer/src/mod_select/parts.rs#L15) (`CORNER_RADIUS`, `UpdateState`) |
| `RankingInformationDisplay.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L193) (`EffectCounter`)<br>[osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L325) (`HEIGHT`) |
| `ShearedOverlayContainer.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L38) (`PADDING`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L288) (`PopIn`, `PopOut`) |
| `UserModSelectOverlay.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L287) (`ComputeNewModsFromSelection`) |

## osu/osu.Game/Overlays/Mods/Input

| Lazer file | Ported to |
|---|---|
| `SequentialModHotkeyHandler.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1305) (`Create`) |

## osu/osu.Game/Overlays/Settings

| Lazer file | Ported to |
|---|---|
| `RulesetSettingsSubsection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L82) (`CreateHeader`) |
| `SettingsButtonV2.cs` | [osu-lazer/src/settings/dropdown.rs](../crates/osu-lazer/src/settings/dropdown.rs#L250) |
| `SettingsEnumDropdown.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1015) |
| `SettingsItemV2.cs` | [osu-lazer/src/settings/form.rs](../crates/osu-lazer/src/settings/form.rs#L345) |
| `SettingsNumberBox.cs` | [osu-lazer/src/mod_select/overlay.rs](../crates/osu-lazer/src/mod_select/overlay.rs#L1071) |
| `SettingsSection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L46) |
| `SettingsSubsection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L78) |
| `SidebarIconButton.cs` | [osu-lazer/src/settings/panel.rs](../crates/osu-lazer/src/settings/panel.rs#L738) (`load`) |

## osu/osu.Game/Overlays/Settings/Sections

| Lazer file | Ported to |
|---|---|
| `SkinSection.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L189) |

## osu/osu.Game/Overlays/Settings/Sections/General

| Lazer file | Ported to |
|---|---|
| `InstallationSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L167) |
| `LanguageSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L162) |
| `QuickActionSettings.cs` | [osu-lazer/src/settings/sections.rs](../crates/osu-lazer/src/settings/sections.rs#L156) |

## osu/osu.Game/Overlays/Toolbar

| Lazer file | Ported to |
|---|---|
| `AnalogClockDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L903) (`UpdateDisplay`) |
| `DigitalClockDisplay.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L885) (`UpdateDisplay`) |
| `Toolbar.cs` | [osu-app/src/lazer_toolbar.rs](../crates/osu-app/src/lazer_toolbar.rs#L152) (`PopIn`)<br>[osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L29) (`HEIGHT`, `PopIn`, `PopOut`, `transition_time`) |
| `ToolbarButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L31) (`PADDING`) |
| `ToolbarClock.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L46) (`LoadComplete`, `cycleDisplayMode`) |
| `ToolbarMusicButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L554) (`load`) |
| `ToolbarUserButton.cs` | [osu-lazer/src/toolbar.rs](../crates/osu-lazer/src/toolbar.rs#L582) (`load`) |

## osu/osu.Game/Rulesets/Difficulty

| Lazer file | Ported to |
|---|---|
| `DifficultyCalculator.cs` | [osu-pp/src/diff/mod.rs](../crates/osu-pp/src/diff/mod.rs#L94) (`Calculate`) |

## osu/osu.Game/Rulesets/Difficulty/Preprocessing

| Lazer file | Ported to |
|---|---|
| `DifficultyHitObject.cs` | [osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L34) (`BaseObject`, `Next`, `Previous`) |

## osu/osu.Game/Rulesets/Difficulty/Skills

| Lazer file | Ported to |
|---|---|
| `HarmonicSkill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L386) (`CountTopWeightedObjectDifficulties`, `DifficultyValue`) |
| `Skill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L69) (`ObjectDifficulties`, `Process`) |
| `VariableLengthStrainSkill.cs` | [osu-pp/src/diff/skills.rs](../crates/osu-pp/src/diff/skills.rs#L14) (`CountTopWeightedStrains`, `StrainPeak`) |

## osu/osu.Game/Rulesets/Difficulty/Utils

| Lazer file | Ported to |
|---|---|
| `DiffUtils.cs` | [osu-pp/src/diff/util.rs](../crates/osu-pp/src/diff/util.rs#L25) (`BPMToMilliseconds`, `Logistic`, `MillisecondsToBPM`, `Norm`, `Pow`, `ReverseLerp`, ...) |

## osu/osu.Game/Rulesets/Judgements

| Lazer file | Ported to |
|---|---|
| `DrawableJudgement.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L223)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L438) (`runAnimation`) |
| `Judgement.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L19) (`DEFAULT_MAX_HEALTH_INCREASE`, `HealthIncreaseFor`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1173) (`MinResult`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L169) (`MinResult`) |
| `JudgementResult.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L233) (`GameplayRate`, `TimeOffset`) |

## osu/osu.Game/Rulesets/Mods

| Lazer file | Ported to |
|---|---|
| `MetronomeBeat.cs` | [osu-app/src/beat_sounds.rs](../crates/osu-app/src/beat_sounds.rs#L79)<br>[osu-core/src/beat_sync.rs](../crates/osu-core/src/beat_sync.rs#L116) (`OnNewBeat`) |
| `Mod.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L146) (`GetSettingTooltipText`, `ResetSettingsToDefaults`, `SettingDescription`, `UsesDefaultConfiguration`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L66) (`AdjustRank`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L98) (`ExtendedIconInformation`, `Ranked`) |
| `ModAccuracyChallenge.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L85)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1522) (`ApplyToScoreProcessor`) |
| `ModCinema.cs` | [osu-app/src/frame.rs](../crates/osu-app/src/frame.rs#L42) (`ApplyToPlayer`) |
| `ModDaycore.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L99) (`cs`) |
| `ModDifficultyAdjust.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L74) (`ApplySettings`) |
| `ModDoubleTime.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L23)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L116) |
| `ModEasy.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L450) (`ApplyToDifficulty`)<br>[osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L60) (`ApplyToDifficulty`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L231) (`IncompatibleMods`) |
| `ModEasyWithExtraLives.cs` | [osu-core/src/mods.rs](../crates/osu-core/src/mods.rs#L163) (`Retries`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L394) (`PerformFail`, `Retries`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L492) (`Retries`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L210) (`SettingDescription`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L137) (`Retries`) |
| `ModExtensions.cs` | [osu-lazer/src/hud/mods.rs](../crates/osu-lazer/src/hud/mods.rs#L82) (`AsOrdered`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L87) (`AsOrdered`) |
| `ModFailCondition.cs` | [osu-app/src/args.rs](../crates/osu-app/src/args.rs#L116)<br>[osu-app/src/lazer_mods.rs](../crates/osu-app/src/lazer_mods.rs#L52) (`Restart`)<br>[osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L19) (`RestartOnFail`)<br>[osu-menu/src/options.rs](../crates/osu-menu/src/options.rs#L134) (`Restart`) |
| `ModFlashlight.cs` | [osu-app/src/lazer_field.rs](../crates/osu-app/src/lazer_field.rs#L351) (`Flashlight`)<br>[osu-lazer/src/playfield/flashlight.rs](../crates/osu-lazer/src/playfield/flashlight.rs#L22) (`BreakTimeScale`, `GetComboScaleFor`) |
| `ModHalfTime.cs` | [osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L368) (`SpeedChange`) |
| `ModHardRock.cs` | [osu-lazer/src/mod_select/attributes.rs](../crates/osu-lazer/src/mod_select/attributes.rs#L67) (`ApplyToDifficulty`) |
| `ModHidden.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L82) (`cs`) |
| `ModNightcore.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L62) (`cs`) |
| `ModPerfect.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L93) |
| `ModRateAdjust.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L191) (`SettingDescription`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L122) (`ExtendedIconInformation`) |
| `ModSuddenDeath.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L91) |
| `ModType.cs` | [osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L10) (`Humanize`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L75) |
| `ModWithVisibilityAdjustment.cs` | [osu-app/src/mod_extras.rs](../crates/osu-app/src/mod_extras.rs#L147)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L102) (`FirstObject`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L144) (`FirstObject`) |

## osu/osu.Game/Rulesets/Objects

| Lazer file | Ported to |
|---|---|
| `HitObject.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L593) (`Position`)<br>[osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L457) (`ApplyDefaults`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L287) (`Samples`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L456) (`CreateHitSampleInfo`, `CreateSlidingSamples`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L108) (`MaximumJudgementOffset`, `StartTime`)<br>[osu-lazer/src/triangles/pieces.rs](../crates/osu-lazer/src/triangles/pieces.rs#L23) (`StartTime`) |
| `PathControlPoint.cs` | [osu-core/src/path.rs](../crates/osu-core/src/path.rs#L25) |
| `SliderEventGenerator.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L638) (`Generate`) |
| `SliderPath.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L146) (`PositionAt`)<br>[osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L830)<br>[osu-core/src/path.rs](../crates/osu-core/src/path.rs#L39) |

## osu/osu.Game/Rulesets/Objects/Drawables

| Lazer file | Ported to |
|---|---|
| `DrawableHitObject.cs` | [osu-app/src/legacy/mod.rs](../crates/osu-app/src/legacy/mod.rs#L213) (`UpdateComboColour`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L212) (`UpdateComboColour`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L27) (`CalculateSamplePlaybackBalance`, `MINIMUM_SAMPLE_VOLUME`)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L159) (`CalculateSamplePlaybackBalance`)<br>[osu-core/src/golden.rs](../crates/osu-core/src/golden.rs#L167) (`MINIMUM_SAMPLE_VOLUME`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1488) (`ApplyResult`, `UpdateState`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L339) (`ApplyResult`, `HitStateUpdateTime`, `UpdateInitialTransforms`, `UpdateResult`, `UpdateState`)<br>[osu-lazer/src/argon/spinner.rs](../crates/osu-lazer/src/argon/spinner.rs#L222) (`OnApply`)<br>[osu-lazer/src/playfield/dho.rs](../crates/osu-lazer/src/playfield/dho.rs#L48) (`UpdateInitialTransforms`, `UpdateState`)<br>[osu-lazer/src/playfield/nested.rs](../crates/osu-lazer/src/playfield/nested.rs#L337) (`ApplyResult`, `HitStateUpdateTime`, `LoadComplete`, `Update`, `UpdateAfterChildren`)<br>[osu-lazer/src/playfield/slider.rs](../crates/osu-lazer/src/playfield/slider.rs#L517) (`HitStateUpdateTime`)<br>[osu-lazer/src/playfield/spinner.rs](../crates/osu-lazer/src/playfield/spinner.rs#L109) (`Apply`, `ApplyResult`, `HitStateUpdateTime`, `OnApply`, `OnFree`)<br>[osu-lazer/src/triangles/spinner.rs](../crates/osu-lazer/src/triangles/spinner.rs#L51) (`OnApply`) |

## osu/osu.Game/Rulesets/Objects/Legacy

| Lazer file | Ported to |
|---|---|
| `ConvertHitObjectParser.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L513) (`Parse`, `convertPathString`, `convertPathType`, `convertPoints`)<br>[osu-core/src/samples.rs](../crates/osu-core/src/samples.rs#L353) (`SampleBankInfo`, `convertSoundType`, `readCustomSampleBanks`) |
| `ConvertSlider.cs` | [osu-core/src/legacy.rs](../crates/osu-core/src/legacy.rs#L39) (`Distance`, `NodeSamples`, `Velocity`, `base_scoring_distance`) |
| `LegacyRulesetExtensions.cs` | [osu-core/src/beatmap.rs](../crates/osu-core/src/beatmap.rs#L352) (`GetPrecisionAdjustedBeatLength`)<br>[osu-core/src/difficulty.rs](../crates/osu-core/src/difficulty.rs#L109) (`CalculateScaleFromCircleSize`) |

## osu/osu.Game/Rulesets/Objects/Pooling

| Lazer file | Ported to |
|---|---|
| `PooledDrawableWithLifetimeContainer.cs` | [osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L576) (`CheckChildrenLife`) |

## osu/osu.Game/Rulesets/Objects/Types

| Lazer file | Ported to |
|---|---|
| `IHasComboInformation.cs` | [osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L102) (`NewCombo`) |
| `PathType.cs` | [osu-core/src/path.rs](../crates/osu-core/src/path.rs#L13) |

## osu/osu.Game/Rulesets/Replays

| Lazer file | Ported to |
|---|---|
| `AutoGenerator.cs` | [osu-app/src/autoplay.rs](../crates/osu-app/src/autoplay.rs#L13) (`KEY_UP_DELAY`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L33) (`KEY_UP_DELAY`) |
| `FramedReplayInputHandler.cs` | [osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L124) (`SetFrameFromTime`) |

## osu/osu.Game/Rulesets/Scoring

| Lazer file | Ported to |
|---|---|
| `DrainingHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L13) (`ApplyBeatmap`, `ComputeDrainRate`, `Update`, `min_health_target`, `minimum_health_error`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L756) (`Update`) |
| `HealthProcessor.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L114) (`Health`)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L504) (`ApplyResultInternal`, `TriggerFailure`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L457) (`Health`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L242) (`Health`) |
| `HitEvent.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L82) |
| `HitEventExtensions.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L422) (`CalculateUnstableRate`)<br>[osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L176) (`CalculateAverageHitError`, `CalculateUnstableRate`) |
| `HitResult.cs` | [osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L737) (`GetDescription`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L9)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L25)<br>[osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L40) (`GetDescription`, `IsHit`, `IsTick`)<br>[osu-pp/src/diff/object.rs](../crates/osu-pp/src/diff/object.rs#L132) (`Great`) |
| `HitWindows.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L99) (`WindowFor`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L27) (`CanBeHit`, `ResultFor`)<br>[osu-judge/tests/it/rules.rs](../crates/osu-judge/tests/it/rules.rs#L41) (`ResultFor`)<br>[osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L57) (`ResultFor`)<br>[osu-lazer/tests/it/circle_states.rs](../crates/osu-lazer/tests/it/circle_states.rs#L43) (`ResultFor`) |
| `JudgementProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L427) (`SimulateAutoplay`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L258) (`EnumerateHitObjects`, `SimulateAutoplay`) |
| `LegacyDrainingHealthProcessor.cs` | [osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L82) (`ComputeDrainRate`, `GetHealthIncreaseFor`, `HpMultiplierNormal`) |
| `ScoreMultiplierCalculator.cs` | [osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L343) (`CalculateFor`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L326) (`CalculateFor`) |
| `ScoreProcessor.cs` | [osu-app/src/input.rs](../crates/osu-app/src/input.rs#L112) (`TotalScore`)<br>[osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L70) (`RankFromScore`)<br>[osu-app/src/screens.rs](../crates/osu-app/src/screens.rs#L171) (`RankFromScore`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L153) (`Accuracy`, `ApplyResultInternal`, `COMBO_EXPONENT`, `Combo`, `GetBaseScoreForResult`, `GetBonusScoreChange`, ...)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L53) (`AccuracyCutoffFromRank`) |

## osu/osu.Game/Rulesets/UI

| Lazer file | Ported to |
|---|---|
| `DrawableRuleset.cs` | [osu-app/src/offscreen.rs](../crates/osu-app/src/offscreen.rs#L32) (`GameplayStartTime`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L283) (`GameplayStartTime`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L234) (`GameplayStartTime`) |
| `FrameStabilityContainer.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L286)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L253) (`applyFrameStability`, `updateClock`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L16) (`applyFrameStability`, `updateClock`)<br>[osu-judge/tests/robustness.rs](../crates/osu-judge/tests/robustness.rs#L249) (`applyFrameStability`) |
| `JudgementPooler.cs` | [osu-lazer/src/playfield/judgement.rs](../crates/osu-lazer/src/playfield/judgement.rs#L328) (`DrawableJudgementPool`) |
| `ModIcon.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L36) (`MOD_ICON_SIZE`) |
| `ModTooltip.cs` | [osu-lazer/src/song_select/footer_tooltips.rs](../crates/osu-lazer/src/song_select/footer_tooltips.rs#L71) (`SetContent`) |
| `Playfield.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L692) (`Cursor`) |

## osu/osu.Game/Scoring

| Lazer file | Ported to |
|---|---|
| `HitResultDisplayStatistic.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L207) |
| `ScoreInfo.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L141) |
| `ScoreInfoExtensions.cs` | [osu-app/src/scores.rs](../crates/osu-app/src/scores.rs#L203) (`GetDisplayScore`)<br>[osu-judge/src/result.rs](../crates/osu-judge/src/result.rs#L273) (`GetDisplayScore`, `convertStandardisedToClassic`, `getDisplayScore`)<br>[osu-judge/tests/it/score_health.rs](../crates/osu-judge/tests/it/score_health.rs#L203) (`convertStandardisedToClassic`)<br>[osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L183) (`GetMaximumAchievableCombo`, `GetStatisticsForDisplay`) |
| `ScoreManager.cs` | [osu-app/src/lazer_flow.rs](../crates/osu-app/src/lazer_flow.rs#L715) (`GetBindableTotalScore`) |
| `ScoreRank.cs` | [osu-lazer/src/results/data.rs](../crates/osu-lazer/src/results/data.rs#L13) |

## osu/osu.Game/Screens/Backgrounds

| Lazer file | Ported to |
|---|---|
| `BackgroundScreenBeatmap.cs` | [osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L30) |

## osu/osu.Game/Screens/Footer

| Lazer file | Ported to |
|---|---|
| `ScreenBackButton.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L45) (`BUTTON_WIDTH`) |
| `ScreenFooter.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L31) (`HEIGHT`, `RegisterActiveOverlayContainer`, `clearActiveOverlayContainer`, `delay_per_button`, `transition_duration`, `updateColourScheme`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L28) (`HEIGHT`) |
| `ScreenFooterButton.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L35) (`AppearFromBottom`, `CORNER_RADIUS`, `DisappearToBottom`, `UpdateDisplay`) |

## osu/osu.Game/Screens/Menu

| Lazer file | Ported to |
|---|---|
| `ButtonArea.cs` | [osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L527) (`ButtonSystemState`) |
| `ButtonSystem.cs` | [osu-lazer/src/main_menu/button_system.rs](../crates/osu-lazer/src/main_menu/button_system.rs#L365) (`OnKeyDown`, `OnPressed`, `SetOsuLogo`, `StopSamplePlayback`, `goBack`, `onOsuLogo`, ...) |
| `HoldToExitGameOverlay.cs` | [osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L174) (`Abort`, `OnPressed`, `OnReleased`) |
| `IntroScreen.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L269) (`OnResuming`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L134) (`LoadComplete`, `OnResuming`, `StartTrack`) |
| `IntroTriangles.cs` | [osu-app/src/lazer_menu.rs](../crates/osu-app/src/lazer_menu.rs#L472)<br>[osu-lazer/src/main_menu/intro.rs](../crates/osu-lazer/src/main_menu/intro.rs#L353) (`TrianglesIntroSequence`) |
| `LogoVisualisation.cs` | [osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L114) (`VisualisationDrawNode`, `updateAmplitudes`) |
| `MainMenu.cs` | [osu-lazer/src/main_menu/screen.rs](../crates/osu-lazer/src/main_menu/screen.rs#L192) (`LogoArriving`, `OnEntering`, `OnSuspending`) |
| `MainMenuButton.cs` | [osu-lazer/src/main_menu/button.rs](../crates/osu-lazer/src/main_menu/button.rs#L292) (`HandlePositionalInput`, `LoadComplete`, `OnHover`, `OnHoverLost`, `OnNewBeat`, `Update`, ...) |
| `MenuSideFlashes.cs` | [osu-lazer/src/main_menu/misc.rs](../crates/osu-lazer/src/main_menu/misc.rs#L86) (`OnNewBeat`) |
| `OsuLogo.cs` | [osu-lazer/src/main_menu/logo.rs](../crates/osu-lazer/src/main_menu/logo.rs#L335) (`AppendAnimatingAction`, `HandlePositionalInput`, `OnNewBeat`) |

## osu/osu.Game/Screens/OnlinePlay/Matchmaking/RankedPlay

| Lazer file | Ported to |
|---|---|
| `ResultsScreen.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L2607) (`OnPressed`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L40) |

## osu/osu.Game/Screens/Play

| Lazer file | Ported to |
|---|---|
| `ArgonKeyCounter.cs` | [osu-lazer/src/hud/keys.rs](../crates/osu-lazer/src/hud/keys.rs#L14) (`Activate`, `Deactivate`, `load`) |
| `BreakOverlay.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L281) (`Update`, `updateDisplay`) |
| `BreakTracker.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L239) (`updateBreakTime`) |
| `ComboEffects.cs` | [osu-app/src/sounds/director.rs](../crates/osu-app/src/sounds/director.rs#L40) (`onComboChange`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L194)<br>[osu-app/tests/it/hitsounds.rs](../crates/osu-app/tests/it/hitsounds.rs#L255) |
| `FailAnimationContainer.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1678) (`Start`)<br>[osu-audio/src/fail.rs](../crates/osu-audio/src/fail.rs#L23) (`duration`)<br>[osu-audio/src/mixer.rs](../crates/osu-audio/src/mixer.rs#L643) (`Start`, `Stop`)<br>[osu-lazer/src/playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs#L146) (`Start`, `Update`, `applyToPlayfield`, `duration`) |
| `FailOverlay.cs` | [osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L264) (`load`) |
| `GameplayMenuOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1310) (`OnPressed`, `updateInfoText`)<br>[osu-lazer/src/overlay.rs](../crates/osu-lazer/src/overlay.rs#L166) (`Handle`, `OnPressed`, `PopIn`, `PopOut`, `updateInfoText`) |
| `HUDOverlay.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L78) |
| `HotkeyRetryOverlay.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L1892) |
| `MasterGameplayClockContainer.cs` | [osu-app/src/play_keys.rs](../crates/osu-app/src/play_keys.rs#L116) (`MINIMUM_SKIP_TIME`)<br>[osu-judge/src/replay.rs](../crates/osu-judge/src/replay.rs#L28) |
| `Player.cs` | [osu-app/src/app.rs](../crates/osu-app/src/app.rs#L808) (`OnDeactivated`, `Pause`, `RESULTS_DISPLAY_DELAY`, `RestartCount`, `onFail`)<br>[osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L115) (`IsBreakTime`)<br>[osu-judge/src/judge.rs](../crates/osu-judge/src/judge.rs#L1514)<br>[osu-lazer/src/playfield/capture.rs](../crates/osu-lazer/src/playfield/capture.rs#L276) (`IsBreakTime`) |
| `PlayerLoader.cs` | [osu-app/src/break_dim.rs](../crates/osu-app/src/break_dim.rs#L46) (`ContentIn`)<br>[osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L856) (`BACKGROUND_BLUR`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L38) |
| `ResumeOverlay.cs` | [osu-lazer/src/resume.rs](../crates/osu-lazer/src/resume.rs#L24) (`TRANSITION_TIME`) |
| `SkipOverlay.cs` | [osu-lazer/src/hud/skip.rs](../crates/osu-lazer/src/hud/skip.rs#L138) (`Update`) |
| `SquareGraph.cs` | [osu-lazer/src/hud/default_progress.rs](../crates/osu-lazer/src/hud/default_progress.rs#L216) (`Column`, `Progress`, `RecreateGraph`, `recalculateValues`) |

## osu/osu.Game/Screens/Play/Break

| Lazer file | Ported to |
|---|---|
| `BreakArrows.cs` | [osu-lazer/src/hud/breaks.rs](../crates/osu-lazer/src/hud/breaks.rs#L355) (`BreakArrows`, `Hide`, `Show`) |

## osu/osu.Game/Screens/Play/HUD

| Lazer file | Ported to |
|---|---|
| `ArgonAccuracyCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L158) |
| `ArgonComboCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L190) |
| `ArgonHealthDisplay.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L229)<br>[osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L81) (`Update`)<br>[osu-app/src/play.rs](../crates/osu-app/src/play.rs#L393) (`onNewJudgement`)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L185) (`Flash`, `HealthChanged`, `finishMissDisplay`, `triggerMissDisplay`, `updateContentSize`, `updatePathProgress`) |
| `ArgonScoreCounter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L212) |
| `ArgonSongProgress.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L261) |
| `ArgonSongProgressGraph.cs` | [osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L54) (`Objects`) |
| `ArgonWedgePiece.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L591) |
| `DefaultHealthDisplay.cs` | [osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L320) (`Flash`) |
| `DefaultKeyCounter.cs` | [osu-lazer/src/hud/triangles.rs](../crates/osu-lazer/src/hud/triangles.rs#L413) (`load`, `updateGlowSprite`) |
| `DrawableGameplayLeaderboardScore.cs` | [osu-lazer/src/hud/leaderboard.rs](../crates/osu-lazer/src/hud/leaderboard.rs#L118) (`Update`, `load`) |
| `GameplayScoreCounter.cs` | [osu-app/src/lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs#L320)<br>[osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L319) (`load`, `updateDisplayScore`) |
| `HealthDisplay.cs` | [osu-app/src/play.rs](../crates/osu-app/src/play.rs#L389) (`onNewJudgement`)<br>[osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L248) (`FinishInitialAnimation`, `startInitialAnimation`) |
| `InputTrigger.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L491) (`Activate`) |
| `KeyCounter.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L118) (`Activate`)<br>[osu-lazer/src/hud/textures.rs](../crates/osu-lazer/src/hud/textures.rs#L3) |
| `ModDisplay.cs` | [osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L34) (`MOD_ICON_SCALE`) |
| `SongProgressInfo.cs` | [osu-lazer/src/hud/progress.rs](../crates/osu-lazer/src/hud/progress.rs#L116) (`Update`, `formatTime`) |
| `SpectatorList.cs` | [osu-lazer/src/hud/spectators.rs](../crates/osu-lazer/src/hud/spectators.rs#L44) (`updateAppearance`) |

## osu/osu.Game/Screens/Play/HUD/ArgonHealthDisplayParts

| Lazer file | Ported to |
|---|---|
| `ArgonHealthDisplayBar.cs` | [osu-lazer/src/hud/health.rs](../crates/osu-lazer/src/hud/health.rs#L153) (`ApplyState`) |

## osu/osu.Game/Screens/Play/HUD/HitErrorMeters

| Lazer file | Ported to |
|---|---|
| `BarHitErrorMeter.cs` | [osu-app/src/hud.rs](../crates/osu-app/src/hud.rs#L383)<br>[osu-lazer/src/hud/hit_error.rs](../crates/osu-lazer/src/hud/hit_error.rs#L170) (`JudgementLine`, `OnNewJudgement`, `createColourBars`, `getRelativeJudgementPosition`) |
| `LegacyBarHitErrorMeter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L311) |

## osu/osu.Game/Screens/Play/PlayerSettings

| Lazer file | Ported to |
|---|---|
| `BeatmapOffsetControl.cs` | [osu-app/src/offsets.rs](../crates/osu-app/src/offsets.rs#L18) (`OnPressed`)<br>[osu-lazer/src/player_loader/settings.rs](../crates/osu-lazer/src/player_loader/settings.rs#L191) (`GetOffsetExplanatoryText`, `computeSuggestedOffset`) |

## osu/osu.Game/Screens/Ranking

| Lazer file | Ported to |
|---|---|
| `PanelState.cs` | [osu-lazer/src/results/panel.rs](../crates/osu-lazer/src/results/panel.rs#L29) |

## osu/osu.Game/Screens/Ranking/Expanded/Accuracy

| Lazer file | Ported to |
|---|---|
| `AccuracyCircle.cs` | [osu-lazer/src/results/accuracy.rs](../crates/osu-lazer/src/results/accuracy.rs#L412) (`inverseEasing`) |

## osu/osu.Game/Screens/Ranking/Statistics

| Lazer file | Ported to |
|---|---|
| `HitEventTimingDistributionGraph.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L290) |
| `StatisticsPanel.cs` | [osu-lazer/src/results/stat_items.rs](../crates/osu-lazer/src/results/stat_items.rs#L47) (`populateStatistics`) |

## osu/osu.Game/Screens/Select

| Lazer file | Ported to |
|---|---|
| `BeatmapCarousel.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L486) (`Filter`, `GetScrollTarget`, `GetSpacingBetweenPanels`, `HandleFilterCompleted`, `HandleItemActivated`, `HandleItemSelected`, ...)<br>[osu-lazer/tests/it/song_select_logic.rs](../crates/osu-lazer/tests/it/song_select_logic.rs#L35) (`NextRandom`) |
| `BeatmapCarouselFilterGrouping.cs` | [osu-lazer/src/song_select/carousel.rs](../crates/osu-lazer/src/song_select/carousel.rs#L738) (`Run`) |
| `BeatmapCarouselFilterMatching.cs` | [osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L213) (`Filter`) |
| `BeatmapClearScoresDialog.cs` | [osu-app/src/menu_screen.rs](../crates/osu-app/src/menu_screen.rs#L1413) |
| `BeatmapDetailsArea.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L30) (`Header`, `load`) |
| `BeatmapLeaderboardScore.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L26) (`HEIGHT`, `load`) |
| `BeatmapLeaderboardWedge.cs` | [osu-lazer/src/song_select/details.rs](../crates/osu-lazer/src/song_select/details.rs#L21) (`SPACING_BETWEEN_SCORES`, `load`, `updateScores`) |
| `BeatmapTitleWedge.cs` | [osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L127) (`Statistic`, `updateDisplay`) |
| `FilterControl.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L18) (`DifficultyRangeSlider`, `corner_radius`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L26) (`HEIGHT_FROM_SCREEN_TOP`) |
| `FilterCriteria.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L50) (`MatchMode`, `OptionalRange`, `OptionalTextFilter`, `RequiresSorting`, `SearchText`)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L26) (`OptionalRange`, `OptionalTextFilter`, `SearchText`) |
| `FilterQueryParser.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L242) (`ApplyQueries`, `tryUpdateCriteriaRange`, `tryUpdateLengthRange`)<br>[osu-menu/src/filter.rs](../crates/osu-menu/src/filter.rs#L61) (`tryUpdateCriteriaRange`, `tryUpdateLengthRange`) |
| `FooterButtonMods.cs` | [osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L209)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L30) (`BAR_HEIGHT`, `duration`, `mod_display_portion`, `updateDisplay`) |
| `FooterButtonOptions.cs` | [osu-app/src/lazer_select.rs](../crates/osu-app/src/lazer_select.rs#L490) (`beatmapChanged`)<br>[osu-lazer/src/song_select/footer.rs](../crates/osu-lazer/src/song_select/footer.rs#L357) (`Popover`)<br>[osu-lazer/src/song_select/host.rs](../crates/osu-lazer/src/song_select/host.rs#L309) (`Popover`, `beatmapChanged`)<br>[osu-lazer/src/song_select/options_popover.rs](../crates/osu-lazer/src/song_select/options_popover.rs#L122) (`Action`, `GetPopover`, `Popover`, `beatmapChanged`) |
| `NoResultsPlaceholder.cs` | [osu-lazer/src/song_select/placeholder.rs](../crates/osu-lazer/src/song_select/placeholder.rs#L23) (`load`, `updateText`) |
| `Panel.cs` | [osu-lazer/src/song_select/panel.rs](../crates/osu-lazer/src/song_select/panel.rs#L13) (`CORNER_RADIUS`, `DURATION`, `active_x_offset`) |
| `PanelBeatmap.cs` | [osu-lazer/src/song_select/panel_beatmap.rs](../crates/osu-lazer/src/song_select/panel_beatmap.rs#L12) (`HEIGHT`) |
| `PanelBeatmapSet.cs` | [osu-lazer/src/song_select/panel_set.rs](../crates/osu-lazer/src/song_select/panel_set.rs#L12) (`HEIGHT`) |
| `PanelGroup.cs` | [osu-lazer/src/song_select/panel_group.rs](../crates/osu-lazer/src/song_select/panel_group.rs#L16) (`HEIGHT`) |
| `SongSelect.cs` | [osu-app/src/shell.rs](../crates/osu-app/src/shell.rs#L186) (`OnExiting`)<br>[osu-lazer/src/song_select/background.rs](../crates/osu-lazer/src/song_select/background.rs#L24) (`updateBackgroundDim`)<br>[osu-lazer/src/song_select/screen.rs](../crates/osu-lazer/src/song_select/screen.rs#L24) (`CORNER_RADIUS_HIDE_OFFSET`, `OnPressed`, `SELECTION_DEBOUNCE`, `Update`, `filter_delay`, `newItemsPresented`, ...)<br>[osu-lazer/src/song_select/tests.rs](../crates/osu-lazer/src/song_select/tests.rs#L80) (`SELECTION_DEBOUNCE`, `criteriaChanged`)<br>[osu-lazer/src/song_select/wedge.rs](../crates/osu-lazer/src/song_select/wedge.rs#L22) (`WEDGE_CONTENT_MARGIN`) |
| `WedgeBackground.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L73) |

## osu/osu.Game/Screens/Select/Filter

| Lazer file | Ported to |
|---|---|
| `Operator.cs` | [osu-lazer/src/song_select/criteria.rs](../crates/osu-lazer/src/song_select/criteria.rs#L59) (`cs`) |
| `SortMode.cs` | [osu-lazer/src/song_select/filter_control.rs](../crates/osu-lazer/src/song_select/filter_control.rs#L651) |

## osu/osu.Game/Skinning

| Lazer file | Ported to |
|---|---|
| `ArgonProSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L255) (`GetSample`) |
| `ArgonSkin.cs` | [osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs#L23) (`SetDefaultConfiguration`)<br>[osu-app/src/skin.rs](../crates/osu-app/src/skin.rs#L26)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L253) (`GetSample`)<br>[osu-app/tests/it/skin_sounds.rs](../crates/osu-app/tests/it/skin_sounds.rs#L3) (`GetSample`)<br>[osu-lazer/src/argon/skin.rs](../crates/osu-lazer/src/argon/skin.rs#L28) (`Configuration`) |
| `DefaultLegacySkin.cs` | [osu-app/tools/extract-lazer-assets/Program.cs](../crates/osu-app/tools/extract-lazer-assets/Program.cs#L34)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L226) (`SetDefaultConfiguration`) |
| `ISkin.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L139) (`HasFont`) |
| `ISkinSource.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L134) (`FindProvider`, `GetConfig`, `HasFont`) |
| `LegacyAccuracyCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L178) |
| `LegacyBeatmapSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L378) (`GetSample`) |
| `LegacyColourCompatibility.cs` | [osu-lazer/src/argon/circle.rs](../crates/osu-lazer/src/argon/circle.rs#L78) (`DisallowZeroAlpha`) |
| `LegacyDefaultComboCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L211) |
| `LegacyFont.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L68) |
| `LegacyHealthDisplay.cs` | [osu-app/src/hud_anim.rs](../crates/osu-app/src/hud_anim.rs#L124) (`LegacyMarker`, `Update`, `getFillColour`)<br>[osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L16)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L329) (`load`) |
| `LegacyJudgementPieceNew.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L246) |
| `LegacyJudgementPieceOld.cs` | [osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L238) (`PlayAnimation`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L353) |
| `LegacyKeyCounter.cs` | [osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L23) (`transition_duration`) |
| `LegacyKeyCounterDisplay.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L34)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L550)<br>[osu-app/src/legacy/overlay.rs](../crates/osu-app/src/legacy/overlay.rs#L347) |
| `LegacyKiaiFlashingDrawable.cs` | [osu-app/src/anim.rs](../crates/osu-app/src/anim.rs#L516) (`OnNewBeat`)<br>[osu-app/src/legacy/draw.rs](../crates/osu-app/src/legacy/draw.rs#L72) |
| `LegacyScoreCounter.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L164) |
| `LegacySkin.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L66) (`STABLE_MAGIC_SCALE_FACTOR`)<br>[osu-app/src/legacy/load.rs](../crates/osu-app/src/legacy/load.rs#L440) (`STABLE_MAGIC_SCALE_FACTOR`)<br>[osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L236) (`getLegacyLookupNames`)<br>[osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L266) (`GetDrawableComponent`, `getJudgementAnimation`)<br>[osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L278) (`GetComboColour`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L15) (`AllowHighResolutionSprites`, `GetSample`, `GetTexture`, `UseCustomSampleBanks`)<br>[osu-skin/src/sound.rs](../crates/osu-skin/src/sound.rs#L69) (`getFallbackSampleNames`)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L6) (`STABLE_MAGIC_SCALE_FACTOR`) |
| `LegacySkinDecoder.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L194) (`ParseLine`) |
| `LegacySkinExtensions.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L25) (`GetAnimation`, `GetFontPrefix`, `getFrameLength`)<br>[osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L49) (`WithMaximumSize`) |
| `LegacySkinTransformer.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L382) (`GetSample`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L194) (`GetSample`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L312) (`GetSample`) |
| `LegacySongProgress.cs` | [osu-app/src/legacy/hud.rs](../crates/osu-app/src/legacy/hud.rs#L193) |
| `LegacySpriteText.cs` | [osu-skin/src/elements.rs](../crates/osu-skin/src/elements.rs#L367)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L85) (`LegacyGlyphStore`) |
| `MaxDimensionLimitedTextureLoaderStore.cs` | [osu-skin/src/texture.rs](../crates/osu-skin/src/texture.rs#L11) (`max_supported_texture_size`) |
| `RealmBackedResourceStore.cs` | [osu-skin/src/files.rs](../crates/osu-skin/src/files.rs#L13) (`getPathForFile`, `initialiseFileCache`) |
| `Skin.cs` | [osu-library/src/lazer_data.rs](../crates/osu-library/src/lazer_data.rs#L210)<br>[osu-library/src/realm.rs](../crates/osu-library/src/realm.rs#L800)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L57) |
| `SkinComboColourLookup.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L238) |
| `SkinConfiguration.cs` | [osu-skin/src/ini.rs](../crates/osu-skin/src/ini.rs#L43) (`DEFAULT_COMBO_COLOURS`, `LATEST_VERSION`)<br>[osu-skin/src/skin.rs](../crates/osu-skin/src/skin.rs#L23) (`AllowDefaultComboColoursFallback`) |
| `SkinCustomColourLookup.cs` | [osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L218) |
| `SkinManager.cs` | [osu-app/src/sounds/mod.rs](../crates/osu-app/src/sounds/mod.rs#L26) (`AllSources`)<br>[osu-skin/src/stack.rs](../crates/osu-skin/src/stack.rs#L3) (`AllSources`) |
| `TrianglesSkin.cs` | [osu-app/src/sounds/plan.rs](../crates/osu-app/src/sounds/plan.rs#L257) (`GetSample`) |

## osu/osu.Game/Skinning/Components

| Lazer file | Ported to |
|---|---|
| `BoxElement.cs` | [osu-lazer/src/hud/overlay.rs](../crates/osu-lazer/src/hud/overlay.rs#L607) |

## osu/osu.Game/Utils

| Lazer file | Ported to |
|---|---|
| `ColourUtils.cs` | [osu-lazer/src/song_select/theme.rs](../crates/osu-lazer/src/song_select/theme.rs#L142) (`SampleFromLinearGradient`) |
| `FormatUtils.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L365) (`RoundBPM`) |
| `ModUtils.cs` | [osu-lazer/src/mod_select/footer.rs](../crates/osu-lazer/src/mod_select/footer.rs#L35) (`FormatScoreMultiplier`)<br>[osu-lazer/src/mod_select/model.rs](../crates/osu-lazer/src/mod_select/model.rs#L255) (`CheckCompatibleSet`)<br>[osu-lazer/src/song_select/footer_mods.rs](../crates/osu-lazer/src/song_select/footer_mods.rs#L150) (`FormatScoreMultiplier`) |
| `PeriodTracker.cs` | [osu-judge/src/assist.rs](../crates/osu-judge/src/assist.rs#L52)<br>[osu-judge/src/health.rs](../crates/osu-judge/src/health.rs#L386) (`IsInAny`, `nearestIndex`) |
