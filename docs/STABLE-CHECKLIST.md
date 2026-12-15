# osu-rs stable look checklist

**Counts (in scope, PROVEN + PORTED + PARTIAL + MISSING):** PROVEN 0, PORTED 61, PARTIAL 4, MISSING 0 (65 rows); OUT 4 rows, not counted.

**PROVEN share of in-scope rows:** 0.0 % (0 of 65). Recount: the status column of this file. Real stable captures exist since 2026-12-08 (`.assets/stable-ref`: 18 stills at 1920x1080, 3 recordings, plus `2026-12-14/` with 18 more stills and 2 recordings), and `stable_song_select.rs` and `stable_screens.rs` compare against them; no row is PROVEN yet because no screen meets the proof rule (0.5 px, colour 1/255, text exact) over the full frame.

**How this list was made:** read-only pass on 2026-12-08 over `AGENTS.md` (scope), `docs/PORT-CHECKLIST.md` (the format and the rows that mention the stable look), the `Presentation::Stable` code in `crates/osu-app` (`settings.rs`, `legacy/`, `screens.rs`, `options.rs`, `stable.rs`, `screen_flow.rs`, `game.rs`, `menu_screen.rs`, `break_dim.rs`), `crates/osu-menu/src`, the git log for "stable", and the screen list in the osu! wiki's skinning pages. Stable is closed source: no oracle exists, so nothing here is compared with stable's own output yet. Rows that follow the lazer classic-skin compare say so; they are not stable proofs.

Status meanings (same as `PORT-CHECKLIST.md`, with stable as the reference): PROVEN = an automated test compares our output with captures of real stable (none exist yet, see below); PORTED = code exists, matched by hand or by measurement, no automated compare against stable; PARTIAL = ported with a `shortcut:` that changes what the player sees (quoted); MISSING = the stable element has no port (evidence says where the stable look stops); OUT = stable has it, but it is out of scope (online, editor, other modes, storyboards).

Evidence column: `file:line` for what exists; "none" where nothing does. Test names are given where a test checks a value; a test that checks against lazer's output is named as lazer's, not stable's.

Notes on the sources:
- Correction (2026-12-08): the PNGs in `crates/osu-menu/proof/` and `proof/stable-1to1/` are OUR renders, not stable's. The real stable captures are `.assets/stable-ref/*.png` (1920x1080, default skin, the owner's `%LOCALAPPDATA%\osu!` install with 10 sets), and `crates/osu-app/tests/it/stable_song_select.rs` compares against them (below).
- The old stable-style song list lives in `crates/osu-menu`. Its screenshot captures (`crates/osu-menu/proof/stable-1to1/`: 13 PNGs such as `02b-song-select`, `04-mods`, `06-group-dropdown`, `11-group-difficulty`, and 8 more at the folder's root) are in the main checkout, `C:/Users/nevi/Documents/osu-rs`, not in this worktree. They are untracked on purpose (commit 8f489e1: proof screenshots can hold stable art and map backgrounds). No test reads them.
- "Lazer's classic-skin compare" below means a `PORT-CHECKLIST.md` row that is PROVEN against lazer's own legacy-skin output. Lazer's legacy path is built to look like stable, but it is not stable.
- Practice tools (speed, offsets, loop, practice options F-keys) are shared with the lazer look and are not rows here.

## How a row is proven

Stable is closed source and cannot be run by the oracle. Each kind of row needs its own proof:

1. **Pixel and position compares against real stable.** The owner runs stable at 1920x1080 (and 1280x720 and 16:10 where a row needs it) with one fixed skin, one fixed map and a fixed time, and the capture is saved as a golden under `reference/golden/stable/`. Tolerance as in `docs/LAZER-PORT.md`: 0.5 px at 1920x1080, colour and alpha 1/255, text exact. Goldens hold stable art, so they stay untracked (the same rule as `proof/`). Needs: **the owner's own stable install and the owner at the PC for the capture** (no game windows while the user is present: batch the captures for quiet time, per the owner's rule).
2. **Skin element placement from the skinning docs.** The osu! wiki's skinning pages give the element names and the size and place rules (for example the score, combo, accuracy and key-counter elements). A test builds a skin with a known size and checks where each element lands against the documented rule. This proves the placement rule, not the look. Needs **no stable install**; a test skin is made by the test. Evidence says "doc" so it is not mistaken for a stable compare.
3. **Timings from frame captures.** Stable is recorded with PresentMon or a screen capture at a fixed frame rate (`HANDOFF` commit 4cb8b7f did this for stable gameplay frame timing). A fade, a judgement animation or a pause transition is measured from the frames and compared with our timing to the frame. Needs **the owner's stable install on a quiet PC**. A low-spec run needs a test laptop (the test lab's T480s), and that laptop needs its own stable install.
4. **Behaviour the owner checks by hand.** Things like the stable key bindings, the Esc path and the countdown are checked by the owner on stable, with a short written result. These stay PORTED or LEAD until the owner writes the result down.

Plainly: rows marked "stable capture" in the notes below need the owner's stable install. Skin-doc rows need neither stable nor a laptop. Timing rows need stable on a quiet PC. The captures are on disk (untracked, they hold stable art); rows still stop at PORTED or PARTIAL because full frames differ.

## Start-up and intro

| Item | Status | Evidence |
|---|---|---|
| Start-up: stable's intro sequence (logo, welcome sound, then the menu) | PORTED | `crates/osu-app/src/stable_main.rs:81` (`layout_at`: cookie alone centred, then sliding left as the bars come out; clicking the cookie toggles them: open about 430 ms, shut about 1830 ms, both measured); under Presentation=Stable the run opens there (`crates/osu-app/src/menu_screen.rs:1510` in `ensure_lazer`, `screen_flow.rs:187` `stable_main_ready`); the welcome sound plays once, only when the skin has one (`menu_screen/stable_impl.rs:55` `play_stable_welcome`, `crates/osu-app/src/legacy/load.rs:323` `skin_sound`). Tests `the_intro_is_closed_then_open`, `welcome_is_taken_once_and_the_cookie_click_opens`. Slide timings measured from real stable frames (`docs/research/stable-menu-timings.md`): click-open about 430 ms and click-close about 1830 ms, both ease-out (two instances each in `stable-walkthrough.mp4` at 30 fps); the startup hold (1500 ms) is still a hand fit — no stable launch is captured in the recordings |

