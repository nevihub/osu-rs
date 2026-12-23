//! Lazer's own resources (fonts, textures, samples, shaders), read straight out of the player's lazer install.
//!
//! lazer ships them as .NET embedded manifest resources inside `osu.Game.Resources.dll` (and a few, such as the
//! FontAwesome fonts and the framework shaders, inside `osu.Framework.dll`). The release of this program bundles
//! none of them: on first launch [`ensure_extracted`] copies what the game needs out of the player's install into a
//! cache folder, and the game reads the files from there.
//!
//! Three parts, all pure Rust with no .NET:
//! - [`list_resources`] / [`read_resource`] parse the PE file, the CLI metadata `ManifestResource` table and the
//!   resources section (ECMA-335 II.25, II.22.24, II.24.2.6). Files are opened for reading only.
//! - [`find_lazer_install`] finds `%LOCALAPPDATA%\osulazer\current` (Velopack) or the newest `app-*` folder.
//! - [`ensure_extracted`] writes the files to `<root>/lazer` (and the classic skin to `<root>/lazer-classic`), once
//!   per lazer build: a stamp of each dll's size and modification time says when to extract again.
//!
//! File names: a resource called `osu.Game.Resources.Textures.Menu.logo.png` becomes the flat file
//! `Textures.Menu.logo.png`; framework resources keep their full name (`osu.Framework.Resources.Shaders.sh_Blur.fs`).
//! This is the layout `.assets/lazer` has always had. Resources under `osu.Game.Resources.Skins.Legacy.` are lazer's
//! built-in classic skin and go to `lazer-classic` with that prefix removed. A binary BMFont stored as `.fnt`
//! (`Torus-Alternate-*`) is written as `.bin`, the name the font loader reads (as for `Torus-*`).

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Prefix of every resource name in `osu.Game.Resources.dll`.
pub const GAME_PREFIX: &str = "osu.Game.Resources.";
/// Resources under this prefix are lazer's classic skin (`DefaultLegacySkin`).
pub const CLASSIC_PREFIX: &str = "osu.Game.Resources.Skins.Legacy.";
/// File name of the resources dll inside the install folder.
pub const GAME_DLL: &str = "osu.Game.Resources.dll";
/// File name of the framework dll inside the install folder.
pub const FRAMEWORK_DLL: &str = "osu.Framework.dll";
/// Bump when the choice of files or their names changes, so old caches are rebuilt.
pub(crate) const EXTRACTOR_VERSION: u32 = 3;


#[derive(Debug, thiserror::Error)]
pub enum ResourceError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("not a .NET assembly: {0}")]
    Format(String),
    #[error(
        "osu!lazer was not found (looked in {looked}). It is optional: without it, the game downloads ppy's public resources package once.\n\
         Or set OSU_RS_LAZER_DIR to the folder that holds osu.Game.Resources.dll if lazer lives somewhere else."
    )]
    NotInstalled { looked: String },
}

impl ResourceError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        ResourceError::Io { path: path.to_path_buf(), source }
    }
}

fn bad<T>(what: &str) -> Result<T, ResourceError> {
    Err(ResourceError::Format(what.to_string()))
}

/// One embedded resource: its name and where its bytes sit in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceEntry {
    pub name: String,
    /// File offset of the first byte of data.
    pub offset: u64,
    pub len: u32,
}

// ---- little-endian readers over a byte slice ---------------------------------------------------------------

fn u16_at(b: &[u8], at: usize) -> Result<u16, ResourceError> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| ResourceError::Format("truncated header".into()))
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, ResourceError> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| ResourceError::Format("truncated header".into()))
}

