//! A pure-Rust reader of lazer's `client.realm` (realm-core's on-disk format), for just the tables and columns the
//! `library-index` command of `tools/lazer-oracle` reads (`LibraryIndexCommand.cs`). It produces the same sets,
//! difficulties and collections as `reference/library/index.json`, and the database parts of `skins.json`
//! (`SkinIndexCommand.cs`: skins and their files) and `offsets.json` (`OffsetsCommand.cs`: per-difficulty offsets).
//!
//! Format notes (STRONG: read in realm-core `src/realm`, `node_header.hpp`, `alloc_slab.hpp`, `group.cpp`, `table.hpp`,
//! `spec.hpp`, `cluster.cpp`, `cluster_tree.cpp`, `bplustree.cpp`, `array_string.cpp`, `array_blobs_*.cpp`,
//! `array_timestamp.cpp`; PROVEN for file format 24 by the field-by-field compare in `tests/realm_oracle.rs`):
//! - 24-byte file header: two top refs, `T-DB`, two format bytes, one reserved byte, a flag byte whose bit 0 picks the
//!   live slot. A top ref of all ones means "streaming form": the real top ref is in the last 16 bytes.
//! - Every node is an "array": an 8-byte header (flags byte 4: 0x80 inner B+tree node, 0x40 holds refs, 0x20 context
//!   flag, bits 3-4 width type, bits 0-2 width code; size in bytes 5-7, big endian) and then the elements packed at
//!   0, 1, 2, 4, 8, 16, 32 or 64 bits (bytes for the "multiply" type). A ref is a byte offset in the file, even; an odd
//!   element is a tagged integer (`value << 1 | 1`).
//! - Group top array: `[0]` table names, `[1]` table refs (an odd entry is a free slot). Table top array: `[0]` spec,
//!   `[2]` the cluster tree. Spec: `[0]` column types, `[1]` names, `[2]` attributes, `[5]` column keys (the low 16 bits
//!   of a key are the column's slot in a cluster, which is not its position in the spec once columns were removed).
//! - Cluster tree: inner nodes (flag 0x80) hold `[0]` child key offsets (or a tagged 0 when children are evenly
//!   spaced), `[1]` tagged depth, `[2]` tagged size, `[3..]` child refs. A leaf cluster holds `[0]` its object keys
//!   (a ref, or a tagged object count when the keys are 0..n) and then one array per column slot, one element per
//!   object. A list column holds, per object, a ref to a B+tree of values (0 for an empty list).
//!
//! The reader never writes and never follows a ref outside the file: a malformed file is an error, not a panic.

use crate::{BeatmapSet, Collection, Difficulty, LazerFiles, SetFiles, Source};
use osu_core::SongSet;
use std::collections::HashMap;

/// A malformed or unsupported file, with what was being read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealmError(pub String);

impl std::fmt::Display for RealmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RealmError {}

type R<T> = Result<T, RealmError>;

fn bad<T>(what: impl Into<String>) -> R<T> {
    Err(RealmError(what.into()))
}

const HEADER: usize = 8;
/// Column types (`ColumnType::Type`).
const T_INT: u16 = 0;
const T_BOOL: u16 = 1;
const T_STRING: u16 = 2;
const T_TIMESTAMP: u16 = 8;
const T_FLOAT: u16 = 9;
const T_DOUBLE: u16 = 10;
const T_LINK: u16 = 12;
/// Column attributes (`ColumnAttrMask`).
const A_NULLABLE: u64 = 16;
const A_LIST: u64 = 32;
/// File format versions whose layout was read from the source (24 proven on a real file).
const FORMATS: std::ops::RangeInclusive<u8> = 22..=25;
const MAX_DEPTH: usize = 12;

/// One node of the file: header fields and a bounds-checked view of its elements.
#[derive(Clone, Copy)]
struct Arr<'a> {
    bytes: &'a [u8],
    size: usize,
    /// Bits per element for the bit type, bytes per element for the multiply type.
    width: usize,
    wtype: u8,
    flags: u8,
}

impl<'a> Arr<'a> {
    fn open(file: &'a [u8], r: u64) -> R<Self> {
        if r < 24 || !r.is_multiple_of(8) {
            return bad(format!("bad ref {r:#x}"));
        }
        let at = usize::try_from(r).map_err(|_| RealmError("ref too large".into()))?;
        let Some(h) = file.get(at..at + HEADER) else { return bad(format!("ref {r:#x} is past the end of the file")) };
        let flags = h[4];
        let size = (usize::from(h[5]) << 16) | (usize::from(h[6]) << 8) | usize::from(h[7]);
        let width = (1usize << (flags & 7)) >> 1;
        let wtype = (flags >> 3) & 3;
        let len = match wtype {
            0 => (size * width).div_ceil(8),
            1 => size * width,
            2 => size,
            _ => return bad(format!("array at {r:#x} has width type 3")),
        };
        let Some(bytes) = file.get(at + HEADER..at + HEADER + len) else { return bad(format!("array at {r:#x} runs past the end of the file")) };
        Ok(Self { bytes, size, width, wtype, flags })
    }

    fn inner(&self) -> bool {
        self.flags & 0x80 != 0
    }

    fn has_refs(&self) -> bool {
        self.flags & 0x40 != 0
    }

    fn context(&self) -> bool {
        self.flags & 0x20 != 0
    }

    fn bits(&self) -> usize {
        match self.wtype {
            1 => self.width * 8,
            2 => 8,
            _ => self.width,
        }
    }

    fn check(&self, i: usize) -> R<()> {
        if i < self.size { Ok(()) } else { bad(format!("element {i} of {}", self.size)) }
    }

    /// Element `i`, sign-extended for 8 bits and wider.
    fn get(&self, i: usize) -> R<i64> {
        self.check(i)?;
        let b = self.bytes;
        Ok(match self.bits() {
            0 => 0,
            w @ (1 | 2 | 4) => {
                let bit = i * w;
                i64::from((b[bit / 8] >> (bit % 8)) & ((1u8 << w) - 1))
            }
            8 => if self.wtype == 2 { i64::from(b[i]) } else { i64::from(b[i] as i8) },
            16 => i64::from(i16::from_le_bytes([b[i * 2], b[i * 2 + 1]])),
            32 => i64::from(i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())),
            64 => i64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap()),
            w => return bad(format!("unsupported element width {w}")),
        })
    }

    /// Element `i` as an unsigned number (`ArrayUnsigned`: object keys and B+tree offsets).
    fn uget(&self, i: usize) -> R<u64> {
        self.check(i)?;
        let b = self.bytes;
        Ok(match self.bits() {
            0 => 0,
            w @ (1 | 2 | 4) => {
                let bit = i * w;
                u64::from((b[bit / 8] >> (bit % 8)) & ((1u8 << w) - 1))
            }
            8 => u64::from(b[i]),
            16 => u64::from(u16::from_le_bytes([b[i * 2], b[i * 2 + 1]])),
            32 => u64::from(u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())),
            64 => u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap()),
            w => return bad(format!("unsupported element width {w}")),
        })
    }

    /// Element `i` as a double (`ArrayBasic<double>`).
    fn f64(&self, i: usize) -> R<f64> {
        self.check(i)?;
        if self.wtype != 1 || self.width != 8 {
            return bad("a double column is not 8-byte elements");
        }
        Ok(f64::from_le_bytes(self.bytes[i * 8..i * 8 + 8].try_into().unwrap()))
    }

    /// Element `i` as a float (`ArrayBasic<float>`).
    fn f32(&self, i: usize) -> R<f32> {
        self.check(i)?;
        if self.wtype != 1 || self.width != 4 {
            return bad("a float column is not 4-byte elements");
        }
        Ok(f32::from_le_bytes(self.bytes[i * 4..i * 4 + 4].try_into().unwrap()))
    }

    /// Element `i` as a ref; 0 is `None`, a tagged integer is an error.
    fn ref_at(&self, i: usize) -> R<Option<u64>> {
        let v = self.get(i)? as u64;
        if v & 1 != 0 {
            return bad(format!("element {i} is a tagged integer, a ref was expected"));
        }
        Ok((v != 0).then_some(v))
    }

    /// Element `i` as a tagged integer.
    fn tagged(&self, i: usize) -> R<i64> {
        let v = self.get(i)?;
        if v & 1 == 0 {
            return bad(format!("element {i} is a ref, a tagged integer was expected"));
        }
        Ok(v >> 1)
    }
}

