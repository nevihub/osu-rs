# Handoff — current state only

Updated 2026-12-03. Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Follow lazer's rules.
- Fable orchestrates. Helpers run on Sonnet 5.5. Gemini 4 Neon only for audits and a little speed-critical building.

## Phase 1 — four parts built side by side (in progress)
| Part | Folder | Worker | State |
|---|---|---|---|
| Game rules: map → lazer-exact objects | `crates/osu-core` | Sonnet | running |
| Answer tool: lazer's answers as JSON, lazer library list | `tools/lazer-oracle` | Sonnet | running |
| Drawing | `crates/osu-render` | Sonnet | running |
| Sound and clock | `crates/osu-audio` | Neon | running |

Each report is a claim until the orchestrator re-runs build, tests and clippy and looks at the proof images.

## Phase 2 — after phase 1 is checked
1. `crates/osu-app`: window loop, load a map from the lazer library list or an `.osz`, music + clock, objects drawn at the right time (watch mode). Proof: a PNG of a frame at a chosen time, looked at.
2. Judging in `osu-core`: clicks, timing, sliders, spinners, combo, accuracy. Checked against lazer's own auto-play frames first, then against the oracle `judge` command if its spike worked.
3. First practice tools: speed, instant restart, seek.
4. One Neon audit for speed and mistakes. Speed numbers re-measured on a quiet PC.

## Known open points
- Lazer keeps pitch when speed changes; phase 1 sound does not.
- MP3 start-gap offset between decoders is unmeasured.
- No skins yet; shapes are drawn by shader.
- Golden files are not hash-locked yet (VN-Ports style lock is a later step).

## Local setup that is not in git
- `.tools/dotnet` — .NET 10 SDK, project-local.
- `reference/upstream` — lazer, osu-framework, taiko-rs, rosu-map source.
- `reference/maps` — ten test maps copied from the user's lazer library.
- Build output: `V:/cargo-target/osu-rs` (per-crate folders while workers run side by side).