fn u64_at(b: &[u8], at: usize) -> Result<u64, ResourceError> {
    b.get(at..at + 8)
        .map(|s| u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
        .ok_or_else(|| ResourceError::Format("truncated header".into()))
}

struct Section {
    va: u32,
    vsize: u32,
    raw: u32,
    raw_size: u32,
}

/// Maps a relative virtual address to a file offset.
fn rva_to_offset(sections: &[Section], rva: u32) -> Result<u64, ResourceError> {
    for s in sections {
        let span = s.vsize.max(s.raw_size);
        if rva >= s.va && rva - s.va < span {
            return Ok(u64::from(s.raw) + u64::from(rva - s.va));
        }
    }
    bad("an address points outside every section")
}

fn read_at<R: Read + Seek>(r: &mut R, at: u64, len: usize) -> Result<Vec<u8>, ResourceError> {
    let mut buf = vec![0u8; len];
    r.seek(SeekFrom::Start(at)).map_err(|e| ResourceError::Format(format!("seek: {e}")))?;
    r.read_exact(&mut buf).map_err(|e| ResourceError::Format(format!("read at {at}: {e}")))?;
    Ok(buf)
}

// ---- metadata tables ---------------------------------------------------------------------------------------

/// How wide a column is. `Fixed(n)` is n bytes; the others depend on the table sizes.
#[derive(Clone, Copy)]
enum Col {
    Fixed(usize),
    Str,
    Guid,
    Blob,
    /// Index into one table.
    Table(usize),
    /// Coded index: tag bits and the tables it can point to (`usize::MAX` marks an unused tag).
    Coded(u32, &'static [usize]),
}

const TYPE_DEF_OR_REF: Col = Col::Coded(2, &[2, 1, 27]);
const HAS_CONSTANT: Col = Col::Coded(2, &[4, 8, 23]);
const HAS_CUSTOM_ATTRIBUTE: Col =
    Col::Coded(5, &[6, 4, 1, 2, 8, 9, 10, 0, 14, 23, 20, 17, 26, 27, 32, 35, 38, 39, 40, 42, 44, 43]);
const HAS_FIELD_MARSHAL: Col = Col::Coded(1, &[4, 8]);
const HAS_DECL_SECURITY: Col = Col::Coded(2, &[2, 6, 32]);
const MEMBER_REF_PARENT: Col = Col::Coded(3, &[2, 1, 26, 6, 27]);
const HAS_SEMANTICS: Col = Col::Coded(1, &[20, 23]);
const METHOD_DEF_OR_REF: Col = Col::Coded(1, &[6, 10]);
const MEMBER_FORWARDED: Col = Col::Coded(1, &[4, 6]);
const IMPLEMENTATION: Col = Col::Coded(2, &[38, 35, 39]);
const CUSTOM_ATTRIBUTE_TYPE: Col = Col::Coded(3, &[usize::MAX, usize::MAX, 6, 10, usize::MAX]);
const RESOLUTION_SCOPE: Col = Col::Coded(2, &[0, 26, 35, 1]);

/// Columns of metadata table `t` (ECMA-335 II.22), up to and including ManifestResource (0x28).
fn columns(t: usize) -> &'static [Col] {
    use Col::*;
    match t {
        0 => &[Fixed(2), Str, Guid, Guid, Guid],
        1 => &[RESOLUTION_SCOPE, Str, Str],
        2 => &[Fixed(4), Str, Str, TYPE_DEF_OR_REF, Table(4), Table(6)],
        3 => &[Table(4)],
        4 => &[Fixed(2), Str, Blob],
        5 => &[Table(6)],
        6 => &[Fixed(4), Fixed(2), Fixed(2), Str, Blob, Table(8)],
        7 => &[Table(8)],
        8 => &[Fixed(2), Fixed(2), Str],
        9 => &[Table(2), TYPE_DEF_OR_REF],
        10 => &[MEMBER_REF_PARENT, Str, Blob],
        11 => &[Fixed(2), HAS_CONSTANT, Blob],
        12 => &[HAS_CUSTOM_ATTRIBUTE, CUSTOM_ATTRIBUTE_TYPE, Blob],
        13 => &[HAS_FIELD_MARSHAL, Blob],
        14 => &[Fixed(2), HAS_DECL_SECURITY, Blob],
        15 => &[Fixed(2), Fixed(4), Table(2)],
        16 => &[Fixed(4), Table(4)],
        17 => &[Blob],
        18 => &[Table(2), Table(20)],
        19 => &[Table(20)],
        20 => &[Fixed(2), Str, TYPE_DEF_OR_REF],
        21 => &[Table(2), Table(23)],
        22 => &[Table(23)],
        23 => &[Fixed(2), Str, Blob],
        24 => &[Fixed(2), Table(6), HAS_SEMANTICS],
        25 => &[Table(2), METHOD_DEF_OR_REF, METHOD_DEF_OR_REF],
        26 => &[Str],
        27 => &[Blob],
        28 => &[Fixed(2), MEMBER_FORWARDED, Str, Table(26)],
        29 => &[Fixed(4), Table(4)],
        30 => &[Fixed(4), Fixed(4)],
        31 => &[Fixed(4)],
        32 => &[Fixed(4), Fixed(8), Fixed(4), Blob, Str, Str],
        33 => &[Fixed(4)],
        34 => &[Fixed(12)],
        35 => &[Fixed(8), Fixed(4), Blob, Str, Str, Blob],
        36 => &[Fixed(4), Table(35)],
        37 => &[Fixed(12), Table(35)],
        38 => &[Fixed(4), Str, Blob],
        39 => &[Fixed(4), Fixed(4), Str, Str, IMPLEMENTATION],
        40 => &[Fixed(4), Fixed(4), Str, IMPLEMENTATION],
        _ => &[],
    }
}

const MANIFEST_RESOURCE: usize = 0x28;

struct Tables<'a> {
    rows: [u32; 64],
    heap_sizes: u8,
    /// The `#~` stream bytes.
    data: &'a [u8],
}

