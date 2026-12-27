# Lazer port: what "one-to-one" means

The first public target is [Pure](LAZER-FIRST-RELEASE.md), an offline osu!standard client. Practice
keeps the extended tools. The [current gameplay checks](GAMEPLAY-FIDELITY.md) take priority over new
features and peak FPS work. The older decisions below describe the shared project and its history.

Decided by the user on 2026-12-04: osu-rs becomes a literal one-to-one port of osu!lazer for osu!standard (gameplay visuals and behaviour and all UI), as a practice client with no online and no multiplayer, and much faster than lazer. Order and checks follow an outside plan audit (GPT-6.2 Astra, 2026-12-04).

## Scope

**In: the offline solo route and everything on it.**
- Main menu (lazer's `ButtonSystem`: play → solo, settings, exit), song select (lazer's current `SoloSongSelect`, carousel, details, search, sort and group), mod select overlay (osu!standard mods with lazer's settings), player loader, player (playfield, HUD, skip, breaks, fail, pause, retry), results, and the settings overlay (sections that apply offline).
- Gameplay with lazer's default skins (Argon, Triangles) and legacy skins as lazer's legacy transformers draw them.
- Lazer's key bindings, UI sounds, hover and click feedback, hold-to-quit, keyboard navigation.

**Out:** online and multiplayer of every kind (login, rankings, chat, spectating, playlists, news, wiki), editor, skin editor, storyboards, video, other rulesets, the first-run setup wizard, and lazer's Fun mods (user decision 2026-12-07: osu-rs is a practice client).

**Kept on purpose: the beatmap listing downloads maps from a public mirror** (`crates/osu-mirror`, `osu-lazer/src/beatmap_listing.rs`, `osu-app/src/listing_net.rs`). It needs no login and sends nothing about the player; it is a practice convenience for getting maps (user decision 2026-12-07). A skin listing joins it on the same terms: `.osk` files open in osu-rs from the browser, and an in-game listing comes only from a skin site that allows it (user decision 2026-12-07). The in-game skin browser is that listing: settings > Skin > "Browse skins" (an osu-rs extra, on by default, only opens when clicked; "Browse skins inside the game" off sends it to the system browser) shows `skins.osuck.net` in a WebView2 window of its own (`osu-app/src/skin_browser`, Windows only): a normal top-level window owned by the game window, about 1280x800 on the game's monitor, while the game keeps running. Pages stay on https and the skin site. Downloads go to `%LOCALAPPDATA%\osu-rs\downloads`; when the browser reports a download complete, the game imports that `.osk`/`.osz` through the same queue and code as a dropped file; imported downloads stay in that folder (the game never deletes them on its own; settings > Skin > "Clear downloaded skins" deletes the `.osk`/`.osz` files directly in it, only while the window is closed and no import runs). The window opens only over the main menu and song select and closes before a map loads. Its profile is `%LOCALAPPDATA%\osu-rs\webview`, never the settings folder; it exists only while open. In exclusive fullscreen the game switches to borderless while the window is open and switches back when it closes. No WebView2 runtime or another platform opens the system browser instead (open the downloaded `.osk` to import it). Everything else online stays out.

**Known, deliberate difference from lazer: mod select has no Fun column.** Its four other columns, the header, search, presets and footer are lazer's. Presets lose any Fun mod they hold when loaded (one with nothing left is dropped), nothing can switch a Fun mod on, and old files that name one still load. Lazer scores and replays that carry Fun mods are still read, shown on results and leaderboards as lazer shows them, and given pp as osu-pp computes it; only picking one is gone. The mod select tests keep their lazer goldens: `tests/it/mod_select*.rs` build lazer's own five-column overlay (`ModSelectSlice::new`) for the full compares, and `shipped_tree_differs_from_the_oracle_only_by_the_fun_column` compares the shipped overlay (`new_shipped`) with the same golden and allows only the Fun column's nodes to be missing.

**Known, deliberate difference from lazer: default frame limit and screen mode.** New installs start at a 1000 fps limit (lazer: 2x the refresh rate, `FrameworkConfigManager.cs:42`) and in Fullscreen (lazer: Windowed, line 43), for the lowest input-to-screen time (user decision 2026-12-07). Existing settings files keep their values.

**Known, deliberate difference from lazer: slowed music stays on the clock.** Lazer's BASS_FX tempo stream plays music at a changed rate slightly off its own gameplay clock (measured with the audio compare: about 29.5 × rate − 25 ms in map time, so about 4 ms early at 0.75x and 10 ms early at 0.5x). osu-rs keeps the music on the clock at every rate (user decision 2026-12-07); revisit only if a real-device measurement shows lazer's players hear that shift.

**Known, deliberate difference from lazer: options open during play.** Lazer disables overlays while the player is playing (`Player.cs` sets `OverlayActivation.Disabled` while `LocalUserPlayingState.Playing`). osu-rs lets the player open options mid-play as a practice extra: opening them pauses play first, through the same pause the pause key uses (user decision 2026-12-07).

**Known, deliberate difference from lazer: the intro flash is dimmed.** Lazer's Triangles intro ends with `GameWideFlash`, a white additive box that fades out from alpha 1 over 1000 ms (`Easing.Out`). By default osu-rs starts the same box at alpha 0.25 and fades it over the same time with the same easing (user request 2026-12-07, eye comfort). The setting "Intro flash (osu-rs extra)" (`intro_flash`) has three choices: "Full (lazer)" restores lazer's flash exactly, "Dimmed" (default), and "Off" adds no box. The intro oracle tests build the intro without the flash, so they are not affected; `main_menu::intro::flash_tests` check the start alpha of each choice.

**Ours, kept on top (practice tools, not in lazer):** speed keys, seek, section loop, offset keys, difficulty overrides, stats overlay, diagnostics. These must not change any lazer behaviour while unused, and they live in our own overlays.

## Three separate choices

| Choice | Values | Default |
|---|---|---|
| Presentation (screens, HUD, transitions) | Lazer, Stable | Lazer |
| Skin (playfield and HUD art) | any lazer or legacy skin | the user's lazer skin |
| Controls (Esc, retry, key bindings) | Lazer, Stable | Lazer |

With Stable, the play also uses stable's rules as lazer models them: the Classic mod (lazer's default settings) is added to the play's mods and the score shows in Classic mode. The "Stable rules" setting (default on, next to Presentation in both settings panels) turns this off.