/// A leaf of string values, in any of the three on-disk forms (`ArrayString`).
#[derive(Clone, Copy)]
enum Strs<'a> {
    /// `ArrayStringShort`: fixed-size slots, the last byte of a slot counts the padding.
    Short(Arr<'a>),
    /// `ArraySmallBlobs`: `[0]` end offsets, `[1]` the bytes, `[2]` a null flag per value (optional).
    Medium { offs: Arr<'a>, blob: Arr<'a>, nulls: Option<Arr<'a>> },
    /// `ArrayBigBlobs`: a ref per value to its bytes.
    Big { file: &'a [u8], refs: Arr<'a> },
}

impl<'a> Strs<'a> {
    fn open(file: &'a [u8], r: u64) -> R<Self> {
        let a = Arr::open(file, r)?;
        if !a.has_refs() {
            return if a.wtype == 1 { Ok(Strs::Short(a)) } else { bad("an enumerated string column is not supported") };
        }
        if a.context() {
            return Ok(Strs::Big { file, refs: a });
        }
        let (Some(o), Some(b)) = (a.ref_at(0)?, a.ref_at(1)?) else { return bad("a string leaf without offsets or bytes") };
        let nulls = if a.size >= 3 { a.ref_at(2)?.map(|n| Arr::open(file, n)).transpose()? } else { None };
        Ok(Strs::Medium { offs: Arr::open(file, o)?, blob: Arr::open(file, b)?, nulls })
    }

    fn len(&self) -> usize {
        match self {
            Strs::Short(a) => a.size,
            Strs::Medium { offs, .. } => offs.size,
            Strs::Big { refs, .. } => refs.size,
        }
    }

    /// The bytes of value `i`; `None` for a null.
    fn get(&self, i: usize) -> R<Option<&'a [u8]>> {
        match self {
            Strs::Short(a) => {
                a.check(i)?;
                let w = a.width;
                if w == 0 {
                    return Ok(Some(&[]));
                }
                let slot = &a.bytes[i * w..(i + 1) * w];
                let pad = usize::from(slot[w - 1]);
                match (w - 1).checked_sub(pad) {
                    Some(n) => Ok(Some(&slot[..n])),
                    None => Ok(None),
                }
            }
            Strs::Medium { offs, blob, nulls } => {
                if let Some(n) = nulls
                    && n.get(i)? != 0
                {
                    return Ok(None);
                }
                let end = usize::try_from(offs.get(i)?).map_err(|_| RealmError("negative string offset".into()))?;
                let begin = if i == 0 { 0 } else { usize::try_from(offs.get(i - 1)?).map_err(|_| RealmError("negative string offset".into()))? };
                let Some(raw) = blob.bytes.get(begin..end) else { return bad("string offsets leave the blob") };
                Ok(raw.split_last().map(|(_, s)| s))
            }
            Strs::Big { file, refs } => {
                let Some(r) = refs.ref_at(i)? else { return Ok(None) };
                let b = Arr::open(file, r)?;
                if b.context() {
                    return bad("a string stored in several blobs is not supported");
                }
                Ok(b.bytes.split_last().map(|(_, s)| s))
            }
        }
    }

    /// Value `i` as text; a null is the empty string (lazer's library never has one in the fields read here).
    fn string(&self, i: usize) -> R<String> {
        Ok(self.get(i)?.map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default())
    }
}

/// The leaves of a B+tree (a list of one object, or any column's tree) in order.
fn bptree_leaves<'a>(file: &'a [u8], root: u64, out: &mut Vec<Arr<'a>>, depth: usize) -> R<()> {
    if depth > MAX_DEPTH {
        return bad("B+tree is too deep");
    }
    let a = Arr::open(file, root)?;
    if !a.inner() {
        out.push(a);
        return Ok(());
    }
    // [0] offsets (or a tagged element count), [1..size-1) children, last: tagged tree size.
    if a.size < 3 {
        return bad("inner B+tree node without children");
    }
    for i in 1..a.size - 1 {
        let Some(c) = a.ref_at(i)? else { return bad("null child in a B+tree") };
        bptree_leaves(file, c, out, depth + 1)?;
    }
    Ok(())
}

/// All values of a list of links (`BPlusTree<ObjKey>`): raw object keys.
fn list_keys(file: &[u8], root: Option<u64>) -> R<Vec<i64>> {
    let Some(root) = root else { return Ok(Vec::new()) };
    let mut leaves = Vec::new();
    bptree_leaves(file, root, &mut leaves, 0)?;
    let mut out = Vec::new();
    for l in leaves {
        for i in 0..l.size {
            out.push(l.get(i)?);
        }
    }
    Ok(out)
}

/// All values of a list of strings.
fn list_strings(file: &[u8], root: Option<u64>) -> R<Vec<String>> {
    let Some(root) = root else { return Ok(Vec::new()) };
    let mut refs = Vec::new();
    collect_leaf_refs(file, root, &mut refs, 0)?;
    let mut out = Vec::new();
    for r in refs {
        let s = Strs::open(file, r)?;
        for i in 0..s.len() {
            out.push(s.string(i)?);
        }
    }
    Ok(out)
}

fn collect_leaf_refs(file: &[u8], root: u64, out: &mut Vec<u64>, depth: usize) -> R<()> {
    if depth > MAX_DEPTH {
        return bad("B+tree is too deep");
    }
    let a = Arr::open(file, root)?;
    if !a.inner() {
        out.push(root);
        return Ok(());
    }
    for i in 1..a.size.saturating_sub(1) {
        let Some(c) = a.ref_at(i)? else { return bad("null child in a B+tree") };
        collect_leaf_refs(file, c, out, depth + 1)?;
    }
    Ok(())
}