impl Tables<'_> {
    fn width(&self, c: Col) -> usize {
        let wide = |heap_bit: u8| if self.heap_sizes & heap_bit != 0 { 4 } else { 2 };
        match c {
            Col::Fixed(n) => n,
            Col::Str => wide(1),
            Col::Guid => wide(2),
            Col::Blob => wide(4),
            Col::Table(t) => {
                if self.rows[t] > 0xFFFF {
                    4
                } else {
                    2
                }
            }
            Col::Coded(bits, targets) => {
                let max = targets.iter().filter(|&&t| t != usize::MAX).map(|&t| self.rows[t]).max().unwrap_or(0);
                if u64::from(max) >= (1u64 << (16 - bits)) {
                    4
                } else {
                    2
                }
            }
        }
    }

    fn row_size(&self, t: usize) -> usize {
        columns(t).iter().map(|&c| self.width(c)).sum()
    }
}

/// Reads a NUL-terminated UTF-8 string from the `#Strings` heap.
fn heap_string(heap: &[u8], at: usize) -> Result<String, ResourceError> {
    let tail = heap.get(at..).ok_or_else(|| ResourceError::Format("string index outside the #Strings heap".into()))?;
    let end = tail.iter().position(|&b| b == 0).ok_or_else(|| ResourceError::Format("unterminated string".into()))?;
    Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
}

