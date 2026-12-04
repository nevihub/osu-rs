//! Finds the chosen difficulty in the library and loads it.

use crate::args::Args;
use osu_core::{load_playable, PlayableBeatmap};
use osu_library::{DifficultyRef, Library, SetId};
use std::path::PathBuf;
use std::rc::Rc;

pub struct Loaded {
    pub map: PlayableBeatmap,
    /// The `.osu` file the map was built from, to build it again with other difficulty values.
    pub osu_bytes: Vec<u8>,
    /// "Artist - Title [Difficulty]"
    pub title: String,
    pub audio: Option<Vec<u8>>,
    /// Reads a file of the map's own folder by name (for the map's own hit sounds); `None` for `--osu`.
    pub set_files: Option<SetFiles>,
    /// The map's creator and its background picture file (for the results screen).
    pub creator: String,
    /// The difficulty name and the set's online id (for the saved score).
    pub difficulty: String,
    pub set_id: Option<u64>,
    pub background: Option<Vec<u8>>,
}

/// See [`Loaded::set_files`].
pub type SetFiles = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

fn songs_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("osu-rs").join("songs"))
        .unwrap_or_else(|| PathBuf::from("songs"))
}

pub fn open_library(args: &Args) -> Result<Library, String> {
    let index = match &args.index {
        Some(p) => p.clone(),
        None => match crate::paths::library_index() {
            Ok(p) => p,
            // No lazer index (a PC without lazer): only the songs folder, filled by dropped `.osz` files.
            Err(_) => return Library::open(None, &songs_dir()).map_err(|e| format!("cannot open the songs folder: {e}")),
        },
    };
    Library::open(Some(&index), &songs_dir()).map_err(|e| format!("cannot open library ({}): {e}", index.display()))
}

/// Lists the matches (printing them) and returns the chosen one.
fn choose(lib: &mut Library, args: &Args) -> Result<(DifficultyRef, SetId), String> {
    let query = args.words.join(" ");
    let mut hits = lib.search(&query);
    if let Some(osz) = &args.osz {
        let set = lib.import_osz(osz).map_err(|e| format!("cannot import {}: {e}", osz.display()))?;
        hits = (0..lib.sets()[set.0].difficulties.len()).map(|index| DifficultyRef { set, index }).collect();
        if !args.words.is_empty() {
            let words = lib.search(&query);
            hits.retain(|h| words.contains(h));
        }
    }
    if hits.is_empty() {
        return Err(format!("no map matches {query:?}"));
    }
    for (n, r) in hits.iter().enumerate().take(30) {
        let (set, d) = lib.difficulty(*r).ok_or("bad library id")?;
        let stars = d.star_rating.map_or_else(|| "-".to_string(), |s| format!("{s:.2}*"));
        println!("{:>3}. {} - {} [{}] {}", n + 1, set.artist, set.title, d.name, stars);
    }
    if hits.len() > 30 {
        println!("... {} more", hits.len() - 30);
    }
    let r = *hits.get(args.pick - 1).ok_or_else(|| format!("--pick {} but only {} matches", args.pick, hits.len()))?;
    Ok((r, r.set))
}

/// `None` when only listing was asked for.
pub fn load(args: &Args, with_audio: bool) -> Result<Option<Loaded>, String> {
    if let Some(p) = &args.osu {
        let bytes = std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        let map = load_playable(&bytes, &args.mods).map_err(|e| format!("cannot load map: {e}"))?;
        if with_audio {
            return Err("--osu has no audio; use it with --png or --png-dir".into());
        }
        return Ok(Some(Loaded { map, osu_bytes: bytes, title: "file".into(), audio: None, set_files: None, creator: String::new(), difficulty: String::new(), set_id: None, background: None }));
    }
    let mut lib = open_library(args)?;
    let (r, _) = choose(&mut lib, args)?;
    if args.list_only {
        return Ok(None);
    }
    load_difficulty(Rc::new(lib), r, args, with_audio).map(Some)
}

/// Loads one difficulty of an open library with the mods in `args`.
pub fn load_difficulty<L: std::ops::Deref<Target = Library> + 'static>(lib: L, r: DifficultyRef, args: &Args, with_audio: bool) -> Result<Loaded, String> {
    let set_id = r.set;
    let bytes = lib.read_osu(r).map_err(|e| e.to_string())?;
    let map = load_playable(&bytes, &args.mods).map_err(|e| format!("cannot load map: {e}"))?;
    let (set, d) = lib.difficulty(r).ok_or("bad library id")?;
    let title = format!("{} - {} [{}]", set.artist, set.title, d.name);
    let audio = if with_audio {
        Some(lib.read_file(set_id, &d.audio_file).map_err(|e| format!("cannot read audio {:?}: {e}", d.audio_file))?)
    } else {
        None
    };
    println!("playing: {title}  ({} objects, mods [{}])", map.objects.len(), args.mods.codes().join("+"));
    let creator = set.creator.clone();
    let (difficulty, online_id) = (d.name.clone(), set.online_id);
    let background = if d.background_file.is_empty() { None } else { lib.read_file(set_id, &d.background_file).ok() };
    let set_files: SetFiles = Box::new(move |name| lib.read_file(set_id, name).ok());
    Ok(Loaded { map, osu_bytes: bytes, title, audio, set_files: Some(set_files), creator, difficulty, set_id: online_id, background })
}