/// A column of a table: its slot in a cluster, its type and attributes.
#[derive(Clone, Copy, Debug)]
struct Col {
    slot: usize,
    ty: u16,
    attr: u64,
}

/// One leaf cluster of a table's object tree.
#[derive(Clone, Copy)]
struct Leaf<'a> {
    arr: Arr<'a>,
    rows: usize,
    keys: Option<Arr<'a>>,
    offset: i64,
}

impl Leaf<'_> {
    fn key(&self, row: usize) -> R<i64> {
        let k = match &self.keys {
            Some(k) => i64::try_from(k.uget(row)?).map_err(|_| RealmError("object key out of range".into()))?,
            None => row as i64,
        };
        Ok(k.wrapping_add(self.offset))
    }
}

struct Table<'a> {
    file: &'a [u8],
    name: String,
    cols: Vec<(String, Col)>,
    leaves: Vec<Leaf<'a>>,
}

/// Object key to (leaf, row) of one table.
struct KeyIndex {
    keys: Vec<i64>,
    at: Vec<(u32, u32)>,
}

impl KeyIndex {
    fn find(&self, key: i64) -> Option<(usize, usize)> {
        let i = self.keys.binary_search(&key).ok()?;
        let (l, r) = self.at[i];
        Some((l as usize, r as usize))
    }
}

impl<'a> Table<'a> {
    fn open(file: &'a [u8], top_ref: u64, name: &str) -> R<Self> {
        let top = Arr::open(file, top_ref)?;
        let ctx = |e: RealmError| RealmError(format!("table {name}: {e}"));
        let spec = Arr::open(file, top.ref_at(0).map_err(ctx)?.ok_or_else(|| ctx(RealmError("no spec".into())))?).map_err(ctx)?;
        let part = |i: usize| -> R<u64> { spec.ref_at(i)?.ok_or_else(|| RealmError(format!("spec slot {i} is empty"))) };
        let types = Arr::open(file, part(0).map_err(ctx)?).map_err(ctx)?;
        let names = Strs::open(file, part(1).map_err(ctx)?).map_err(ctx)?;
        let attrs = Arr::open(file, part(2).map_err(ctx)?).map_err(ctx)?;
        let keys = Arr::open(file, part(5).map_err(ctx)?).map_err(ctx)?;
        let mut cols = Vec::with_capacity(names.len());
        // Backlink columns come last in the spec and have no name.
        for i in 0..names.len().min(types.size) {
            let n = names.string(i).map_err(ctx)?;
            let slot = (keys.get(i).map_err(ctx)? as u64 & 0xFFFF) as usize;
            let ty = (types.get(i).map_err(ctx)? & 0xFFFF) as u16;
            let attr = attrs.get(i).map_err(ctx)? as u64;
            cols.push((n, Col { slot, ty, attr }));
        }
        let mut leaves = Vec::new();
        if let Some(root) = top.ref_at(2).map_err(ctx)? {
            collect_clusters(file, root, 0, &mut leaves, 0).map_err(ctx)?;
        }
        Ok(Self { file, name: name.to_string(), cols, leaves })
    }

    fn rows(&self) -> usize {
        self.leaves.iter().map(|l| l.rows).sum()
    }

    /// The column called `name`, checked to have type `ty`, to be a list or not and (when given) nullable or not.
    fn col(&self, name: &str, ty: u16, list: bool, nullable: Option<bool>) -> R<Col> {
        let Some((_, c)) = self.cols.iter().find(|(n, _)| n == name) else { return bad(format!("table {} has no column {name} (it has {})", self.name, self.cols.iter().map(|(n, c)| format!("{n}:{}", c.ty)).collect::<Vec<_>>().join(", "))) };
        let is_list = c.attr & A_LIST != 0;
        if c.ty != ty || is_list != list || nullable.is_some_and(|n| n != (c.attr & A_NULLABLE != 0)) {
            return bad(format!("column {}.{name} is type {} attributes {}, not what the reader expects", self.name, c.ty, c.attr));
        }
        Ok(*c)
    }

    /// The array of column `c` in leaf `leaf` (one element per object).
    fn cell(&self, leaf: usize, c: Col) -> R<Arr<'a>> {
        let l = &self.leaves[leaf];
        let r = l.arr.ref_at(c.slot + 1)?.ok_or_else(|| RealmError(format!("table {}: column slot {} is empty", self.name, c.slot)))?;
        Arr::open(self.file, r)
    }

    fn strings(&self, leaf: usize, c: Col) -> R<Strs<'a>> {
        let l = &self.leaves[leaf];
        let r = l.arr.ref_at(c.slot + 1)?.ok_or_else(|| RealmError(format!("table {}: column slot {} is empty", self.name, c.slot)))?;
        Strs::open(self.file, r)
    }

    fn key_index(&self) -> R<KeyIndex> {
        let n = self.rows();
        let mut keys = Vec::with_capacity(n);
        let mut at = Vec::with_capacity(n);
        for (li, l) in self.leaves.iter().enumerate() {
            for row in 0..l.rows {
                keys.push(l.key(row)?);
                at.push((li as u32, row as u32));
            }
        }
        if !keys.is_sorted() {
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by_key(|&i| keys[i]);
            keys = order.iter().map(|&i| keys[i]).collect();
            at = order.iter().map(|&i| at[i]).collect();
        }
        Ok(KeyIndex { keys, at })
    }

    /// Target of a link at (leaf, row) of `c`: an object key, `None` for a null link.
    fn link(&self, leaf: usize, c: Col, row: usize) -> R<Option<i64>> {
        let v = self.cell(leaf, c)?.get(row)?;
        Ok((v != 0).then(|| v - 1))
    }

    /// The tree ref of a list at (leaf, row) of `c`.
    fn list_root(&self, leaf: usize, c: Col, row: usize) -> R<Option<u64>> {
        self.cell(leaf, c)?.ref_at(row)
    }
}

/// Leaf clusters under `root`, in key order, with the key offset of each.
fn collect_clusters<'a>(file: &'a [u8], root: u64, offset: i64, out: &mut Vec<Leaf<'a>>, depth: usize) -> R<()> {
    if depth > MAX_DEPTH {
        return bad("cluster tree is too deep");
    }
    let a = Arr::open(file, root)?;
    if a.inner() {
        if a.size < 3 {
            return bad("inner cluster node without children");
        }
        let tree_depth = a.tagged(1)?;
        let shift = u32::try_from(tree_depth.checked_mul(8).filter(|s| (0..62).contains(s)).ok_or_else(|| RealmError("cluster depth".into()))?).unwrap();
        let first = a.get(0)?;
        let keys = if first & 1 == 0 && first != 0 { Some(Arr::open(file, first as u64)?) } else { None };
        for i in 0..a.size - 3 {
            let Some(child) = a.ref_at(3 + i)? else { return bad("null child in the cluster tree") };
            let rel = match &keys {
                Some(k) => i64::try_from(k.uget(i)?).map_err(|_| RealmError("key offset out of range".into()))?,
                None => (i as i64) << shift,
            };
            collect_clusters(file, child, offset.wrapping_add(rel), out, depth + 1)?;
        }
        return Ok(());
    }
    if a.size == 0 {
        return bad("empty cluster node");
    }
    let first = a.get(0)?;
    let (rows, keys) = if first & 1 != 0 {
        (usize::try_from(first >> 1).map_err(|_| RealmError("object count".into()))?, None)
    } else if first == 0 {
        (0, None)
    } else {
        let k = Arr::open(file, first as u64)?;
        (k.size, Some(k))
    };
    if rows > file.len() {
        return bad("a cluster claims more objects than the file has bytes");
    }
    out.push(Leaf { arr: a, rows, keys, offset });
    Ok(())
}