## Main menu

| Item | Status | Evidence |
|---|---|---|
| Main menu: osu! cookie logo with the beat pulse | PORTED | `crates/osu-app/src/stable_main.rs:313` (`draw`: white ring, pink centre, "osu!"), pulse from the menu music's beat (`stable_main.rs` `pulse_scale`, fed in `menu_screen/stable_impl.rs` `update_stable_main`): measured in the walkthrough as a linear rise of about 2.5 % over each beat snapping back at the beat (10-frame sawtooth at 30 fps), now applied as such. Measured from `.assets/stable-ref/00-main-menu.png` (centred, shut) and `00-main-menu-buttons.png` (centre 690,540 open, ring radius about 400); render test `stable_main_menu_matches_the_capture_layout` (`crates/osu-app/tests/it/stable_main_menu.rs`) checks those pixels offscreen |
| Main menu: Play, Options and Exit buttons with hover and click | PORTED | `crates/osu-app/src/stable_main.rs` (`hit_button`, row-aware `hit_bar`), bars drawn in `stable_main.rs` `draw_bar` (hover measured in the walkthrough: the bar turns pink, about (240,110,160), with a tooltip line and no growth — ours turns pink without growing and draws the tooltip under the shifted label: Play's wording "Enjoy some beat-clicking action!" and its place (label +41/-12 px, tooltip 42 px below centre, ink 302x28 at 1080p) measured from the t=29.0 frame; no other bar is hovered in any capture, so the other lines are plain wordings marked `shortcut:` in code; no click flash found on the Play/Solo clicks); clicks act in `crates/osu-app/src/menu_screen/stable_impl.rs` (`stable_main_click_at`: Play swaps to the Solo/Multi/Back row — a measured about 170 ms cross-fade, submenu tops 336/482/628 — Solo to song select, Back and Esc back to the first row, the greyed Multi inert (online, out of scope), Options to the options panel, Exit quits, the cookie toggles the bars; Enter works as Play then Solo). Bar tops 262/408/554 (Play's top measured from `00-main-menu-buttons.png`, the three stacked on its 146 px pitch, no slot left for Edit/Multiplayer). The skin cursor is submitted to the shared painter and drawn over the overlays (`stable_main.rs` `submit_cursor`), as the song list's is. Tests `stable_main_menu_buttons_and_esc` (`menu_screen/tests.rs`), `buttons_sit_where_the_capture_measured_them`, `the_solo_row_sits_where_the_capture_measured_it`, `play_swaps_to_the_solo_row_and_esc_swaps_back`, `every_bar_has_its_tooltip_line`, `switching_lazer_stable_lazer_restores_lazers_main_menu`; timings and geometry in `docs/research/stable-menu-timings.md` ("Play row swap, submenu geometry and tooltips") |
| Main menu: Edit and Multiplayer buttons | OUT | editor and online play, out of scope (`AGENTS.md`) |
| Main menu: background picture and menu track | PORTED | `crates/osu-app/src/legacy/load.rs:311` (`menu_background_texture`) loads the skin's `menu-background`; `crates/osu-app/src/menu_screen/stable_impl.rs:16` (`ensure_stable_main_art`) uploads it and `crates/osu-app/src/stable_main.rs:193` (`draw_background`) draws it covering the window, dimmed as the bars open. The menu track is the preview music (the selected set's song, looping), whose beat pulses the cookie (`menu_screen/stable_impl.rs:41`). Without a `menu-background` in the skin a drawn gradient stands in (stable's built-in picture is not shipped) |
| Esc and quit: stable's Esc goes back to the main menu; Exit on the main menu quits | PORTED | `crates/osu-app/src/screen_flow.rs:448` (the stable list's Esc/Back with a stable main menu under it returns `Build::MainMenu` instead of the Alt+F4 line; the line remains only where no main menu exists, `screen_flow.rs:545` `back_notice`), `crates/osu-app/src/menu_screen.rs:754` (`back_to_main`'s stable path); on the stable main menu itself, Esc on the Solo row returns to the first row (`stable_main.rs` `press_escape`, wired in `menu_screen/stable_impl.rs` `stable_main_escape_key`). Tests `stable_esc_goes_back_to_the_stable_main_menu`, `esc_without_a_main_menu_still_says_alt_f4` (the no-menu fallback unchanged), `stable_main_menu_buttons_and_esc` (Exit quits), `switching_to_stable_from_song_select_makes_its_main_menu_reachable` (the switch sets `stable_main` from any screen, `screen_flow.rs:182`, without leaving song select; switching back clears it and restores lazer's menu) |

## Song select

