# osu-mirror

**Owns.** Beatmap-listing mirror client: search JSON parsing and paging, cover fetching, direct
`.osz` download (no video), status filters, URL encoding, file stems, progress/cancellation, and the
"downloads on" privacy switch. Headless; no osu! login or official API. Sources are under
[`crates/osu-mirror/src`](../../crates/osu-mirror/src).

**Dependencies.** May depend on `osu-update`, `ureq`, `serde_json`; the manifest also uses `serde`
and `thiserror`. Uses `osu_update::make_agent`/`user_agent` for the one shared TLS setup.

**Invariants.**
- No osu! login or official API: default mirror is catboy.best; the base URL is a setting so another
  mirror with the same routes can replace it. Only search words, paging numbers and the `osu-rs`
  User-Agent leave the machine.
- While `Mirror`'s `enabled` flag is off, **every** call returns `Disabled` before touching `Http`.
- Search has no server-side sort/genre/language (mirror ignores them), page size 30; status numbers
  follow osu!web (`-2/0/1/3/4`) and `Any` omits status.
- Download uses `/d/<id>n` (without video), writes `<stem>.osz.part`, renames to `<stem>.osz` only
  when complete, deletes the part on error/cancellation, and enforces the size/announced-length cap.
- Cover URLs must pass `cover_url_allowed`; requests stay on https/https base as accepted by
  `check_base`. Failures map to typed `MirrorError`s.
- Network is behind `Http`; tests use fixed answers and never open sockets.

**Upstream files.** No lazer mirror client exists (online is out of scope); lazer's listing look is
ported in `osu-lazer/src/beatmap_listing.rs` and wired in `osu-app/src/listing_net.rs`. Status/filter
labels and text handling reference `osu.Game/Overlays/BeatmapListing/*` (`SearchCategory`,
`RomanisableString`) and `osu.Game/Beatmaps/BeatmapOnlineStatus.cs`.

**Tests.** Inline `src/lib.rs` tests with a fake `Http`: URL building/encoding, enabled gate, search
parsing/count hint, cover address allow-list, download part/rename/limits/cancel, file stems. No
integration test binary and no real network.

**Pitfalls.**
- Do not add osu! API/login endpoints or send player data; keep the gate before any HTTP call.
- Do not switch the download route to `/d/<id>` (includes video) or skip part-file cleanup.
- Keep TLS/agent construction in `osu-update`; do not create a second `ureq` setup here.
- Mirror has no server-side sort/filter; do not build UI options claiming it does.