/// An open file: the group's tables by name.
pub(crate) struct Db<'a> {
    file: &'a [u8],
    tables: HashMap<String, u64>,
}

impl<'a> Db<'a> {
    pub(crate) fn open(file: &'a [u8]) -> R<Self> {
        let head = file.get(..24).ok_or_else(|| RealmError("file is shorter than a Realm header".into()))?;
        if &head[16..20] != b"T-DB" {
            return bad("not a Realm file (no T-DB mnemonic)");
        }
        let slot = usize::from(head[23] & 1);
        let format = head[20 + slot];
        if !FORMATS.contains(&format) {
            return bad(format!("Realm file format {format} is not supported (read: {}..={})", FORMATS.start(), FORMATS.end()));
        }
        let mut top = u64::from_le_bytes(head[slot * 8..slot * 8 + 8].try_into().unwrap());
        if top == u64::MAX {
            // Streaming form: the top ref is in the footer.
            let n = file.len();
            if n < 40 {
                return bad("streaming-form file without a footer");
            }
            let foot = &file[n - 16..];
            if u64::from_le_bytes(foot[8..16].try_into().unwrap()) != 0x3034_1252_37E5_26C8 {
                return bad("streaming-form file with a bad footer");
            }
            top = u64::from_le_bytes(foot[..8].try_into().unwrap());
        }
        let top = Arr::open(file, top)?;
        let (Some(names), Some(refs)) = (top.ref_at(0)?, top.ref_at(1)?) else { return bad("group has no table list") };
        let names = Strs::open(file, names)?;
        let refs = Arr::open(file, refs)?;
        let mut tables = HashMap::new();
        for i in 0..names.len().min(refs.size) {
            let v = refs.get(i)? as u64;
            if v & 1 == 0 && v != 0 {
                tables.insert(names.string(i)?, v);
            }
        }
        Ok(Self { file, tables })
    }

    fn table(&self, name: &str) -> R<Table<'a>> {
        let r = self.tables.get(name).ok_or_else(|| RealmError(format!("no table {name}")))?;
        Table::open(self.file, *r, name)
    }
}

/// What the library needs from `client.realm`: the same content as the index file.
pub(crate) struct Library {
    pub sets: Vec<BeatmapSet>,
    pub collections: Vec<Collection>,
    pub themed: Vec<crate::ThemedSet>,
}

/// `Realms` `DateTimeOffset.ToUnixTimeMilliseconds` of a timestamp (seconds and nanoseconds).
fn unix_ms(secs: i64, nanos: i64) -> i64 {
    secs.wrapping_mul(1000).wrapping_add(nanos / 1_000_000)
}

/// Reads one timestamp column cell: `None` for a null.
fn timestamp(t: &Arr<'_>, file: &[u8], row: usize) -> R<Option<i64>> {
    let (Some(s), Some(n)) = (t.ref_at(0)?, t.ref_at(1)?) else { return bad("a timestamp leaf without seconds or nanoseconds") };
    let secs = Arr::open(file, s)?;
    let nanos = Arr::open(file, n)?;
    // ArrayIntNull: element 0 is the value that stands for null, values start at 1.
    let null = secs.get(0)?;
    let v = secs.get(row + 1)?;
    if v == null {
        return Ok(None);
    }
    Ok(Some(unix_ms(v, nanos.get(row)?)))
}