/// Lists the resources embedded in a .NET assembly (those stored in the assembly itself, not linked files).
pub fn list_resources<R: Read + Seek>(r: &mut R) -> Result<Vec<ResourceEntry>, ResourceError> {
    // DOS header, PE signature, COFF header.
    let head = read_at(r, 0, 0x400)?;
    if head.get(0..2) != Some(b"MZ") {
        return bad("missing MZ header");
    }
    let pe = u32_at(&head, 0x3C)? as usize;
    // The headers of a normal assembly fit in the first 1 KiB; re-read when the PE header sits further on.
    let head = if pe + 0x200 > head.len() { read_at(r, 0, pe + 0x400)? } else { head };
    if head.get(pe..pe + 4) != Some(b"PE\0\0") {
        return bad("missing PE signature");
    }
    let n_sections = u16_at(&head, pe + 6)? as usize;
    let opt_size = u16_at(&head, pe + 20)? as usize;
    let opt = pe + 24;
    let dirs = match u16_at(&head, opt)? {
        0x10B => opt + 96,
        0x20B => opt + 112,
        m => return bad(&format!("unknown optional header magic {m:#x}")),
    };
    let cli_rva = u32_at(&head, dirs + 14 * 8)?;
    if cli_rva == 0 {
        return bad("no CLI header: a native file, not a .NET assembly");
    }
    let sect_at = opt + opt_size;
    let mut sections = Vec::with_capacity(n_sections);
    for i in 0..n_sections {
        let s = sect_at + i * 40;
        sections.push(Section { vsize: u32_at(&head, s + 8)?, va: u32_at(&head, s + 12)?, raw_size: u32_at(&head, s + 16)?, raw: u32_at(&head, s + 20)? });
    }

    // CLI header: metadata and resources directories.
    let cli = read_at(r, rva_to_offset(&sections, cli_rva)?, 48)?;
    let meta_rva = u32_at(&cli, 8)?;
    let meta_size = u32_at(&cli, 12)? as usize;
    let res_rva = u32_at(&cli, 24)?;
    let res_size = u32_at(&cli, 28)?;
    if res_rva == 0 || res_size == 0 {
        return Ok(Vec::new());
    }
    let res_base = rva_to_offset(&sections, res_rva)?;

    // Metadata root and its stream headers.
    let meta = read_at(r, rva_to_offset(&sections, meta_rva)?, meta_size)?;
    if u32_at(&meta, 0)? != 0x424A_5342 {
        return bad("bad metadata signature");
    }
    let ver_len = u32_at(&meta, 12)? as usize;
    let mut p = 16 + ver_len + 2;
    let n_streams = u16_at(&meta, p)? as usize;
    p += 2;
    let mut tables: Option<&[u8]> = None;
    let mut strings: Option<&[u8]> = None;
    for _ in 0..n_streams {
        let off = u32_at(&meta, p)? as usize;
        let size = u32_at(&meta, p + 4)? as usize;
        let name_start = p + 8;
        let name_end = meta[name_start..].iter().position(|&b| b == 0).map(|i| name_start + i).ok_or_else(|| ResourceError::Format("bad stream name".into()))?;
        let name = &meta[name_start..name_end];
        p = name_start + (name_end - name_start + 1).div_ceil(4) * 4;
        let data = meta.get(off..off + size).ok_or_else(|| ResourceError::Format("a metadata stream runs past the metadata".into()))?;
        match name {
            b"#~" | b"#-" => tables = Some(data),
            b"#Strings" => strings = Some(data),
            _ => {}
        }
    }
    let (Some(tdata), Some(strings)) = (tables, strings) else { return bad("metadata has no #~ or #Strings stream") };

    // `#~` header: heap sizes, which tables exist, their row counts.
    let heap_sizes = *tdata.get(6).ok_or_else(|| ResourceError::Format("short #~ stream".into()))?;
    let valid = u64_at(tdata, 8)?;
    let mut q = 24;
    let mut rows = [0u32; 64];
    for (t, row) in rows.iter_mut().enumerate() {
        if valid & (1u64 << t) != 0 {
            *row = u32_at(tdata, q)?;
            q += 4;
        }
    }
    if heap_sizes & 0x40 != 0 {
        q += 4;
    }
    let tables = Tables { rows, heap_sizes, data: tdata };
    for t in 0..MANIFEST_RESOURCE {
        // A present table past the schemas this reader knows would throw the offsets off; none sits before 0x28.
        if tables.rows[t] > 0 && columns(t).is_empty() {
            return bad(&format!("unknown metadata table {t:#x}"));
        }
        q += tables.row_size(t) * tables.rows[t] as usize;
    }

    // ManifestResource rows: offset, flags, name, implementation.
    let mut out = Vec::with_capacity(tables.rows[MANIFEST_RESOURCE] as usize);
    let row_size = tables.row_size(MANIFEST_RESOURCE);
    let str_w = tables.width(Col::Str);
    let imp_w = tables.width(IMPLEMENTATION);
    for i in 0..tables.rows[MANIFEST_RESOURCE] as usize {
        let at = q + i * row_size;
        let offset = u32_at(tables.data, at)?;
        let name_idx = if str_w == 4 { u32_at(tables.data, at + 8)? as usize } else { u16_at(tables.data, at + 8)? as usize };
        let imp_at = at + 8 + str_w;
        let imp = if imp_w == 4 { u32_at(tables.data, imp_at)? } else { u32::from(u16_at(tables.data, imp_at)?) };
        if imp != 0 {
            continue; // lives in another file or assembly
        }
        let name = heap_string(strings, name_idx)?;
        if u64::from(offset) + 4 > u64::from(res_size) {
            return bad(&format!("resource {name} lies outside the resources section"));
        }
        let start = res_base + u64::from(offset);
        let len = u32_at(&read_at(r, start, 4)?, 0)?;
        if u64::from(offset) + 4 + u64::from(len) > u64::from(res_size) {
            return bad(&format!("resource {name} runs past the resources section"));
        }
        out.push(ResourceEntry { name, offset: start + 4, len });
    }
    Ok(out)
}

/// Reads the bytes of one resource.
pub fn read_resource<R: Read + Seek>(r: &mut R, e: &ResourceEntry) -> Result<Vec<u8>, ResourceError> {
    read_at(r, e.offset, e.len as usize)
}

// ---- which resources the game wants -------------------------------------------------------------------------

/// Where a resource goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dest {
    /// `<root>/lazer/<name>`
    Lazer,
    /// `<root>/lazer-classic/<name>`
    Classic,
}

