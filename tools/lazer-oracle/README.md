# lazer-oracle

Runs osu!lazer's own code (NuGet `ppy.osu.Game` and `ppy.osu.Game.Rulesets.Osu`, pinned to 2026.1203.0) and writes its answers as JSON. Golden file format: `reference/golden/SCHEMA.md`.

## Build and run

```sh
cd tools/lazer-oracle
../../.tools/dotnet/dotnet.exe build -c Release -o bin
export DOTNET_ROOT=<repo>/.tools/dotnet
../../.tools/dotnet/dotnet.exe bin/lazer-oracle.dll <command> ...
```

`make-golden.ps1` rebuilds every file in `reference/golden` (objects for six mod sets, autoplay for NM, per map in `reference/maps`).

## Commands

- `objects <map.osu> [--mods HR+DT] -o <out.json>`: playable beatmap after conversion, mods, defaults, stacking.
- `autoplay <map.osu> [--mods ...] -o <out.json>`: frames of `OsuAutoGenerator`.
- `judge <map.osu> <frames.json> [--mods ...] -o <out.json>`: plays the frames (autoplay format, mods read from the file unless given) through lazer's real `ReplayPlayer` in a headless game host and writes every judgement. Not part of `make-golden.ps1`; not in SCHEMA.md yet. Shape: `{schema, lazer_version, map_md5, mods, final:{combo,max_combo,accuracy,total_score}, judgements:[{index, nested(null|head|tick|repeat|tail|spinner_tick), time, time_offset, result, max_result}]}`. Takes about 20 s per map. `ORACLE_DEBUG=1` prints progress and lazer log lines.
- `library-index [--data <lazer folder>] -o <out.json>`: osu!standard maps of the user's lazer library (`reference/library/index.json`).

Mods: NM, HR, EZ, DT, HT, HD, joined with `+`.

## library-index shape

```jsonc
{
  "schema": 1, "lazer_version": "...",
  "files_root": "C:\Users\...\osu\files",   // file with hash h is at files_root/h[0]/h[0..2]/h
  "set_count": 0, "difficulty_count": 0,
  "sets": [{
    "online_id": 123 /* or null */, "title": "", "artist": "", "creator": "",
    "files": { "<file name in set>": "<sha256>" },
    "difficulties": [{                      // osu!standard only
      "difficulty_name": "", "md5": "", "osu_sha256": "<sha256 of the .osu file>",
      "audio_file": "", "background_file": "",   // names, look them up in "files"; background may be ""
      "length_ms": 0.0, "bpm": 0.0, "star_rating": 0.0 /* or null when not stored */
    }]
  }]
}
```

Sets marked delete-pending in lazer are left out. `length_ms` and `bpm` are the values lazer stored (length can be 0 for old imports).

## Safety rule

`client.realm` is the user's real game data. The tool copies that one file to a temp folder and opens the copy in Realm's dynamic, read-only mode (no schema declared, no migration). It never opens the original and never opens anything writable. If the read-only open fails, the command stops with an error.