/// Reads the library from the bytes of a `client.realm`.
///
/// lazer: LibraryIndexCommand.cs build (tools/lazer-oracle): delete-pending sets and sets without an osu!standard
/// difficulty (ruleset `OnlineID` 0) are left out; title, artist and creator are the first osu!standard difficulty's.
pub(crate) fn read(file: &[u8]) -> R<Library> {
    let db = Db::open(file)?;
    let sets_t = db.table("class_BeatmapSet")?;
    let maps_t = db.table("class_Beatmap")?;
    let meta_t = db.table("class_BeatmapMetadata")?;
    let diff_t = db.table("class_BeatmapDifficulty")?;
    let user_t = db.table("class_RealmUser")?;
    let ruleset_t = db.table("class_Ruleset")?;
    let usage_t = db.table("class_RealmNamedFileUsage")?;
    let file_t = db.table("class_File")?;

    let s_online = sets_t.col("OnlineID", T_INT, false, Some(false))?;
    let s_added = sets_t.col("DateAdded", T_TIMESTAMP, false, None)?;
    let s_maps = sets_t.col("Beatmaps", T_LINK, true, None)?;
    let s_files = sets_t.col("Files", T_LINK, true, None)?;
    let s_pending = sets_t.col("DeletePending", T_BOOL, false, Some(false))?;
    // lazer: `BeatmapSetInfo.Protected` (the intro's beatmaps) and `Hash` (the archive's); a file older than the columns has neither
    let s_protected = sets_t.col("Protected", T_BOOL, false, Some(false)).ok();
    let s_hash = sets_t.col("Hash", T_STRING, false, None).ok();

    let m_name = maps_t.col("DifficultyName", T_STRING, false, None)?;
    let m_ruleset = maps_t.col("Ruleset", T_LINK, false, None)?;
    let m_meta = maps_t.col("Metadata", T_LINK, false, None)?;
    let m_length = maps_t.col("Length", T_DOUBLE, false, Some(false))?;
    let m_bpm = maps_t.col("BPM", T_DOUBLE, false, Some(false))?;
    let m_hash = maps_t.col("Hash", T_STRING, false, None)?;
    let m_stars = maps_t.col("StarRating", T_DOUBLE, false, Some(false))?;
    let m_md5 = maps_t.col("MD5Hash", T_STRING, false, None)?;
    let m_played = maps_t.col("LastPlayed", T_TIMESTAMP, false, Some(true))?;
    let m_diff = maps_t.col("Difficulty", T_LINK, false, None)?;
    // lazer: BeatmapDifficulty (an embedded object, one per beatmap)
    let b_hp = diff_t.col("DrainRate", T_FLOAT, false, Some(false))?;
    let b_cs = diff_t.col("CircleSize", T_FLOAT, false, Some(false))?;
    let b_od = diff_t.col("OverallDifficulty", T_FLOAT, false, Some(false))?;
    let b_ar = diff_t.col("ApproachRate", T_FLOAT, false, Some(false))?;

    let d_title = meta_t.col("Title", T_STRING, false, None)?;
    let d_artist = meta_t.col("Artist", T_STRING, false, None)?;
    // lazer: BeatmapMetadata `TitleUnicode`/`ArtistUnicode` (Realm column names are the property names);
    // a database older than the columns has neither, and then there is no distinct original to read.
    let d_title_unicode = meta_t.col("TitleUnicode", T_STRING, false, None).ok();
    let d_artist_unicode = meta_t.col("ArtistUnicode", T_STRING, false, None).ok();
    let d_author = meta_t.col("Author", T_LINK, false, None)?;
    let d_preview = meta_t.col("PreviewTime", T_INT, false, Some(false))?;
    let d_audio = meta_t.col("AudioFile", T_STRING, false, None)?;
    // lazer: BeatmapMetadata `Source`, `Tags` and `UserTags` (a list of strings; a file older than the column has none)
    let d_source = meta_t.col("Source", T_STRING, false, None)?;
    let d_tags = meta_t.col("Tags", T_STRING, false, None)?;
    let d_user_tags = meta_t.col("UserTags", T_STRING, true, None).ok();
    let d_bg = meta_t.col("BackgroundFile", T_STRING, false, None)?;

    let u_name = user_t.col("Username", T_STRING, false, None)?;
    let r_online = ruleset_t.col("OnlineID", T_INT, false, Some(false))?;
    let f_name = usage_t.col("Filename", T_STRING, false, None)?;
    let f_file = usage_t.col("File", T_LINK, false, None)?;
    let h_hash = file_t.col("Hash", T_STRING, false, None)?;

    // Small tables first: ruleset key to OnlineID.
    let ruleset_idx = ruleset_t.key_index()?;
    let mut ruleset_online: HashMap<i64, i64> = HashMap::new();
    for (&k, &(l, r)) in ruleset_idx.keys.iter().zip(&ruleset_idx.at) {
        ruleset_online.insert(k, ruleset_t.cell(l as usize, r_online)?.get(r as usize)?);
    }
    let maps_idx = maps_t.key_index()?;
    let meta_idx = meta_t.key_index()?;
    let diff_idx = diff_t.key_index()?;
    let user_idx = user_t.key_index()?;
    let usage_idx = usage_t.key_index()?;
    let file_idx = file_t.key_index()?;

    let missing = |t: &str, k: i64| RealmError(format!("a link points to a missing {t} object (key {k})"));

    let mut sets = Vec::with_capacity(sets_t.rows());
    let mut themed = Vec::new();
    for li in 0..sets_t.leaves.len() {
        let leaf = sets_t.leaves[li];
        let pending = sets_t.cell(li, s_pending)?;
        let online = sets_t.cell(li, s_online)?;
        let added = sets_t.cell(li, s_added)?;
        for row in 0..leaf.rows {
            if pending.get(row)? != 0 {
                continue;
            }
            // Difficulties first: a set with no osu!standard one is skipped before its files are read.
            let mut title: Option<String> = None;
            let mut title_unicode: Option<String> = None;
            let mut artist: Option<String> = None;
            let mut artist_unicode: Option<String> = None;
            let mut creator: Option<String> = None;
            let mut tags = String::new();
            let mut song_source = String::new();
            let mut user_tags: Vec<String> = Vec::new();
            let mut diffs = Vec::new();
            let mut hashes = Vec::new();
            for key in list_keys(file, sets_t.list_root(li, s_maps, row)?)? {
                let (ml, mr) = maps_idx.find(key).ok_or_else(|| missing("Beatmap", key))?;
                let Some(rk) = maps_t.link(ml, m_ruleset, mr)? else { return bad("a beatmap without a ruleset") };
                let ruleset_online = ruleset_online.get(&rk).ok_or_else(|| missing("Ruleset", rk))?;
                if *ruleset_online != 0 {
                    continue;
                }
                let Some(mk) = maps_t.link(ml, m_meta, mr)? else { return bad("a beatmap without metadata") };
                let (dl, dr) = meta_idx.find(mk).ok_or_else(|| missing("BeatmapMetadata", mk))?;
                if title.is_none() {
                    tags = meta_t.strings(dl, d_tags)?.string(dr)?;
                    song_source = meta_t.strings(dl, d_source)?.string(dr)?;
                    if let Some(c) = d_user_tags {
                        user_tags = list_strings(file, meta_t.list_root(dl, c, dr)?)?;
                    }
                    title = Some(meta_t.strings(dl, d_title)?.string(dr)?);
                    title_unicode = Some(match d_title_unicode {
                        Some(c) => meta_t.strings(dl, c)?.string(dr)?,
                        None => String::new(),
                    });
                }
                if artist.is_none() {
                    artist = Some(meta_t.strings(dl, d_artist)?.string(dr)?);
                    artist_unicode = Some(match d_artist_unicode {
                        Some(c) => meta_t.strings(dl, c)?.string(dr)?,
                        None => String::new(),
                    });
                }
                if creator.is_none() {
                    creator = Some(match meta_t.link(dl, d_author, dr)? {
                        Some(uk) => {
                            let (ul, ur) = user_idx.find(uk).ok_or_else(|| missing("RealmUser", uk))?;
                            user_t.strings(ul, u_name)?.string(ur)?
                        }
                        None => String::new(),
                    });
                }
                let Some(bk) = maps_t.link(ml, m_diff, mr)? else { return bad("a beatmap without a difficulty object") };
                let (bl, br) = diff_idx.find(bk).ok_or_else(|| missing("BeatmapDifficulty", bk))?;
                let stars = maps_t.cell(ml, m_stars)?.f64(mr)?;
                let played = timestamp(&maps_t.cell(ml, m_played)?, file, mr)?;
                diffs.push(Difficulty {
                    name: maps_t.strings(ml, m_name)?.string(mr)?.into(),
                    audio_file: meta_t.strings(dl, d_audio)?.string(dr)?.into(),
                    background_file: meta_t.strings(dl, d_bg)?.string(dr)?.into(),
                    length_ms: maps_t.cell(ml, m_length)?.f64(mr)?,
                    bpm: maps_t.cell(ml, m_bpm)?.f64(mr)?,
                    star_rating: (stars >= 0.0).then_some(stars),
                    md5: Some(maps_t.strings(ml, m_md5)?.string(mr)?.into()),
                    last_played_ms: played,
                    preview_time_ms: Some(meta_t.cell(dl, d_preview)?.get(dr)?),
                    approach_rate: diff_t.cell(bl, b_ar)?.f32(br)?,
                    circle_size: diff_t.cell(bl, b_cs)?.f32(br)?,
                    overall_difficulty: diff_t.cell(bl, b_od)?.f32(br)?,
                    drain_rate: diff_t.cell(bl, b_hp)?.f32(br)?,
                    rare: None,
                });
                hashes.push(maps_t.strings(ml, m_hash)?.string(mr)?);
            }
            if diffs.is_empty() {
                continue;
            }
            let mut blob = String::new();
            for key in list_keys(file, sets_t.list_root(li, s_files, row)?)? {
                let (ul, ur) = usage_idx.find(key).ok_or_else(|| missing("RealmNamedFileUsage", key))?;
                let name = usage_t.strings(ul, f_name)?.string(ur)?;
                let Some(fk) = usage_t.link(ul, f_file, ur)? else { return bad("a file usage without a file") };
                let (hl, hr) = file_idx.find(fk).ok_or_else(|| missing("File", fk))?;
                let hash = file_t.strings(hl, h_hash)?.string(hr)?;
                if name.contains('\0') || hash.contains('\0') {
                    return bad("a NUL in a file name or hash");
                }
                blob.push_str(&name);
                blob.push('\0');
                blob.push_str(&hash);
                blob.push('\0');
            }
            let online_id = online.get(row)?;
            let title = title.unwrap_or_default();
            let artist = artist.unwrap_or_default();
            let info = SongSet {
                title_unicode: crate::distinct_unicode(title_unicode.unwrap_or_default(), &title).into(),
                title: title.into(),
                artist_unicode: crate::distinct_unicode(artist_unicode.unwrap_or_default(), &artist).into(),
                artist: artist.into(),
                creator: creator.unwrap_or_default().into(),
                online_id: u64::try_from(online_id).ok().filter(|&i| i > 0),
                date_added_ms: timestamp(&added, file, row)?,
                tags: tags.into(),
                song_source: song_source.into(),
                user_tags,
                difficulties: diffs.into(),
            };
            let set = BeatmapSet { info: info.into(), source: Source::Lazer, files: SetFiles::Lazer(LazerFiles::from_blob(&blob)), osu_files: hashes.iter().collect() };
            // lazer: `usableBeatmapSets` is `!DeletePending && !Protected`: the intro's sets are kept apart, found by their hash
            let protected = match s_protected {
                Some(c) => sets_t.cell(li, c)?.get(row)? != 0,
                None => false,
            };
            if protected {
                let hash = match s_hash {
                    Some(c) => sets_t.strings(li, c)?.string(row)?,
                    None => String::new(),
                };
                themed.push(crate::ThemedSet { hash, set });
            } else {
                sets.push(set);
            }
        }
    }

    let mut collections = Vec::new();
    if db.tables.contains_key("class_BeatmapCollection") {
        let ct = db.table("class_BeatmapCollection")?;
        let c_id = ct.col("ID", T_UUID, false, None)?;
        let c_name = ct.col("Name", T_STRING, false, None)?;
        let c_md5 = ct.col("BeatmapMD5Hashes", T_STRING, true, None)?;
        for li in 0..ct.leaves.len() {
            let ids = ct.cell(li, c_id)?;
            let names = ct.strings(li, c_name)?;
            for row in 0..ct.leaves[li].rows {
                collections.push(Collection {
                    id: uuid_text(&ids, row)?,
                    name: names.string(row)?,
                    md5s: list_strings(file, ct.list_root(li, c_md5, row)?)?,
                });
            }
        }
    }
    Ok(Library { sets, collections, themed })
}