/// Top-level groups of `osu.Game.Resources.dll` the game reads. Everything else (beatmaps, video, avatars of
/// other players, localisation, ...) is skipped to keep the first launch short.
/// `Tracks.` holds the intro's themed beatmaps (`circles.osz`, `welcome.osz`, `triangles.osz`: lazer imports them as `Protected` sets).
const GAME_GROUPS: &[&str] = &["Fonts.", "Textures.", "Samples.", "Shaders.", "Skins.Retro.", "Tracks."];
/// Inside those groups, what is left out: the sounds of multiplayer rooms (online is out of scope).
const GAME_SKIP: &[&str] = &["Samples.Multiplayer.", "Textures.Flags.", "Tracks.rankedplay", "Tracks.christmas"];

/// Decides where, and under which file name, a resource of `osu.Game.Resources.dll` goes. `None`: not extracted.
pub fn game_destination(name: &str) -> Option<(Dest, String)> {
    if let Some(rest) = name.strip_prefix(CLASSIC_PREFIX) {
        return Some((Dest::Classic, rest.to_string()));
    }
    let rest = name.strip_prefix(GAME_PREFIX)?;
    // lazer: DrawableFlag.cs DrawableFlag.load uses Flags/__ for CountryCode.Unknown on offline scores.
    let wanted = rest == "Textures.Flags.__.png"
        || (GAME_GROUPS.iter().any(|g| rest.starts_with(g)) && !GAME_SKIP.iter().any(|g| rest.starts_with(g)));
    wanted.then(|| (Dest::Lazer, rest.to_string()))
}

/// Decides where a resource of `osu.Framework.dll` goes: the fonts and shaders, under their full name.
pub fn framework_destination(name: &str) -> Option<(Dest, String)> {
    let rest = name.strip_prefix("osu.Framework.Resources.")?;
    (rest.starts_with("Fonts.") || rest.starts_with("Shaders.")).then(|| (Dest::Lazer, name.to_string()))
}

// ---- finding lazer -----------------------------------------------------------------------------------------

/// A lazer install: the folder that holds `osu.Game.Resources.dll`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LazerInstall {
    pub dir: PathBuf,
}

impl LazerInstall {
    pub fn game_dll(&self) -> PathBuf {
        self.dir.join(GAME_DLL)
    }
    pub fn framework_dll(&self) -> PathBuf {
        self.dir.join(FRAMEWORK_DLL)
    }
}

/// The folders to look in, best first: `$OSU_RS_LAZER_DIR`, `<local>/osulazer/current`, then the `app-*` folders
/// of `<local>/osulazer` (newest version first). `local` is `%LOCALAPPDATA%`.
pub fn install_candidates(env_dir: Option<PathBuf>, local: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(d) = env_dir {
        out.push(d);
    }
    if let Some(local) = local {
        let root = local.join("osulazer");
        out.push(root.join("current"));
        let mut apps: Vec<(Vec<u64>, PathBuf)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if let Some(v) = n.strip_prefix("app-") {
                    let key: Vec<u64> = v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(0)).collect();
                    apps.push((key, e.path()));
                }
            }
        }
        apps.sort_by(|a, b| b.0.cmp(&a.0));
        out.extend(apps.into_iter().map(|(_, p)| p));
    }
    out
}

/// The user's local data folder: `%LOCALAPPDATA%` on Windows, `$XDG_DATA_HOME` or `~/.local/share` elsewhere
/// (an empty or relative `XDG_DATA_HOME` is invalid and ignored, per the XDG basedir spec).
fn local_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()).map(PathBuf::from).filter(|x| x.is_absolute()) {
            return Some(x);
        }
        std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".local").join("share"))
    }
}

/// Finds the player's lazer. `OSU_RS_LAZER_DIR` wins when set; it is also searched one level down (`lib/app`,
/// `current`) or inside an application bundle. `Err` lists where it looked.
pub fn find_lazer_install() -> Result<LazerInstall, ResourceError> {
    if lazer_hidden() {
        return Err(ResourceError::NotInstalled { looked: "nowhere: OSU_RS_NO_LAZER is set".to_string() });
    }
    let env_dir = std::env::var_os("OSU_RS_LAZER_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
    let local = local_data_dir();
    let candidates = install_candidates(env_dir, local.as_deref());
    #[cfg(target_os = "macos")]
    let candidates = {
        let mut paths = candidates;
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            paths.push(PathBuf::from(home).join("Applications/osu!.app"));
        }
        paths.push(PathBuf::from("/Applications/osu!.app"));
        paths
    };
    find_lazer_in(&candidates)
}