| Item | Status | Evidence |
|---|---|---|
| Song list: top bar with title, sort and group dropdowns, options button | PORTED | `crates/osu-menu/src/draw.rs:466` (`draw_top`), `draw.rs:578` (`draw_dropdowns`). Group and Sort measured against 14 and 15 on 2026-12-14 (mean RGB error 95.13 → 38.11 and 60.19 → 13.05). Older measured gap (`stable_song_select.rs`, 3 shots): tabs, boxes and labels within 4 px of stable (not gated; text edges differ by the font rasteriser). Header text lines gated to 2 px (title right edge 8): after the fixes y and x0 are within 1 px, right edges within 3 px; Length and title text now match stable's rule. Star Rating digits differ (ours lazer's, e.g. 5.21 vs stable 5.30) |
| Song list: beatmap-set panel with its difficulty rows | PORTED | `draw.rs:319` (`draw_row`), `draw.rs:306` (`draw_header`); captures `.assets/stable-ref/02-song-select-b.png` and `03-song-select-newbeginnings.png`, measured gap (`stable_song_select.rs`): panel heights within 1 px of stable, stagger x within 1 px on blue and white rows; the whole list sat 5-6 px above stable in 02-b and 03, fixed 2026-12-10 by `FOCUS_Y` 505 to 511 in `crates/osu-menu/src/geo.rs` (the old number read the panels' detected centres, 494.5 and 515, without removing the reveal offset of 10 px that puts those slots either side of the focus line or the panel picture's colour-run centre sitting about 5.5 px above the slot centre; both captures then give a focus line of 510-510.5). After: panel tops within 0-1 px in 02-b (were -6/-6/-5) and 0 to -3 px in 03 (were -5 to -9); list pixel mean error 22.5 to 15.9 (02-b) and 22.1 to 11.2 (03); still one pitch off in 01 (stable's rest line is 495, 515 and 625 in three captures: LEAD, animation state unknown); pink rows not gated (map art). Gated for blue and white rows only. Arrival wipe (`crates/osu-menu/src/geo.rs` `wipe_in_offset`, `WIPE_PX` 900 design px, `WIPE_TAU_MS` 300): measured from three arrivals in the recordings — every panel displaced by one common offset (no per-panel stagger, bands agree within 6 design px at every frame), decaying exponentially (tau 328/299/291 ms, start offset 912/932/876 design px), beginning off-screen at the fade-in's first frame; the offset is added in `draw.rs` (`draw_row`/`draw_header` and both hit tests) from `Menu::begin_wipe_in`  2026-12-14 settled list mean errors for 20, 21, 31 were 61.00 → 14.99, 33.21 → 12.83, 34.44 → 13.33. See the follow-up below. |
| Song list: star rating bars on each row | PORTED | `draw.rs:378` (`draw_stars`) |
| Song list: group headers, group modes (collections, recently played, artist, difficulty, none, BPM, creator, date added, length, mode, rank achieved, title) | PORTED | `crates/osu-menu/src/model.rs` (`GroupMode`), `draw.rs` (`draw_header`). 12 offline options in capture order. Collapsed blue panels with inline difficulty counts. Artist 18 and Difficulty 19 list means 84.56 → 7.60 and 80.44 → 9.56. |
| Song list: sort modes | PORTED | `crates/osu-menu/src/model.rs` (`SortMode`, `build_groups`). Eight options, including local Rank Achieved. Difficulty sorts individual maps. Sort 15 mean 60.19 → 13.05. |
| Song list: search box and query words | PORTED | `draw.rs` (`draw_search`), `filter.rs` (`parse`). Search 17 counts four difficulties for `wave`, mean 43.66 → 14.22. |
| Song list: scroll bar | PORTED | `draw.rs:397` (`draw_scroll`) |
| Song list: local scores panel | PORTED | `draw.rs:657` (`draw_ranking`), `crates/osu-menu/src/scores.rs:7` (`ScoreRow`) |
| Song list: beatmap right-click menu | PORTED | `draw.rs` (`draw_bm_menu`), `menu.rs` (`press_bm`). F3 and right-click open six numbered actions. Button area 16 mean 90.52 → 9.35. |
| Song list: bottom bar with back, mods, random and options buttons | PORTED | `draw.rs:703` (`draw_bottom`) |
| Song list: keys (arrows, Enter, Esc, stable's own keys) | PORTED | `crates/osu-app/src/menu_screen.rs:2244` (`stable_key`) |
| Song list: preview music starts after the selection rests | PARTIAL | `crates/osu-app/src/menu_screen.rs:43` `shortcut:` 150 ms; stable's own rest time was not measured |
| Song list: stable's Songs folder read in place (read-only), with the progress line | PORTED | `crates/osu-app/src/stable.rs:1` (the lookup and the read-only rule), `crates/osu-app/src/game.rs:389` (the scan and its progress line) |
| Song list: stable fonts, pictures and image slots | PORTED | `crates/osu-app/src/menu_screen.rs:1616` (`set_up_stable_menu`); commit 9fc8d22 (skin cursor, stars and mod pictures) |

## Mod select

| Item | Status | Evidence |
|---|---|---|
| Mod select: overlay with the icon grid | PORTED | `crates/osu-menu/src/overlay.rs:120` (`layout`), `crates/osu-app/src/legacy/overlay.rs:235` (`mod_slot`); captures `proof/stable-1to1/04-mods`, `05-mods-auto` |
| Mod select: mod pictures from the skin | PORTED | `crates/osu-app/src/legacy/overlay.rs:197` (`mod_picture`) |
| Mod select: hotkeys with the user's own stable bindings, same toggles as the icons | PORTED | `crates/osu-app/src/menu_screen.rs:2251` (`mod_of` on `keys::active()`) |
| Mod select: every mod but Score V2 can be picked (No Fail, Sudden Death, Flashlight, Relax, Autopilot and Spun Out since 2026-12-15, with lazer's exclusions) | PORTED | `crates/osu-menu/src/options.rs` (`toggle_no_fail` ... `toggle_auto`, each citing lazer's `IncompatibleMods`), clicks in `menu.rs` `press_overlay`, hotkeys in `osu-app/src/play_keys.rs` `toggle_mod`; tests `stable_mod_toggles_follow_lazers_exclusions`, `mod_hotkeys_toggle_like_the_icons`. The icon grid's mean error against `04-mods.png` fell from 12.5 to 5.0 (the six were drawn greyed). The in-play mod icons now include SD, PF, FL, RX, AP, SO, NC, CN, MR, RD, TP. Shortcut: Score V2 stays greyed (not ported in either look); the multipliers of the new six follow the osu! wiki, not a capture |

## Options (Ctrl+O)

| Item | Status | Evidence |
|---|---|---|
| Options panel: section strip, dark panel, headings, check boxes, sliders, drop-downs, full-width buttons | PORTED | `crates/osu-app/src/options.rs:1` (the file header says it matches the user's own stable screenshots at 1920x1080, kept in `.assets/stable-options`); commit aaab18e says within about 3 px. Now measured by `stable_options_against_stable_captures` (`crates/osu-app/tests/it/stable_options.rs`, ours at scroll top against `options-02`, at AUDIO against `06`, at INPUT against `05`/`06`, same measurement code on both pictures; planted faults in `the_options_compare_catches_planted_faults`): panel right edge 1 px, strip edge 0, title, subtitle and search boxes 0-2 px, GENERAL heading right edge and height 0 (its left edge 5 px, stable's hinted advances spreading the word wider at the same size and ink count; gated at 6), first group heading 0-1 px, group line 1 px, filled check boxes 0-2 px in size and place across, check pitch 0 (52.5 px), slider track lefts 2-3 px, slider pitches 0, Master knob centre 0 and width 1, drop-down box height 1 px (ours 32, stable 33), blue button left, right and height 0. The button gradient was two flat bands (`shortcut:` in `options.rs`); the captures settle it (colour rises from 0.84 of the flat colour at the top edge to flat rgb8(14,132,165) about 16 px down, then flat), now drawn as 16 measured strips: sampled colour errors were 18-19 at +24/+34 px down the button, now 1-5. Rows stay PORTED: the gated measures cover the chrome and row geometry, not every row's words (ours are osu-rs's own subset in its own order) |
| Options panel: search line that sticks to the top when scrolled | PORTED | `crates/osu-app/src/options.rs:1` (same header); `stable_options_against_stable_captures`: stuck search box against `options-06` within 0-1 px across, 1 px at the top and 3 px at the bottom (gate 4); at scroll top against `options-02` within 0-1 px |
| Options: hit keys from the user's stable config (read-only) | PORTED | `crates/osu-app/src/keys.rs:14` (`stable_dir`), `keys.rs:45` (`key_lines`), `keys.rs:135` (`keyOsuLeft`), `crates/osu-app/src/lazer_settings.rs:41` (the key a press makes, as the Stable panel does) |
| Options: Presentation switch (Lazer or Stable) | PORTED | `crates/osu-app/src/settings.rs:116-122` (`Presentation`), `settings.rs:215`, `crates/osu-app/src/lazer_settings.rs:103` |

## Player loader

| Item | Status | Evidence |
|---|---|---|
| Loader: stable's loading screen before the play | PORTED | `crates/osu-app/src/stable_main.rs:346` (`StableLoader`), `stable_main.rs:388` (`draw_loader`: dimmed background, turning ring, map name); built under the stable look in `crates/osu-app/src/menu_screen.rs:810` (`build_loader`), its first frame asks for the load and it hands over once the play is loaded and it has shown at least 230 ms (`stable_main.rs` `LOADER_MIN_MS`), Esc leaves it (`menu_screen/stable_impl.rs` `flow_key`). Tests `the_loader_asks_once_and_waits_for_its_minimum`, `the_loader_minimum_is_the_measured_wipe_length`, `stable_loader_asks_for_the_load_then_hands_over`, and the loader render in `stable_main_menu_matches_the_capture_layout`. Measured from the walkthrough (`docs/research/stable-menu-timings.md`): a play start with the map ready shows no loader at all — the song-select panels wipe off in about 230 ms straight into the gameplay background — so the minimum now matches that wipe; what stable draws while a map is still loading is still unmeasured, and the drawn look remains from memory. Update 2026-12-11 (`docs/research/stable-transitions.md`): a play pick from song select now wipes the panels off to the right over the measured 230 ms (`geo.rs` `wipe_out_offset`, `Menu::begin_wipe_out`, clocked in the loader's first frames in `menu_screen.rs`) instead of showing the loader screen for that span; the loader screen above appears only if the load outlasts the wipe, and the handover stays at the outcomes' 230 ms minimum measured wipe length |