/// Column type of a `Guid` (`ColumnType::Type::UUID`).
const T_UUID: u16 = 17;

/// The text of the UUID in `row` of an `ID` column (`Guid.ToString()`: lowercase, 8-4-4-4-12).
///
/// The column's leaf is one byte array in groups of eight objects: a flag byte (a null bit per object, all clear here),
/// then 16 bytes per object in RFC 4122 order (the database says `dotnet_guid_representation_fixed`). So object `r`
/// starts at byte `r / 8 + 1 + 16 r` and a leaf of `n` objects is `n.div_ceil(8) + 16 n` bytes. PROVEN against the
/// oracle's skin ids, see the tests in `lazer_data.rs`. A set null bit is an error: skin ids are never null.
fn uuid_text(a: &Arr<'_>, row: usize) -> R<String> {
    // The flag byte of a group of eight objects is followed by their 8 * 16 bytes.
    let flags = a.bytes.get(row / 8 * 129).copied();
    if flags.is_none_or(|f| f >> (row % 8) & 1 != 0) {
        return bad("a UUID column leaf has a null or missing id where one is expected");
    }
    let at = row / 8 + 1 + row * 16;
    let Some(b) = a.bytes.get(at..at + 16).filter(|_| a.wtype == 1 && a.width == 1) else {
        return bad("a UUID column leaf is not a byte array holding every object's id");
    };
    let mut s = String::with_capacity(36);
    for (i, byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s.push_str(&format!("{byte:02x}"));
    }
    Ok(s)
}

/// One skin of the database.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SkinRow {
    pub id: String,
    pub name: String,
    pub creator: String,
    pub protected: bool,
    pub delete_pending: bool,
    pub instantiation: String,
    /// File name in the skin (may contain `/`) and the file's sha256, in list order.
    pub files: Vec<(String, String)>,
}

/// Every skin of `client.realm`, in object-key order.
///
/// Skin names in the same object-key order as the full index.
pub(crate) fn read_skin_names(file: &[u8]) -> R<Vec<String>> {
    let db = Db::open(file)?;
    let skins = db.table("class_Skin")?;
    let name = skins.col("Name", T_STRING, false, None)?;
    let mut out = Vec::with_capacity(skins.rows());
    for (i, leaf) in skins.leaves.iter().enumerate() {
        let names = skins.strings(i, name)?;
        for row in 0..leaf.rows {
            out.push(names.string(row)?);
        }
    }
    Ok(out)
}

/// lazer: SkinIndexCommand.cs build (tools/lazer-oracle): `Skin` rows with `ID`, `Name`, `Creator`, `Protected`,
/// `DeletePending`, `InstantiationInfo` and the `Files` list of `RealmNamedFileUsage` (`Filename`, `File.Hash`).
pub(crate) fn read_skins(file: &[u8]) -> R<Vec<SkinRow>> {
    let db = Db::open(file)?;
    let skins_t = db.table("class_Skin")?;
    let usage_t = db.table("class_RealmNamedFileUsage")?;
    let file_t = db.table("class_File")?;

    let k_id = skins_t.col("ID", T_UUID, false, None)?;
    let k_name = skins_t.col("Name", T_STRING, false, None)?;
    let k_creator = skins_t.col("Creator", T_STRING, false, None)?;
    let k_inst = skins_t.col("InstantiationInfo", T_STRING, false, None)?;
    let k_prot = skins_t.col("Protected", T_BOOL, false, None)?;
    let k_files = skins_t.col("Files", T_LINK, true, None)?;
    let k_pending = skins_t.col("DeletePending", T_BOOL, false, None)?;
    let f_name = usage_t.col("Filename", T_STRING, false, None)?;
    let f_file = usage_t.col("File", T_LINK, false, None)?;
    let h_hash = file_t.col("Hash", T_STRING, false, None)?;

    let usage_idx = usage_t.key_index()?;
    let file_idx = file_t.key_index()?;
    let missing = |t: &str, k: i64| RealmError(format!("a link points to a missing {t} object (key {k})"));

    let mut out = Vec::with_capacity(skins_t.rows());
    for li in 0..skins_t.leaves.len() {
        let ids = skins_t.cell(li, k_id)?;
        let names = skins_t.strings(li, k_name)?;
        let creators = skins_t.strings(li, k_creator)?;
        let insts = skins_t.strings(li, k_inst)?;
        let prot = skins_t.cell(li, k_prot)?;
        let pending = skins_t.cell(li, k_pending)?;
        for row in 0..skins_t.leaves[li].rows {
            let mut files = Vec::new();
            for key in list_keys(file, skins_t.list_root(li, k_files, row)?)? {
                let (ul, ur) = usage_idx.find(key).ok_or_else(|| missing("RealmNamedFileUsage", key))?;
                let name = usage_t.strings(ul, f_name)?.string(ur)?;
                let Some(fk) = usage_t.link(ul, f_file, ur)? else { return bad("a file usage without a file") };
                let (hl, hr) = file_idx.find(fk).ok_or_else(|| missing("File", fk))?;
                files.push((name, file_t.strings(hl, h_hash)?.string(hr)?));
            }
            out.push(SkinRow {
                id: uuid_text(&ids, row)?,
                name: names.string(row)?,
                creator: creators.string(row)?,
                protected: prot.get(row)? != 0,
                delete_pending: pending.get(row)? != 0,
                instantiation: insts.string(row)?,
                files,
            });
        }
    }
    Ok(out)
}