/// `OSU_RS_NO_LAZER=1` makes this program behave as on a PC that never had osu!lazer: no install, no lazer data folder,
/// no development copy of the resources. For tests and for trying the first launch.
pub fn lazer_hidden() -> bool {
    std::env::var_os("OSU_RS_NO_LAZER").is_some_and(|v| !v.is_empty() && v != "0")
}

/// [`find_lazer_install`] over an explicit candidate list.
pub fn find_lazer_in(cands: &[PathBuf]) -> Result<LazerInstall, ResourceError> {
    for c in cands {
        for sub in ["", "current", "lib/app", "Contents/MacOS"] {
            let d = if sub.is_empty() { c.clone() } else { c.join(sub) };
            if d.join(GAME_DLL).is_file() {
                return Ok(LazerInstall { dir: d });
            }
        }
    }
    let looked = if cands.is_empty() {
        if cfg!(windows) { "(LOCALAPPDATA is not set)".to_string() } else { "(no local data folder is set)".to_string() }
    } else {
        cands.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
    };
    Err(ResourceError::NotInstalled { looked })
}

// ---- extraction --------------------------------------------------------------------------------------------

/// What an extraction wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractReport {
    pub lazer_files: usize,
    pub classic_files: usize,
    pub bytes: u64,
}

/// Opens `dll`, picks the resources `choose` wants and writes each to `<root>/<lazer|lazer-classic>/<file>`.
/// `seen` holds the names already written so a name two dlls share is written once (the first wins). The files are
/// written by a few threads: creating many small files is what takes the time.
fn extract_dll(dll: &Path, choose: fn(&str) -> Option<(Dest, String)>, root: &Path, seen: &mut HashSet<(bool, String)>, rep: &mut ExtractReport) -> Result<(), ResourceError> {
    let entries = {
        let mut f = File::open(dll).map_err(|e| ResourceError::io(dll, e))?;
        list_resources(&mut f).map_err(|e| match e {
            ResourceError::Format(m) => ResourceError::Format(format!("{}: {m}", dll.display())),
            other => other,
        })?
    };
    let mut work: Vec<(ResourceEntry, Dest, String)> = Vec::new();
    for e in entries {
        let Some((dest, file)) = choose(&e.name) else { continue };
        if is_plain_file_name(&file) && seen.insert((dest == Dest::Classic, file.clone())) {
            work.push((e, dest, file));
        }
    }
    for d in ["lazer", "lazer-classic"] {
        let dir = root.join(d);
        std::fs::create_dir_all(&dir).map_err(|e| ResourceError::io(&dir, e))?;
    }
    // Biggest first, dealt round-robin, so the threads finish together.
    work.sort_by_key(|w| std::cmp::Reverse(w.0.len));
    let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8).min(work.len().max(1));
    let results: Vec<Result<ExtractReport, ResourceError>> = std::thread::scope(|sc| {
        let work = &work;
        let handles: Vec<_> = (0..n)
            .map(|k| {
                sc.spawn(move || -> Result<ExtractReport, ResourceError> {
                    let mut f = File::open(dll).map_err(|e| ResourceError::io(dll, e))?;
                    let mut rep = ExtractReport::default();
                    for (e, dest, file) in work.iter().skip(k).step_by(n) {
                        let data = read_resource(&mut f, e)?;
                        // The game's binary BMFonts (start with `BMF`) are `.bin` to the font loader, whatever the resource
                        // calls them. The framework's FontAwesome keeps its `.fnt`.
                        let file = match file.strip_suffix(".fnt") {
                            Some(stem) if file.starts_with("Fonts.") && data.starts_with(b"BMF") => format!("{stem}.bin"),
                            _ => file.clone(),
                        };
                        let path = root.join(if *dest == Dest::Classic { "lazer-classic" } else { "lazer" }).join(&file);
                        std::fs::write(&path, &data).map_err(|err| ResourceError::io(&path, err))?;
                        rep.bytes += data.len() as u64;
                        if *dest == Dest::Classic {
                            rep.classic_files += 1;
                        } else {
                            rep.lazer_files += 1;
                        }
                    }
                    Ok(rep)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(ResourceError::Format("an extraction thread panicked".into())))).collect()
    });
    for r in results {
        let r = r?;
        rep.lazer_files += r.lazer_files;
        rep.classic_files += r.classic_files;
        rep.bytes += r.bytes;
    }
    Ok(())
}

/// A resource name becomes a file name: no folders, no `..`, nothing the file system reads as a path.
fn is_plain_file_name(n: &str) -> bool {
    !n.is_empty() && !n.contains(['/', '\\', ':', '\0']) && n != "." && n != ".."
}

/// Writes the files the game needs from `install` into `<root>/lazer` and `<root>/lazer-classic`. The folders must
/// not hold other files; [`ensure_extracted`] takes care of that.
pub fn extract(install: &LazerInstall, root: &Path) -> Result<ExtractReport, ResourceError> {
    let mut rep = ExtractReport::default();
    let mut seen = HashSet::new();
    extract_dll(&install.game_dll(), game_destination, root, &mut seen, &mut rep)?;
    let fw = install.framework_dll();
    if fw.is_file() {
        extract_dll(&fw, framework_destination, root, &mut seen, &mut rep)?;
    }
    Ok(rep)
}

fn stamp_of(install: &LazerInstall) -> Result<String, ResourceError> {
    let mut s = format!("osu-rs lazer resources v{EXTRACTOR_VERSION}\n");
    for p in [install.game_dll(), install.framework_dll()] {
        match std::fs::metadata(&p) {
            Ok(m) => {
                let secs = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                s.push_str(&format!("{} {} {}\n", p.file_name().unwrap_or_default().to_string_lossy(), m.len(), secs));
            }
            Err(e) if p.file_name().is_some_and(|n| n == FRAMEWORK_DLL) && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(ResourceError::io(&p, e)),
        }
    }
    Ok(s)
}

/// The result of [`ensure_extracted`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extracted {
    /// `<root>/lazer`
    pub lazer_dir: PathBuf,
    /// `<root>/lazer-classic`
    pub classic_dir: PathBuf,
    /// `Some` when this call extracted (the cache was missing or stale); `None` when it was current.
    pub report: Option<ExtractReport>,
}

