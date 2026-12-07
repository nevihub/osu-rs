# Launch audit (before going public)

Run this before the repo goes public. Goal: hear every criticism before Reddit does, and have a real answer for each one: a fix, a measurement or a clear sentence. Written 2026-12-05; nothing here is done yet.

## How we frame it

- **What it is:** an unofficial osu!standard **practice client**: offline, no multiplayer, no score submission. You keep playing ranked in osu! (stable or lazer); you practise in osu-rs.
- **Why it exists:** steadier frames, low input and audio latency, runs well on low-spec PCs, plus practice tools: speed, section loop, instant restart, difficulty overrides and offsets.
- **What it is not:** a replacement for lazer, a fork that competes with it, or a way around osu!'s servers.
- **Audio latency is the headline.** It matters most in a rhythm game, but only once it is measured fairly against lazer and stable.

## The audit

1. **Simulated reviews.** Fresh agents from different model makers each play one reader and read the repo, README and release as that reader would: an osu! developer (ppy), an r/osugame regular, a top osu!standard player, a Rust and Hacker News developer, and a sceptic hunting for flaws in the benchmarks. Each lists its top criticisms. We verify each one and answer it below.
2. **Real beta testers.** 5 to 10 players of different skill levels and hardware (at least one low-spec laptop with integrated graphics, one tablet player and one keyboard player). Ask them: does it feel like lazer, is timing or input off, did anything break?
3. **Fix, measure or answer each point**, then do one final read of the public page.

## Expected criticisms and our answers

| Criticism | Who says it | Answer before launch |
|---|---|---|
| "AI wrote it, it's slop" | Reddit, developers | Say up front that it is AI-assisted and human-directed; hiding it is worse when someone finds the `Co-Authored-By` lines. Point to the proof: every rule and screen is checked against output from lazer's own code (the oracle), with hundreds of tests and clean clippy. Show it in a short "How it's verified" section. |
| "You're trying to take over or split lazer" | community, ppy | Practice tool only. It reads your lazer library when lazer is installed, and never writes to it. It credits ppy and follows the MIT licence. Offer findings (performance, bugs found by the oracle) back to lazer. |
| "osu! name, logo and assets" | ppy | Code is MIT (fine). Resources (art, sounds) are CC BY-NC: shareable for free with credit, but **the fonts Torus and Venera need a commercial licence to distribute** (their LICENCE files say so). Done: resources are extracted on first launch from the player's lazer install, or downloaded once from ppy's public NuGet package when lazer is missing; the release bundles no ppy files. Unofficial disclaimer, no ppy logo. Consider contacting ppy before launch. |
| "It's a cheat client" | community, ppy | No server connection and no score or replay submission. Don't export replays in a form that could pass as real osu! plays, or mark them clearly. Relax and Autopilot are practice mods only. |
| "The benchmarks are rigged" | sceptics, HN | Quiet-PC run with matched settings: both games in the same fullscreen mode and with the same frame cap. Publish the script and raw data so anyone can rerun it. Lead with dropped frames, the slowest 1 % and 0.1 % of frames, click-to-photon and audio latency, not FPS. |
| "Audio latency claim not proven" | players | Measure osu-rs, lazer and stable the same way, with a microphone or loopback recording of the real sound against the key press, in shared and exclusive mode. |
| "Low-spec claim not proven" | players | Test on a low-end laptop (integrated graphics, 4 cores) and publish those numbers too. |
| "Lazer rules don't match stable, so practice doesn't transfer" | stable players (most osu!standard players) | Be clear it uses lazer's rules and look today. Put the stable mode on the roadmap, or ship it before launch if possible. |
| "Feels different from lazer" (input, tablet, timing, hit windows) | top players | The oracle proves the rules; testers prove the feel. Fix every report before launch; one timing bug ends trust. |
| "Only works on your PC" | everyone | Must be fixed before launch: read the lazer library on first launch, with no developer tool needed. |
| "Windows only, osu!standard only, needs lazer" | Linux and other-mode players | Say so up front, along with what's planned. |
| "Unsigned exe, antivirus warnings" | everyone | Sign through SignPath Foundation once public (chosen 2026-12-06); until then a SmartScreen note plus checksums. Source is public and the build is reproducible. |
| "Will it keep up with lazer updates?" | developers | Lazer version is pinned (`reference/upstream.lock`); updating means re-running the oracle and fixing what it flags. Write this down. |
| "The code is a mess or impossible to contribute to" | developers | Add a CONTRIBUTING page, an architecture overview (crates and owners from AGENTS.md) and tidy commit history. |

## Gaps from the 2026-12-06 reviews (Claude Sonnet and GPT-6.2 Astra)

To do before claiming "1:1 and faster" in public, worst risk first:

1. Input to judge at several frame schedules: the same timed presses, releases and cursor samples through the real input path at different frame rates and with a delayed frame, compared with lazer's judgements, score and sound events.
2. A coverage record per release: which oracle checks ran on that commit (screen, skin, size, rule/tree/pixel), what each excluded, and that none was skipped.
3. Benchmarks: the three clients interleaved over 8 or more rounds on the same map, mode and cap (`run_bench.py` runs one client's rounds before the next); the chart drawn by a script from the accepted raw results; every speed limit in `LAZER-PORT.md` measured, cold and warm start apart.
4. Audio and click-to-photon from outside the PC (a key contact and a microphone or light sensor) for all three clients; until then the README's audio cell stays osu-rs only and says what it measures.
5. A test job on GitHub that regenerates lazer's answers from ppy's public package on a made-up map and runs the tests, so outsiders can reproduce a green run.
6. Beta testers each get a setup and a scenario (integrated graphics, 60 Hz and high refresh, tablet and mouse, shared and exclusive audio, a legacy skin) and play the same section in lazer and osu-rs at matched offsets.
7. Docs: contact ppy about the resource download and fonts; "What it is not" near the top of the README; CONTRIBUTING.md; SHA-256 of each asset in the release notes; whether replays can pass as real plays.

## Must be done before launch

- [x] The game reads the lazer library and extracts lazer's resources (including the Torus and Venera fonts, which may not be redistributed) from the player's install on first launch; the release bundles no ppy assets (done 2026-12-06: lazer is optional; without it the first launch downloads ppy's NuGet packages)
- [ ] Code signing through SignPath Foundation (free for open source; apply once public): CI release build, code signing policy page, attribution line in release notes
- [x] Old commits cleaned (screenshots, map data, logs, author email; done 2026-12-06, backup bundle on V:)
- [ ] Clean again: commits b3ac11a and a32b213 (2026-12-07) added copies of a real map's `.osu` under `crates/osu-app/tests/data/mapskin*/`; they now live in gitignored `reference/test-sets`, but the files remain in history
- [ ] Quiet-PC benchmarks with a published script: dropped frames, the slowest 1 % and 0.1 % of frames, click-to-photon, and audio latency against lazer and stable
- [ ] Low-spec laptop numbers
- [ ] README sections: "How it's verified", "AI-assisted", "What it is not", and a roadmap (stable mode)
- [ ] Beta testers' reports fixed
- [ ] Play-test checklist (`docs/PLAYTEST.md`) passed on the release build
- [ ] Simulated reviews run and every point answered
- [ ] Launch kit: website with `llms.txt`, comparison video, posts