/// One score of the database.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScoreRow {
    /// `ScoreInfo.BeatmapInfo.MD5Hash` ("" when the link is missing)
    pub beatmap_md5: String,
    /// `ScoreInfo.Ruleset.OnlineID`
    pub ruleset: i64,
    pub total_score: i64,
    pub max_combo: i64,
    pub accuracy: f64,
    pub date_ms: Option<i64>,
    /// `ScoreInfo.User.Username`
    pub username: String,
    /// `ScoreInfo.Mods` (`ModsJson`, the `APIMod` list) and the statistics, as the JSON strings the database keeps
    pub mods_json: String,
    pub statistics_json: String,
    pub maximum_statistics_json: String,
    pub rank_int: i64,
    pub delete_pending: bool,
    /// `ScoreInfo.Hash`
    pub hash: String,
    /// File name and sha256 of the score's files (the `.osr` replay among them), in list order.
    pub files: Vec<(String, String)>,
}

/// Every score of `client.realm`, in object-key order.
///
/// lazer: ScoreInfo (osu.Game/Scoring/ScoreInfo.cs): `Files`, `Hash`, `DeletePending`, `TotalScore`, `MaxCombo`, `Accuracy`, `Date`, `User`,
/// `Mods` (`ModsJson`), `Statistics` (`StatisticsJson`), `MaximumStatistics` (`MaximumStatisticsJson`), `Rank`, `BeatmapInfo`, `Ruleset`.
// shortcut: `PP` and `ScoreInfo.OnlineID` are not read; the column names are the Realm property names of lazer 2026.1203.0.
pub(crate) fn read_scores(file: &[u8]) -> R<Vec<ScoreRow>> {
    let db = Db::open(file)?;
    if !db.tables.contains_key("class_Score") {
        return Ok(Vec::new());
    }
    let scores_t = db.table("class_Score")?;
    let maps_t = db.table("class_Beatmap")?;
    let user_t = db.table("class_RealmUser")?;
    let ruleset_t = db.table("class_Ruleset")?;
    let usage_t = db.table("class_RealmNamedFileUsage")?;
    let file_t = db.table("class_File")?;

    let c_map = scores_t.col("BeatmapInfo", T_LINK, false, None)?;
    let c_ruleset = scores_t.col("Ruleset", T_LINK, false, None)?;
    let c_files = scores_t.col("Files", T_LINK, true, None)?;
    let c_hash = scores_t.col("Hash", T_STRING, false, None)?;
    let c_pending = scores_t.col("DeletePending", T_BOOL, false, None)?;
    let c_total = scores_t.col("TotalScore", T_INT, false, None)?;
    let c_combo = scores_t.col("MaxCombo", T_INT, false, None)?;
    let c_acc = scores_t.col("Accuracy", T_DOUBLE, false, None)?;
    let c_date = scores_t.col("Date", T_TIMESTAMP, false, None)?;
    let c_user = scores_t.col("User", T_LINK, false, None)?;
    let c_mods = scores_t.col("Mods", T_STRING, false, None)?;
    let c_stats = scores_t.col("Statistics", T_STRING, false, None)?;
    let c_max = scores_t.col("MaximumStatistics", T_STRING, false, None)?;
    let c_rank = scores_t.col("Rank", T_INT, false, None)?;
    let m_md5 = maps_t.col("MD5Hash", T_STRING, false, None)?;
    let u_name = user_t.col("Username", T_STRING, false, None)?;
    let r_online = ruleset_t.col("OnlineID", T_INT, false, Some(false))?;
    let f_name = usage_t.col("Filename", T_STRING, false, None)?;
    let f_file = usage_t.col("File", T_LINK, false, None)?;
    let h_hash = file_t.col("Hash", T_STRING, false, None)?;

    let maps_idx = maps_t.key_index()?;
    let user_idx = user_t.key_index()?;
    let ruleset_idx = ruleset_t.key_index()?;
    let usage_idx = usage_t.key_index()?;
    let file_idx = file_t.key_index()?;
    let missing = |t: &str, k: i64| RealmError(format!("a link points to a missing {t} object (key {k})"));

    let mut out = Vec::with_capacity(scores_t.rows());
    for li in 0..scores_t.leaves.len() {
        let hashes = scores_t.strings(li, c_hash)?;
        let pending = scores_t.cell(li, c_pending)?;
        let totals = scores_t.cell(li, c_total)?;
        let combos = scores_t.cell(li, c_combo)?;
        let accs = scores_t.cell(li, c_acc)?;
        let dates = scores_t.cell(li, c_date)?;
        let mods = scores_t.strings(li, c_mods)?;
        let stats = scores_t.strings(li, c_stats)?;
        let maxes = scores_t.strings(li, c_max)?;
        let ranks = scores_t.cell(li, c_rank)?;
        for row in 0..scores_t.leaves[li].rows {
            let beatmap_md5 = match scores_t.link(li, c_map, row)? {
                Some(k) => {
                    let (ml, mr) = maps_idx.find(k).ok_or_else(|| missing("Beatmap", k))?;
                    maps_t.strings(ml, m_md5)?.string(mr)?
                }
                None => String::new(),
            };
            let ruleset = match scores_t.link(li, c_ruleset, row)? {
                Some(k) => {
                    let (rl, rr) = ruleset_idx.find(k).ok_or_else(|| missing("Ruleset", k))?;
                    ruleset_t.cell(rl, r_online)?.get(rr)?
                }
                None => -1,
            };
            let username = match scores_t.link(li, c_user, row)? {
                Some(k) => {
                    let (ul, ur) = user_idx.find(k).ok_or_else(|| missing("RealmUser", k))?;
                    user_t.strings(ul, u_name)?.string(ur)?
                }
                None => String::new(),
            };
            let mut files = Vec::new();
            for key in list_keys(file, scores_t.list_root(li, c_files, row)?)? {
                let (ul, ur) = usage_idx.find(key).ok_or_else(|| missing("RealmNamedFileUsage", key))?;
                let name = usage_t.strings(ul, f_name)?.string(ur)?;
                let Some(fk) = usage_t.link(ul, f_file, ur)? else { return bad("a file usage without a file") };
                let (hl, hr) = file_idx.find(fk).ok_or_else(|| missing("File", fk))?;
                files.push((name, file_t.strings(hl, h_hash)?.string(hr)?));
            }
            out.push(ScoreRow {
                beatmap_md5,
                ruleset,
                total_score: totals.get(row)?,
                max_combo: combos.get(row)?,
                accuracy: accs.f64(row)?,
                date_ms: timestamp(&dates, file, row)?,
                username,
                mods_json: mods.string(row)?,
                statistics_json: stats.string(row)?,
                maximum_statistics_json: maxes.string(row)?,
                rank_int: ranks.get(row)?,
                delete_pending: pending.get(row)? != 0,
                hash: hashes.string(row)?,
                files,
            });
        }
    }
    Ok(out)
}