/// Makes sure `<root>` holds the files of the installed lazer: when the stamp file matches the dlls' sizes and
/// modification times nothing is done; otherwise the old folders are replaced. Files are first written to a
/// scratch folder next to `root` and moved in, so a crash never leaves a half cache that looks complete.
pub fn ensure_extracted(install: &LazerInstall, root: &Path) -> Result<Extracted, ResourceError> {
    let stamp = stamp_of(install)?;
    replace_cache(root, &stamp, |scratch| extract(install, scratch))
}

/// The shared tail of [`ensure_extracted`] and the NuGet path: when `<root>/stamp.txt` equals `stamp` and the folder
/// exists nothing is done; otherwise `fill` writes `lazer` and `lazer-classic` into a scratch folder next to `root`,
/// which replaces the old folders, and the stamp is written last.
pub(crate) fn replace_cache<E: From<ResourceError>>(root: &Path, stamp: &str, fill: impl FnOnce(&Path) -> Result<ExtractReport, E>) -> Result<Extracted, E> {
    let stamp_file = root.join("stamp.txt");
    let lazer_dir = root.join("lazer");
    let classic_dir = root.join("lazer-classic");
    if std::fs::read_to_string(&stamp_file).is_ok_and(|s| s == stamp) && lazer_dir.is_dir() {
        return Ok(Extracted { lazer_dir, classic_dir, report: None });
    }
    let parent = root.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| ResourceError::io(parent, e))?;
    let scratch = parent.join(format!(".extract-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).map_err(|e| ResourceError::io(&scratch, e))?;
    let rep = match fill(&scratch) {
        Ok(r) => r,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&scratch);
            return Err(e);
        }
    };
    std::fs::create_dir_all(root).map_err(|e| ResourceError::io(root, e))?;
    // The stamp goes first: a crash between the moves leaves a cache that no stamp vouches for.
    let _ = std::fs::remove_file(&stamp_file);
    for name in ["lazer", "lazer-classic"] {
        let to = root.join(name);
        if to.exists() {
            std::fs::remove_dir_all(&to).map_err(|e| ResourceError::io(&to, e))?;
        }
        let from = scratch.join(name);
        if from.is_dir() {
            std::fs::rename(&from, &to).map_err(|e| ResourceError::io(&to, e))?;
        } else {
            std::fs::create_dir_all(&to).map_err(|e| ResourceError::io(&to, e))?;
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::write(&stamp_file, stamp).map_err(|e| ResourceError::io(&stamp_file, e))?;
    Ok(Extracted { lazer_dir, classic_dir, report: Some(rep) })
}

/// Removes the `.extract-<pid>` scratch folders (see [`replace_cache`]) that a start which crashed left in `parent`.
/// Only a plain folder named `.extract-` plus digits is touched, never this process's own and never one changed in
/// the last hour (another osu-rs may be extracting). Returns how many were removed.
pub fn remove_stale_extracts(parent: &Path) -> usize {
    remove_stale_extracts_older_than(parent, std::time::Duration::from_secs(3600))
}

fn remove_stale_extracts_older_than(parent: &Path, min_age: std::time::Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(parent) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.strip_prefix(".extract-")) else { continue };
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) || pid == std::process::id().to_string() {
            continue;
        }
        // a symlink or file with that name is not ours
        if !e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
            continue;
        }
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d >= min_age));
        if old && std::fs::remove_dir_all(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// Where the game keeps what it extracts: `%LOCALAPPDATA%\osu-rs\lazer-resources` on Windows,
/// `$XDG_DATA_HOME/osu-rs/lazer-resources` (or `~/.local/share/...`) elsewhere.
pub fn default_resources_dir() -> Option<PathBuf> {
    local_data_dir().map(|l| l.join("osu-rs").join("lazer-resources"))
}

// ---- checking an extraction against a reference folder ------------------------------------------------------

/// The result of [`compare_dirs`]. `missing` lists files of the reference the extraction lacks, `extra` files
/// the reference lacks, `differing` files in both whose bytes differ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    pub matched: usize,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    pub differing: Vec<String>,
}