What was copied from stable so far moves behind Stable: the intro background curve, the results layout and timing, the legacy HUD positions, Esc in song select, and the stable key bindings.

## Checks (a fixture passes only when all three agree with lazer)

Each fixture is a script: start state, timed inputs, fixed time steps, capture points. Lazer runs it in `tools/lazer-oracle`; our app runs the same script headlessly.

1. **Layout and state.** At each capture point the oracle dumps elements with stable names (for example `object 3 / repeat arrow 1`, `hud / score counter`): screen quad, alpha and colour as drawn, paint order, clip, text, texture (skin, fallback, name). Tolerance: geometry 0.5 px at 1920x1080, colour and alpha 1/255, text and order exact.
2. **Pixels.** The same capture points rendered for real by lazer and by us, compared by named region. Tolerance: mean difference 2/255 per region; larger differences only within 1 px of an edge.
3. **Events.** Input handling and sounds as an ordered trace: which action, which sample, volume, and time to the millisecond.

A check is trusted only after a deliberately planted error (a moved clip, a wrong glyph, a shifted fade) makes it fail. Two fresh oracle runs must give identical output before a golden file is kept. The oracle schema, the lazer packages and the lazer resource files (`osu-resources`, pinned by version and hash, kept out of git) are versioned together.

**Viewports:** 1920x1080 at 100 %, 1280x720, 2560x1440 at 125 % scale, and 1024x768 (4:3).

**Fixture content:** long and non-Latin titles, an empty search, an 82k-difficulty library, misses, slider breaks and repeats, a spinner, a break, fail and retry, seek back, a rate change, and the Hidden, Flashlight and Traceable mods.

## Speed limits

These are measured on a quiet PC with PresentMon and the diagnostics log, at 1080p and 280 Hz, in exclusive fullscreen. Lazer is measured the same way with its own setting.

| Measure | Limit | Lazer today |
|---|---|---|
| Gameplay frame work p99 | ≤ 0.5 ms | — |
| Frame interval p99, uncapped | ≤ 1.0 ms | 2.3 ms |
| Present to display | ≤ 0.5 ms | ~9 ms |
| Working set in play | ≤ 400 MB | 842 MB |
| Start to first menu frame | ≤ 0.8 s | ~2.5 s |
| Song pick to first gameplay frame | ≤ 100 ms | — |
| Song select scroll frame p99 (82k difficulties) | ≤ 2 ms | — |
| Search keystroke | ≤ 2 ms | — |
| CPU at a 1000 fps cap | ≤ 30 % of a core | 111 % uncapped |

**Done for speed:** every measure above is at least 2x to 3x better than lazer measured the same way: latency (input to photon, present to display, audio), memory (working set), start-up and load times, and frame time. A measure with no lazer number yet gets one in the next quiet-PC run.

A new effect such as blur, glow or the triangle backgrounds is kept only if the scene that uses it stays within these limits.

## Order

| Step | Done when |
|---|---|
| 1. This contract | Written, with scope, checks and limits (this file). |
| 2. Prove the oracle | Two clean runs give identical dumps and events, real lazer frames exist for the same points, and a planted error fails the check. |
| 3. One small slice | A pause button over an animated hit circle (text, clip, click, sound, resume) passes all three checks at two viewports and within the limits. The retained layout layer (below) is judged on this slice. |
| 4. Switch, gameplay and HUD | Lazer is the default and Stable still works. Argon, Triangles and one legacy skin pass object, HUD, mod, miss, seek and retry fixtures. The rule golden files still pass. |
| 5. Screens in route order | Song select → loader → play → results → retry or back, then pause and fail, settings, mods and the full song select, each passing navigation, focus, sound and look checks. |
| 6. Final acceptance | All fixtures pass, crate checks pass, and quiet-PC runs meet the speed limits. Anything not covered is listed by name. |

## Design

A small retained layer in Rust copies the part of osu-framework that lazer's UI code relies on: an element tree with anchors and origins, relative sizes, padding and margins, fades and other animations with easing, delays and loops, lifetimes, clipping, and flow and grid containers added when a ported screen first needs them. It writes the existing immediate-mode `Scene`. Hit-testing for clicks uses the same geometry. High-volume drawing (slider bodies, cursor trail, glyph runs) keeps its own fast paths. Lazer classes are then ported almost line by line, with `// lazer: <file> <Class.Method>` marks.
