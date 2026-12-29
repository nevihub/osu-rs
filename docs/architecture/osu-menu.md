# osu-menu

**Owns.** The stable-look song menu: search/filter query parsing, sort/group model, list drawing,
header/details, practice options, score rows, overlay, and wipe transitions. Builds a `Scene`; no
window and no sound. Sources are under [`crates/osu-menu/src`](../../crates/osu-menu/src).

**Dependencies.** May depend on `osu-render`, `osu-library`, `fontdue`, `memchr`, `image`.

**Invariants.**
- This is the stable-style list kept for `Presentation=Stable`; lazer's song select lives separately
  in `osu-lazer/src/song_select`. Do not merge the two.
- Builds `Scene` only: the app owns the window/sound/game, feeds `Event`s, calls `Menu::update`, gets
  a `Scene` from `Menu::build`, and reacts to returned `Action`s.
- Stable-only drawing code carries `// stable: <captures it matches>` under its module doc so
  `tools/check/bloat_budget.py` counts it in `stable_lines`, not `own_lines`.
- Shared query/sort/group rules follow lazer's filter parser/carousel where stable has no source;
  stable layout is matched to the owner's captures (`.assets/stable-ref`, local only).
- Known shortcuts (for example no Score V2, fixed heights where menus are hidden) stay marked.

**Upstream files.** Stable has no source to port: UI geometry is matched to `.assets/stable-ref`.
Rules that are shared with lazer come from
`reference/upstream/osu/osu.Game/Screens/Select/FilterQueryParser.cs`,
`BeatmapCarouselFilterMatching.cs`, `BeatmapCarouselFilterSorting.cs`,
`BeatmapCarouselFilterGrouping.cs`, `osu.Game/Graphics/OsuColour.cs`,
`osu.Game/Utils/ColourUtils.cs`, and mod definitions (`OsuModHidden`, `OsuModFlashlight`,
`ModNoFail`, `ModFailCondition`, Easy retries, etc.).

**Tests.** `tests/menu.rs` (fake libraries, events/actions), `tests/groups.rs`, `tests/search_scan.rs`,
and inline `src/ui_tests.rs` units. Most tests need no user data; screenshot/stable comparisons need
private `.assets`.

**Pitfalls.**
- Do not add window/sound/audio-engine code or lazer screen state here.
- Keep stable layout/look notes and `// stable:` markers on stable-only files.
- Query parsing/group sort keys are subtle (inclusive ranges, quoted terms, one open group at a
  time); keep tests hand-checked.
- Avoid duplicating lazer song select logic; put lazer-side behaviour in `osu-lazer`.