/// Compares the plain files of `got` with those of `want`, byte for byte. Names are sorted in each list.
pub fn compare_dirs(got: &Path, want: &Path) -> Result<Comparison, ResourceError> {
    fn names(dir: &Path) -> Result<Vec<String>, ResourceError> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(dir).map_err(|e| ResourceError::io(dir, e))?.flatten() {
            if e.file_type().is_ok_and(|t| t.is_file()) {
                v.push(e.file_name().to_string_lossy().into_owned());
            }
        }
        v.sort();
        Ok(v)
    }
    let (g, w) = (names(got)?, names(want)?);
    let gset: HashSet<&String> = g.iter().collect();
    let wset: HashSet<&String> = w.iter().collect();
    let mut c = Comparison::default();
    for n in &w {
        if !gset.contains(n) {
            c.missing.push(n.clone());
            continue;
        }
        let (a, b) = (got.join(n), want.join(n));
        let (x, y) = (std::fs::read(&a).map_err(|e| ResourceError::io(&a, e))?, std::fs::read(&b).map_err(|e| ResourceError::io(&b, e))?);
        if x == y {
            c.matched += 1;
        } else {
            c.differing.push(n.clone());
        }
    }
    c.extra = g.into_iter().filter(|n| !wset.contains(n)).collect();
    Ok(c)
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod stale_extract_tests {
    use super::{remove_stale_extracts, remove_stale_extracts_older_than};
    use std::time::Duration;

    #[test]
    fn only_old_extract_folders_with_a_pid_name_go() {
        let dir = std::env::temp_dir().join(format!("osu-rs-stale-extract-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for n in [".extract-111", ".extract-222", ".extract-abc", ".extract-", "extract-333", "lazer-resources", &format!(".extract-{}", std::process::id())] {
            std::fs::create_dir_all(dir.join(n)).unwrap();
            std::fs::write(dir.join(n).join("f.txt"), b"x").unwrap();
        }
        // a plain file with a matching name stays too
        std::fs::write(dir.join(".extract-444"), b"x").unwrap();
        // fresh folders are left alone (another osu-rs may be extracting)
        assert_eq!(remove_stale_extracts(&dir), 0);
        // with no age limit the pid-named folders of other processes go, nothing else
        assert_eq!(remove_stale_extracts_older_than(&dir, Duration::ZERO), 2);
        assert!(!dir.join(".extract-111").exists() && !dir.join(".extract-222").exists());
        for n in [".extract-abc", "extract-333", "lazer-resources", ".extract-444", &format!(".extract-{}", std::process::id())] {
            assert!(dir.join(n).exists(), "{n} must stay");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
