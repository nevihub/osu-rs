# osu-update

**Owns.** Update checks and installation: version parsing/rules, GitHub releases JSON, `Http` trait
and the program's single `ureq` client/TLS setup (`ring_tls`, `make_agent`, `user_agent`), download
with SHA-256 verification, Inno Setup installer flow for installed copies, portable file swap, and
update state machine. Headless. Sources are under
[`crates/osu-update/src`](../../crates/osu-update/src).

**Dependencies.** May depend on `ureq`, `rustls`, `zip`, `sha2`, `serde_json`; no workspace crate.

**Invariants.**
- One TLS setup for the whole program: rustls with the `ring` provider and bundled Mozilla roots,
  avoiding aws-lc and the OS certificate store. `ureq` lives only in this crate; `osu-mirror` and
  other callers must build clients through `osu_update::make_agent`.
- `User-Agent` is `osu-rs/<version>` (or `osu-rs/dev`), carrying nothing about the user.
- Downloads are verified (SHA-256) before install/swap; failures/cancellation leave no partial final
  artifact. Version tags follow `YYYY.MDD.N[-beta]` rules; `ReleaseStream` selects stable/beta.
- Network calls sit behind traits (`Http`) so tests never touch the network. Never add an insecure
  TLS fallback or loosen certificate checks.
- Headless: UI is `osu_lazer::notification`; glue is `osu_app::updater`. Apply an update only after
  the game exits.

**Upstream files.** `reference/upstream/osu/osu.Game/Updater/UpdateManager.cs`
(`CheckForUpdateAsync`, cancelling an older check), `osu.Desktop/Updater/VelopackUpdateManager.cs`
(`PerformUpdateCheck`, `restartToApplyUpdate`, `WaitExitThenApplyUpdates`),
`osu.Game/OsuGameBase.cs` (`Version`), and `ReleaseStream`. Release packaging is governed by
[RELEASING.md](../RELEASING.md) and user approval; macOS releases are ad-hoc signed (DECISIONS).

**Tests.** `tests/it` (`updater.rs`, `install.rs`, `macos.rs` under `cfg(target_os = "macos")`),
plus inline unit tests using fake HTTP/version fixtures and temp dirs; no network access.

**Pitfalls.**
- Do not add `ureq`/TLS setup to another crate or let callers bypass `make_agent`/`user_agent`.
- Verify checksums/sizes before touching installed binaries; keep portable swap atomic and cleanup
  partial files.
- Keep tests offline; never hit GitHub/NuGet in unit tests.
- Do not bundle lazer resources or publish releases from here; follow RELEASING.md and DECISIONS.