## Gameplay: playfield and skin

| Item | Status | Evidence |
|---|---|---|
| Hit circle: stable skin (circle, overlay, number) | PORTED | `crates/osu-app/src/legacy/load.rs:360` (`circle_set`), `legacy/draw.rs:314` (`hit_look`), `legacy/skin_tests.rs:86` (tint and overlay order). Lazer's classic-skin compare is PROVEN (`PORT-CHECKLIST.md`, "Hit circle: legacy skin"), not stable |
| Slider: body, follow circle and ticks from the skin | PORTED | `legacy/draw.rs:407` (`follow_state`), `legacy/load.rs:420` (follow pieces). Lazer's classic-skin compare PROVEN (`PORT-CHECKLIST.md`, "Slider: legacy body") |
| Spinner: stable spinner, bar and blink | PORTED | `legacy/draw.rs:473` (`SpinnerArgs`), `legacy/load.rs:452`. Lazer's classic compare PROVEN (`PORT-CHECKLIST.md`, "Spinner: legacy blinking bar") |
| Judgement animations (the 300, 100, 50 and miss pictures) | PORTED | `legacy/draw.rs:356` (`old_look`); commit b791ab4 (they play like stable's) |
| Kiai flash on the objects | PORTED | lazer's classic compare PROVEN (`PORT-CHECKLIST.md`, "Kiai flash (legacy)"); no stable capture |
| Cursor: stable cursor image, trail and expand on click | PORTED | `legacy/overlay.rs:33` (`CursorExpand`), `legacy/load.rs:482-502` (cursor pieces) |
| Key counter overlay (the four keys) | PORTED | `legacy/overlay.rs:82` (`KeyOverlay`), `legacy/overlay.rs:175` (`key_layout`); `legacy/load.rs:611` (the key counter pictures) |
| Skin fallback: the built-in skin when no skin is picked | PORTED | `legacy/load.rs:153` (`BuiltinHud`), `legacy/load.rs:172` (`builtin_hud`) |
| Beatmap skin (the map's own skin.ini and combo font) | PORTED | `legacy/beatmap.rs:71` (`for_play`); commit b3ac11a |
| Skin folder from the user's stable Skins folder | PORTED | `legacy/load.rs:25` (`classic_dir`) |
| Skin sounds: hit sounds found by the skin's names, in lazer's order | PORTED | commit 299c1e3 (sample lookup falls through lazer's names) |
| Intro and break picture dim (the picture shows lightly dimmed, then fades to the user's dim) | PARTIAL | `crates/osu-app/src/break_dim.rs` (`intro_level`) fits 100% dim. On 2026-12-14, the Wave Island picture behind the target in 29 measured 20% brightness (mean absolute channel error 0.41 against centred BG.jpg). 24/26 measure a further 80% pause dim. Neither recording shows intro or break, Wave Island [Easy] has no break periods, and the 50% setting is still untested. |

## Gameplay: HUD

| Item | Status | Evidence |
|---|---|---|
| HUD: score counter, eight digits | PORTED | `crates/osu-app/src/legacy/hud.rs:165` (`score_counter`), test `the_legacy_score_has_eight_digits` (`hud.rs:436`) |
| HUD: accuracy counter | PORTED | `legacy/hud.rs:180` (`accuracy_counter`) |
| HUD: combo counter at the bottom left | PORTED | `legacy/hud.rs:212` (`combo_counter`) |
| HUD: health bar | PORTED | `legacy/hud.rs:266` (`health_display`) |
| HUD: song progress pie | PORTED | `legacy/hud.rs:193` (`song_progress`) |
| HUD: hit error meter (the bar at the bottom) | PORTED | `legacy/hud.rs:314` (`hit_error_meter`); test `the_bar_matches_the_recording_at_1080p` (`hud.rs:408`) checks the bar's pixels against numbers from a 1080p recording. The recording is not in the repo |
| HUD: layout scales with the window (1920x1080 design) | PORTED | `legacy/hud.rs:83` (`hud_scale`) |
| HUD: Tab shows the map's saved scores while playing (on by default, as stable) | PORTED | `crates/osu-app/src/app.rs:213` |

## Pause and fail

| Item | Status | Evidence |
|---|---|---|
| Esc opens the pause menu (Continue, Retry, Back) | PORTED | `crates/osu-app/src/app.rs:1546` (`stable: opens the pause menu`), `app.rs:1675` (`open_pause`) |
| Pause menu layout: chamfered buttons, 1080p design scaled and centred | PORTED | `crates/osu-app/src/screens.rs:1-3` (header), `screens.rs:85` (`button_rect`), `screens.rs:142` (`draw_pause`). Measured against `09-pause.png` by `stable_screens_against_stable_captures` (`crates/osu-app/tests/it/stable_screens.rs`): button colour edges within 1 px (stable x 695-1224, tops 254/501/749), button text within 2 px, gradient strips mean 4.2-4.7; bottom blue line was (32,92,176) at rows 980-985, now stable's (0,78,155) at 979-985 (colour error 22.3, now 0). The skin's `pause-continue` / `pause-retry` / `pause-back` pictures are drawn when the skin provides them (2026-12-11): at stable's 1080/768 scale centred on the button (the capture's green ink x 695-1223, y 254-376 is the default skin's picture at that scale, ghost words included), growing 1.1x on hover; a skin without them keeps the drawn chamfered bars above as the fallback. Fading in, the dim and buttons come up together (`FAIL_SCREEN_FADE_MS` 300 ms measured on the fail recordings; the pause uses 450 ms, a LEAD because 25 and 28 start paused) |
| Resume: what stable does before the play continues | PARTIAL | `app/keys_overlays.rs` (`begin_resume`), `app/sensitivity.rs` and `screens.rs` (`draw_resume`). 25 and 28 show no countdown. The panel lasts 2.77 and 5.13 s until the pointer reaches (720,650) and (650,530). An off-target press stays paused in `stable_continue_waits_for_a_fresh_press_at_the_paused_cursor`. `december_stable_screens` compares 26 and 29, instruction rectangle mean error 1.26 and 2.15. The click radius uses the 47 px visible rim. The exact boundary, pulse, break behaviour and whole frozen scene remain unverified. |
| Fail screen: text and buttons | PORTED | `screens.rs:142` (`draw_pause`, with its `fail_text` argument). Against `13-fail-screen.png` (whose Back button is hovered: outer 669-1250 x 741-878, ours within 2 px; the hovered button grows 1.1x with no brightening, ours now matching). Stable's two top-left lines are its replay hints ("Press F1 to view replay" / "Press F2 to save replay"); ours are the practice lines the app passes in ("Failed at ... s" / "Press R to retry"), measured by place only (line tops within 1-4 px, left edges exact), words differ on purpose |
| Fail: the playfield greys and the music slows | PARTIAL | `app/stable_fail.rs` and `playfield.rs`. The 2026-12-14 recordings supersede the old 1000 ms estimate. Bar empty at 6.967 / 8.233 s, Retry visible at 10.467 / 11.033 s, settled by 10.767 / 11.367 s. Use 3000 ms to fall, fade, grey and slow down, then the measured 300 ms menu fade. The fourth slider head falls faster than its reverse arrow and the bodies rotate. Suppress the practice HUD’s extra 55% black FAILED overlay during the sweep. `december_stable_screens` renders the Wave Island fall and checks retry restores the mesh. See `docs/research/stable-fail-resume-timings.md` for fits and uncertainty. The music curve, per-part trajectories and grey endpoint remain estimates. No audio stream or full-frame motion match. |
| Quick retry: the held key fades to black | PORTED | `crates/osu-app/src/app.rs:178` (stable's `keyQuickRetry`) |

## Results

| Item | Status | Evidence |
|---|---|---|
| Results layout at the 1080p design, scaled and centred | PORTED | `crates/osu-app/src/screens.rs:288` (`draw_results`), `screens.rs:297` (`draw_results_default`). Against `13-results.png` (an Auto play of Wave Island [Easy]) by `stable_screens_against_stable_captures`, both paths: score box and blue panel edges within 3 px (the skin panel picture is exact); drawn gradients fixed (beige solid (227,204,164) to the measured fall to (178,159,125), mean sample error 44.5 to 7.0; blue foot (55,110,187) to (38,91,164), mean 0.83); header lines, Ranking word, rank letter, Perfect, Auto icon, Watch Replay and back all gated within 2-12 px (see the compare section below). The backdrop picture's placement differs from stable's in the corners (ours covers centred), which the gated regions avoid. The fade-in from black is `FADE_IN_MS` 450 ms: the recorded entrance's whole-frame brightness fits a 445 ms linear ramp (residuals within 0.01), where the code had 400 ms from an older recording (both fits and the 180 ms fade-out check in `docs/research/stable-fail-resume-timings.md`) |
| Results with a skin ranking panel: the skin's pictures and digits | PORTED | `screens.rs:607` (`draw_results_skin`); commit 040fc64. Against `13-results.png` with the default skin loaded: score digits now centred as stable centres them (left edge was +46 px, now exact; cell 1.97 to 2.03 for the default digits' width), counts and combo now carry their `x` (it was missing entirely: right edges were 51-53 px short, now within 1), grade at 1.08x SKIN_K (was 36x38 px small, now within 4), Ranking picture's right edge at 1877 (was flush at 1910). Not gated: custom label art outside the default skin. The default Combo and Accuracy label boxes now agree within 1 px |
| Rank letter from accuracy and misses | PORTED | `screens.rs:172` (`rank_of`), `screens.rs:197` (`rank_colour`) |
| Geki and katu counts | PORTED | `screens.rs:433` (`geki_katu`) |
| "Played by" line and date | PORTED | `screens.rs:213` (the header line) |
| Retry, Back and Watch replay buttons (no Retry on a watched replay) | PORTED | `screens.rs:223` (watched replay), `screens.rs:254` (`back_rect`), `screens.rs:551` (`retry_rect`). The drawn default path now draws `pause-retry`/`pause-replay` flush right like the skin path (it drew neither: the capture's Watch Replay button and text were absent, now within 2 px); the back button's white circle moved to its measured centre (ink left edge was +9 px, now exact). `result_button_at` uses the default 530 × 123 face for both paths and retains the inset `retry_rect` for full-width custom art. A watched replay hides Retry. Watch Replay plays the recorded attempt in memory or rewinds the existing replay. `stable_watch_result_replays_the_finished_attempt_without_scoring_again` checks that neither watch saves a score |
| Outlined digits of the results | PORTED | `screens.rs:257` (the digits with a dark shadow). In the drawn default path the score digits were Aller Bold at 130 (531 px of ink against stable's 469 for the score-font glyphs); now 104, ink within 2 px left, 11 px top/bottom |

## Stable rules and system

| Item | Status | Evidence |
|---|---|---|
| Stable rules: the Classic mod is added to a play and the Classic score shows | PORTED | `crates/osu-app/src/game.rs:157-163` (`add_stable_rules`), `crates/osu-app/src/settings.rs:220` (`stable_rules`) |
| Alt+Enter toggles windowed and fullscreen, as stable | PORTED | `crates/osu-app/src/game.rs:585` |
| Notices: stable's one-line notice in place of the lazer toast | PORTED | `crates/osu-app/src/game.rs:1332`, `game.rs:1347` |
| Controls: Esc and key bindings as stable (Controls=Stable) | PORTED | `crates/osu-app/src/settings.rs:132` (`Controls::Stable`), `crates/osu-app/src/app.rs:1536` (the keys stable binds) |

## Out of scope (stable has it, we do not)

| Item | Status | Evidence |
|---|---|---|
| Multiplayer, chat, user panel, login, osu!direct, server leaderboards, news and server notices | OUT | online, `AGENTS.md` |
| Editor (the Edit button) | OUT | editor, `AGENTS.md` |
| Skin editor, storyboards, video, other modes | OUT | `AGENTS.md` |

## Suggested first batch

Four rows that show the most for the least work. Each one needs the owner's stable capture or check, and the code already exists:

1. **Song list at 1080p and 720p** has 1080p comparisons against the real captures below. A 720p capture is still needed. The files in `proof/stable-1to1/` are osu-rs renders.
2. **Results at 1080p:** done against `13-results.png` (see the compare section below); `screens.rs:288` (`draw_results`) and the rank letter placement at `screens.rs:172`.
3. **Pause and fail at 1080p:** done against `09-pause.png` and `13-fail-screen.png` (see below); `screens.rs:85` (`button_rect`) and the fail text in `screens.rs:142`. The fail look (grey run-down, then the 300 ms dim and button fade-in) is measured from the recordings since 2026-12-11; the resume row remains a LEAD (no pause or resume in the recordings).
4. **HUD at 1080p:** one stable capture of a play with a fixed skin and map, compared with the HUD placement in `legacy/hud.rs:165-314`.

Blocked on the owner: item 4 still needs a stable capture the owner takes (or lets us take while away from the PC). The two MISSING rows about the countdown and the fail look need the owner's word on stable.

Not in this file: practice tools, the lazer look and the rules golden files.

## Song select compare against real stable (2026-12-08)

`crates/osu-app/tests/it/stable_song_select.rs` renders our stable song select from the owner's stable Songs folder (read only) in the state of each capture in `.assets/stable-ref` (01, 02-b, 03-newbeginnings, 04-mods) and measures ours and stable's pictures with one set of rules: list panel runs, body left edges, text and star lines, regions' mean difference. It skips with a message when the captures or the Songs folder are missing. `OSU_RS_COMPARE_OUT=<dir>` writes ours and a difference picture. `the_compare_catches_planted_faults` plants faults in stable's own picture (text 4 px low, back button 6 px right, undimmed picture) and requires the gates to fail; planting the old panel scale and an undimmed picture in the code made the real compare fail (brightness bias 38 against 8, panel height 4 against 3).

Fixed (ours before, after, measured against the captures): header title now `Source (Artist) - Title [Version]` (right edge -87 px, now +6); Length counted from 0 to the last object (02:12, now 02:56 as stable); panel picture at the base scale (panel 116 rows, now 120 as stable); map picture dimmed (mean brightness error +38, now within 8); collapsed sets' thumbnails washed to 0.18 (fit 0.13-0.23); back arrow 10 px left.

Not fixed, measured: Star Rating numbers (lazer's 1.69, 5.21; stable 1.77, 5.30); "Local Ranking" and the Practice row stand where stable has "Global Ranking" and "Guest" (on purpose); text is softer than stable's hinted font; mods overlay: icon grid and buttons within 1 px, the Special row's first icon starts 19 px late, the multiplier line is 56 px short; list rest line fixed 2026-12-10 (see the beatmap-set panel row: `FOCUS_Y` 505 to 511, panel tops in 02-b and 03 now within 0-3 px; shot 01's scroll still rests one pitch off, animation state unknown); stable's soft shadow in the panel gaps; taiko sets (Yuujou) are not shown.

## Song select follow-up against real stable (2026-12-14)

`stable_song_select_against_stable_captures` also renders the nine 1920×1080 states in `.assets/stable-ref/2026-12-14/`. These are mean absolute RGB errors in levels out of 255, before and after. Each comparison includes every pixel of the full frame. The feature column reports the same metric over the dropdown, button stack, search area or list. No mask or tolerance change. The test checks the number of sort labels, button bands and group lines against the captures. Rows stay PORTED because the pixels and text do not meet the proof rule.

| Capture | Full frame | Feature |
|---|---:|---:|
| 14 Group | 24.65 → 14.56 | 95.13 → 38.11 |
| 15 Sort | 33.64 → 15.73 | 60.19 → 13.05 |
| 16 Beatmap Options | 95.74 → 8.44 | 90.52 → 18.89 |
| 17 Search wave | 26.42 → 13.70 | 43.66 → 14.22 |
| 18 Artist | 38.82 → 11.41 | 84.56 → 7.60 |
| 19 Difficulty | 37.41 → 12.19 | 80.44 → 9.56 |
| 20 No Grouping | 30.53 → 14.16 | 61.00 → 14.99 |
| 21 Title | 20.79 → 13.53 | 33.21 → 12.83 |
| 31 Wave Island at rest | 21.41 → 13.89 | 34.44 → 13.33 |

Group omits Favourites, My Maps and Ranked Status. By Mode has only osu!standard. The library excludes all five taiko files in Thaehan’s Yuujou, so the T header reads 4 instead of 9. Difficulty buckets also use lazer ratings. Capture 31 supplies a local D for Wave Island Easy in memory. The six F3 slots are Manage Collections, Reset practice options, Clear search, Clear local scores (greyed out and inert: players cannot clear scores, user decision 2026-12-14), Mods and Cancel. Capture 16 now measures 8.44 full frame and 18.89 feature (was 5.42 and 9.35): the greyed Clear local scores slot keeps stable's six-button layout; the rest is its grey where stable shows purple. Map deletion, marking a map played and the editor are unavailable. The collection picker supports creating a collection and changing difficulty membership. The collection picker has no reference capture.

Closed rows are 108 px apart. The expanded rows use a 130.4 px pitch. The settled selection rests around y435. The older list means for 01, 02-b and 03 changed from 65.4, 15.9 and 11.2 to 55.5, 11.8 and 11.2. The selected panel in hovered 03 spans y456–574 in both images. Capture 01 remains about one row off. Further comparisons need 1280×720 and 1920×1200 captures, a Hard Rock/Hidden play start and the Auto overlay.

## Pause, fail and results compare against real stable (2026-12-10)

`crates/osu-app/tests/it/stable_screens.rs` renders our stable-look pause (no hover), fail (Back hovered, as in the capture) and results (both paths: the skin panel path with `.assets/stable-skin` loaded, and the drawn default path) offscreen at 1920x1080 in the captures' state (the results play: Wave Island [Easy], Auto, 120x 300, 33 geki, 261 combo, S, Perfect) and measures ours and stable's pictures with one set of rules: button and panel edges on fixed rows and columns, text ink lines and boxes, gradient samples. It skips with `SKIPPED:` when the captures, the default skin copy or a GPU are missing. `OSU_RS_COMPARE_OUT=<dir>` writes ours and a difference picture. `the_screen_compare_catches_planted_faults` plants faults in stable's own pictures (Continue 6 px low, blue panel 8 px right, Perfect painted out) and requires the gates to fail.

Fixed (ours before, after): bottom blue line (32,92,176) rows 980-985, now (0,78,155) rows 979-985 (colour error 22.3, now 0); hovered button no longer brightened (fail Back gradient strip mean 16.4-15.8, now within 15; it grows 1.1x as drawn); header lines spaced to stable's (title centre 24 to 21, creator/played 31 to 29/31: the three lines no longer merge into two); Ranking word right edge 1910 flush, now 1877 as measured (ink within 2 px; default path's title now the same size and centre (1615, 87), was height 128 at (1620, 66)); drawn score box gradient added (solid beige, mean sample error 44.5, now 7.0) and blue panel foot darkened ((55,110,187) to (38,91,164)); drawn hit icons at 0.7 px per picture pixel (were height 100: glyphs up to 172 px wide against stable's ~60); drawn counts 104 to 88 and score digits 130 to 104 (Aller against stable's score glyphs); Perfect drawn width 520 at (570, 965), now the picture at 1080/768 centred (585, 964) (was 56-85 px short); grade 560 at (1650, 430), now 1.52 px per picture pixel at (1650, 451) (ink within 13 px, mostly 0-2); default path draws Retry/Watch Replay (was neither); back circle centre x 30 to 21 (ink left was +9 px); skin counts and combo gain their trailing `x` (right edges were 51-53 px short, now within 1); skin score digits centred on 492.5 with cell 2.03 (left edge was +46 px, width 455 against 469; now within 2); skin grade 1.08x SKIN_K (was 36x38 px small, now within 4).

Not fixed, measured: (fixed 2026-12-11: the pause buttons now draw the skin's `pause-*` pictures when the skin has them, ghost Japanese words included, with the drawn bars as fallback — checked by `the_fail_fade_in_and_the_skin_button_pictures`, which also gates the fail fade-in's halfway pixel and the skin's `pause-overlay` cover; the default skin has neither `pause-overlay` nor `fail-background`, so those two are wired but ungated against a capture); stable's fail top-left lines are replay hints, ours the practice lines (place matches, words differ on purpose); the default skin’s labels were aligned on 2026-12-14; the backdrop picture's corner placement differs (ours covers centred and, on the drawn path, at 0.6 brightness); `retry_rect` keeps the Aristia picture's box for that skin; counts' right edges in the drawn path differ by string (Aller digit widths against score glyphs, gated at 16 px).

## Pause, resume, fail and results follow-up (2026-12-14)

`december_stable_screens` in `crates/osu-app/tests/it/stable_screens.rs` compares all seven new 1920×1080 stills. Use `OSU_RS_STABLE_COMPARE_SONGS` for Wave Island [Easy] or the linked `.assets/stable-songs`. Both results layouts use a zero-input play of the map. The older Direct3D comparisons can also be exercised on Mac with `--run-ignored all --test it stable_screens`. Full-frame means are diagnostic. The test scene behind the menu lacks the gameplay HUD and frozen objects, and the results omit online ranking. No row moves to PROVEN.

- Pause and fail. The 24 Continue box is exactly x 668–1250, y 248–382. The 30 Retry box is within 1 px. In 22, Retry and Back are 66% bright while Continue is already bright. The earlier full-strength button strips differed by 39.60 and 38.72. Staggering the entry brings the strip errors to 0.38 and 3.24, with colour edges within 3 px. No pointer over a button in 27 means no hover. Keep the failure time and R retry hint for practice.
- Resume. The stable path previously skipped the prompt. It now uses the skin's `unpause` picture or the same two-line wording on a drawn panel. 26 and 29 agree to 1 px on the right border and the text ink matches. The exact click radius and pulse still need a boundary recording.
- NoFail results. 23 shows a D and 120 misses. The D edges were off by up to 22 px, now within 2 px. Combo and Accuracy labels were 25 px low in the skin path and now agree within 1 px. Retry and Watch Replay are both present. The drawn graph previously showed full green health because there were no hit errors. The skin graph's red line started 9 px late and ended 7 px high. The shared health graph now draws the red descent from (371,947) to about (384,1060), reaching rows 1058–1061 on both paths. At x 375 and 380 the red column edges agree within 1 px. The first segment is fitted to one all-miss play. Other drain rates still need captures.
- SS results (2026-12-15). The 13-results compare drew our play as an S while the capture shows stable's SS (100 % accuracy; `rank_of` gives X), and an 8 % scale on every grade but D made the wrong letter fit. With the right letter that scale put our SS 19–23 px past stable's edges; every grade is now drawn at the skin's scale, and the SS letter is within 1 px (skin path) and 2 px (drawn path) of the capture.

## Other skins against real stable (2026-12-15)

Captures: `.assets/stable-ref/2026-12-15/<skin>/` (1-song-select, 2-mods, 3-play, 4-pause, 5-fail, 6-results; default skin also `multiplier-*.png`), taken on the owner's PC by an agent driving stable, with stable's default skin and four of the owner's skins (`.assets/stable-skins/`: Aristia(Edit)+trail with its own ranking panel, PLASMA VISION high resolution, Cinia low resolution, azer8dawn animated). Tests: `stable_song_select_with_each_skin` and `stable_screens_with_each_skin` render ours with each skin in the same state and print whole-frame and feature means (no gates yet).

| Skin | Pause (feature) | Fail (feature) | Results (frame) | Mods (feature) | Song list (feature) |
|---|---:|---:|---:|---:|---:|
| default | 5.06 | 0.93 | 13.93 | 11.39 | 13.59 |
| Aristia(Edit)+trail | 0.21 | 0.01 | 15.49 | 31.72 | 43.41 |
| PLASMA VISION | 3.64 | 1.07 | 16.42 | 26.02 | 41.57 |
| Cinia | 2.02 | 0.80 | 5.21 | 12.73 | 59.38 |
| azer8dawn | 1.54 | 0.40 | 15.70 | 33.70 | 66.31 |

Fixed: the tests' skin switch kept the first skin's art for the whole process (`set_skin_choice_for_tests` now drops the cached art, `install_menu_pictures` re-installs per skin choice); the results hit counts, combo and accuracy now overlap by the skin's `ScoreOverlap` (azer8dawn 13 px a digit too wide, PLASMA VISION 8; every digit start now within 3 px on all five skins); stable's mod select shows 1.00x with Auto (we showed 0.00x; `05-mods-auto.png`). The seven multiplier captures match `score_multiplier` (test `score_multiplier_text_matches_stable_captures`).

Song select and mod select draw the skin's `menu-button-background`, `selection-*` (and `-over`), `menu-back` (animated), `button-left/middle/right`, `songselect-bottom`, `selection-tab`, `mode-osu-small`, `ranking-*-small` and `SongSelectActiveText`/`InactiveText` (e458eeaf): song list feature means now 12.5–14.2 for every skin (default 13.1), mods 8.6–13.8. Open: Aristia's animated back button shows another frame than the capture (menu-open time); the play frame is compared per skin by `stable_play_with_each_skin` (pinned at combo 15, t=5860; frame means Aristia 4.65, Cinia 3.64, PLASMA 8.43, azer8dawn 4.54, default 7.10; each skin's capture was taken up to 0.5 s apart, so playfield numbers are diagnostic). Combo counter and the results score row follow lazer's legacy rules (e7ab4c49). The score digits differ from stable's by design: stable shows its V1 score, the Stable HUD lazer's classic score.
