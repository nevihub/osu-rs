//! Writes the objects of a map in the `objects` golden file format (reference/golden/SCHEMA.md).
//!
//! cargo run -p osu-core --example dump_objects -- <map.osu> [--mods HR+DT] [-o out.json]

use std::process::ExitCode;

use osu_core::golden::{md5_hex, objects_json};
use osu_core::{load_playable, Mods};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("dump_objects: {msg}");
            eprintln!("usage: dump_objects <map.osu> [--mods HR+DT] [-o out.json]");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut map_path: Option<String> = None;
    let mut mods = Mods::none();
    let mut out: Option<String> = None;

    while let Some(a) = args.next() {
        match a.as_str() {
            "--mods" => {
                let v = args.next().ok_or("--mods needs a value")?;
                mods = Mods::from_codes(&v).map_err(|e| e.to_string())?;
            }
            "-o" | "--out" => out = Some(args.next().ok_or("-o needs a value")?),
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s => {
                if map_path.replace(s.to_owned()).is_some() {
                    return Err("only one map path is allowed".into());
                }
            }
        }
    }

    let map_path = map_path.ok_or("missing map path")?;
    let bytes = std::fs::read(&map_path).map_err(|e| format!("cannot read {map_path}: {e}"))?;
    let beatmap = load_playable(&bytes, &mods).map_err(|e| e.to_string())?;
    let json = objects_json(&beatmap, &md5_hex(&bytes));
    let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;

    match out {
        Some(path) => {
            std::fs::write(&path, text).map_err(|e| format!("cannot write {path}: {e}"))?;
            eprintln!("{} objects, mods [{}] -> {path}", beatmap.objects.len(), mods.codes().join("+"));
        }
        None => println!("{text}"),
    }
    Ok(())
}