/// One mod preset of the database (`ModPreset`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ModPresetRow {
    pub name: String,
    pub description: String,
    /// the ruleset's `ShortName` (`osu` for osu!standard)
    pub ruleset: String,
    /// `ModsJson` (the `Mods` column): a JSON list of `APIMod`
    pub mods_json: String,
    pub delete_pending: bool,
}

/// Every mod preset of `client.realm` (none when the database has no `ModPreset` table yet).
///
/// lazer: osu.Game/Rulesets/Mods/ModPreset.cs
pub(crate) fn read_mod_presets(file: &[u8]) -> R<Vec<ModPresetRow>> {
    let db = Db::open(file)?;
    if !db.tables.contains_key("class_ModPreset") {
        return Ok(Vec::new());
    }
    let presets_t = db.table("class_ModPreset")?;
    let rulesets_t = db.table("class_Ruleset")?;
    let k_name = presets_t.col("Name", T_STRING, false, None)?;
    let k_desc = presets_t.col("Description", T_STRING, false, None)?;
    let k_mods = presets_t.col("Mods", T_STRING, false, None)?;
    let k_ruleset = presets_t.col("Ruleset", T_LINK, false, None)?;
    let k_pending = presets_t.col("DeletePending", T_BOOL, false, None)?;
    let r_short = rulesets_t.col("ShortName", T_STRING, false, None)?;
    let ruleset_idx = rulesets_t.key_index()?;

    let mut out = Vec::with_capacity(presets_t.rows());
    for li in 0..presets_t.leaves.len() {
        let names = presets_t.strings(li, k_name)?;
        let descs = presets_t.strings(li, k_desc)?;
        let mods = presets_t.strings(li, k_mods)?;
        let pending = presets_t.cell(li, k_pending)?;
        for row in 0..presets_t.leaves[li].rows {
            let ruleset = match presets_t.link(li, k_ruleset, row)? {
                Some(key) => {
                    let (rl, rr) = ruleset_idx.find(key).ok_or_else(|| RealmError(format!("a mod preset points to a missing ruleset (key {key})")))?;
                    rulesets_t.strings(rl, r_short)?.string(rr)?
                }
                None => String::new(),
            };
            out.push(ModPresetRow { name: names.string(row)?, description: descs.string(row)?, ruleset, mods_json: mods.string(row)?, delete_pending: pending.get(row)? != 0 });
        }
    }
    Ok(out)
}

/// The timing settings kept per difficulty in `client.realm`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct OffsetRows {
    /// Difficulties in the sets' `Beatmaps` lists (all rulesets, delete-pending sets included).
    pub beatmap_count: usize,
    /// Of those, the ones with a `UserSettings` object.
    pub with_user_settings: usize,
    /// Whether the set table has an `OnlineOffset` column (lazer 2026.1203.0 has none).
    pub online_available: bool,
    /// Difficulty md5 to `UserSettings.Offset`, non-zero only.
    pub user: std::collections::BTreeMap<String, f64>,
    /// Difficulty md5 to its set's `OnlineOffset`, non-zero only.
    pub online: std::collections::BTreeMap<String, f64>,
}

/// The per-difficulty offsets of `client.realm`.
///
/// lazer: OffsetsCommand.cs build (tools/lazer-oracle): every set (also delete-pending ones) and every difficulty in
/// its `Beatmaps` list; the later of two difficulties with the same md5 wins, and a zero never replaces a value.
// shortcut: the `OnlineOffset` column is read when a database has one but no database here does, so that part is
// unproven; check it against the oracle when a lazer version brings the column back.
pub(crate) fn read_offsets(file: &[u8]) -> R<OffsetRows> {
    let db = Db::open(file)?;
    let sets_t = db.table("class_BeatmapSet")?;
    let maps_t = db.table("class_Beatmap")?;
    let settings_t = db.table("class_BeatmapUserSettings")?;

    let s_maps = sets_t.col("Beatmaps", T_LINK, true, None)?;
    let s_online = sets_t.cols.iter().any(|(n, _)| n == "OnlineOffset").then(|| sets_t.col("OnlineOffset", T_INT, false, None)).transpose()?;
    let m_md5 = maps_t.col("MD5Hash", T_STRING, false, None)?;
    let m_settings = maps_t.col("UserSettings", T_LINK, false, None)?;
    let u_offset = settings_t.col("Offset", T_DOUBLE, false, None)?;

    let maps_idx = maps_t.key_index()?;
    let settings_idx = settings_t.key_index()?;
    let missing = |t: &str, k: i64| RealmError(format!("a link points to a missing {t} object (key {k})"));

    let mut out = OffsetRows { online_available: s_online.is_some(), ..OffsetRows::default() };
    for li in 0..sets_t.leaves.len() {
        let online = s_online.map(|c| sets_t.cell(li, c)).transpose()?;
        for row in 0..sets_t.leaves[li].rows {
            let online_offset = match &online {
                Some(a) => a.get(row)? as f64,
                None => 0.0,
            };
            for key in list_keys(file, sets_t.list_root(li, s_maps, row)?)? {
                out.beatmap_count += 1;
                let (ml, mr) = maps_idx.find(key).ok_or_else(|| missing("Beatmap", key))?;
                let md5 = maps_t.strings(ml, m_md5)?.string(mr)?;
                let mut offset = 0.0;
                if let Some(sk) = maps_t.link(ml, m_settings, mr)? {
                    out.with_user_settings += 1;
                    let (sl, sr) = settings_idx.find(sk).ok_or_else(|| missing("BeatmapUserSettings", sk))?;
                    offset = settings_t.cell(sl, u_offset)?.f64(sr)?;
                }
                if offset != 0.0 {
                    out.user.insert(md5.clone(), offset);
                }
                if online_offset != 0.0 {
                    out.online.insert(md5, online_offset);
                }
            }
        }
    }
    Ok(out)
}
