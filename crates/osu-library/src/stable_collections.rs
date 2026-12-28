//! lazer: osu.Game/Database/LegacyCollectionImporter.cs (readCollections, importCollections), osu.Game/IO/Legacy/SerializationReader.cs (ReadString)
//!
//! The user's osu! stable `collection.db`: named collections of beatmap md5 hashes, read in place and never written.
//!
//! Format (little endian throughout): an int32 version (ignored), an int32 collection count, then per collection a
//! legacy string name, an int32 map count and that many legacy string md5 hashes.

use crate::LibraryError;
use std::path::Path;

/// One collection of osu!stable's `collection.db`: its name and the md5 hex hash of each difficulty in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StableCollection {
    pub name: String,
    pub md5s: Vec<String>,
}

/// The collections of the stable `collection.db` at `path`, opened for reading only.
///
/// A missing file is `Ok(vec![])`: lazer's `GetAvailableCount` returns 0 and `ImportFromStorage` does nothing when
/// `collection.db` does not exist (`LegacyCollectionImporter.cs:31-53`). Any other failure to open or read the file is
/// a [`LibraryError::Io`]. Malformed content is not an error here; see [`parse_stable_collections`].
pub fn read_stable_collections(path: &Path) -> Result<Vec<StableCollection>, LibraryError> {
    match std::fs::read(path) {
        Ok(bytes) => parse_stable_collections(&bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(LibraryError::io(path, e)),
    }
}

/// Parses the bytes of a stable `collection.db`.
///
/// Corrupt-file behaviour mirrors lazer exactly (STRONG, read in the source): `readCollections` wraps the whole read
/// in a try/catch that logs the exception and then returns the result list built so far
/// (`reference/upstream/osu/osu.Game/Database/LegacyCollectionImporter.cs:125-167`). A collection is only pushed to
/// that list after its name and every md5 hash have been read, so a file truncated or corrupted mid-collection
/// yields the collections completed before it, and a file too short to hold even the version yields none. This
/// function therefore returns `Ok(partial)` for malformed content and never fails on the bytes; the `Result` exists
/// for symmetry with [`read_stable_collections`], whose file errors are real errors.
///
/// A null legacy string (marker byte 0) becomes the empty string: for the name that is lazer's own doing
/// (`BeatmapCollection`'s constructor maps a null name to `string.Empty`, `BeatmapCollection.cs:46`); for an md5 hash
/// lazer adds the null itself to its list, and `Vec<String>` has no null, so an empty hash keeps the entry's count
/// and position while matching no difficulty.
// lazer: LegacyCollectionImporter.cs LegacyCollectionImporter.readCollections
pub fn parse_stable_collections(bytes: &[u8]) -> Result<Vec<StableCollection>, LibraryError> {
    let mut result: Vec<StableCollection> = Vec::new();
    let mut cur = Cursor { bytes, pos: 0 };
    // The closure stands in for lazer's try block: the first failed read ends it, and `result` (completed
    // collections only) is returned either way.
    let _ = (|| -> Result<(), ()> {
        cur.read_i32()?; // Version; lazer reads and ignores it.
        let collection_count = cur.read_i32()?;
        // lazer sets `result.Capacity = collectionCount` here. Never trust a count from the file for an allocation:
        // cap the pre-allocation by what the remaining bytes could hold (and a fixed bound); the vec still grows
        // amortized for a genuinely large file.
        result = Vec::with_capacity(initial_capacity(collection_count, cur.remaining()));
        for _ in 0..collection_count {
            let name = cur.read_string()?.unwrap_or_default();
            let map_count = cur.read_i32()?;
            let mut md5s = Vec::with_capacity(initial_capacity(map_count, cur.remaining()));
            for _ in 0..map_count {
                md5s.push(cur.read_string()?.unwrap_or_default());
            }
            result.push(StableCollection { name, md5s });
        }
        Ok(())
    })();
    Ok(result)
}

/// Merges `new` into `existing` by collection name, exactly as lazer's import does: a collection whose name is
/// already held gains only the hashes it does not hold yet (in `new`'s order), and any other collection is appended
/// as it is (`reference/upstream/osu/osu.Game/Database/LegacyCollectionImporter.cs:79-113`). Name comparison is
/// exact, and a name repeated inside `new` merges into the entry the first occurrence appended.
// lazer: LegacyCollectionImporter.cs LegacyCollectionImporter.importCollections
pub fn merge_stable_collections(existing: &mut Vec<StableCollection>, new: Vec<StableCollection>) {
    use std::collections::{hash_map::Entry, HashMap, HashSet};

    if new.is_empty() {
        return;
    }

    // The first matching name wins. Batch later entries by destination so even repeated names
    // in the import need only one pass over the destination's hashes.
    let mut first = HashMap::new();
    for (i, collection) in existing.iter().enumerate() {
        first.entry(collection.name.clone()).or_insert(i);
    }
    let mut additions = HashMap::<usize, Vec<String>>::new();
    for collection in new {
        if let Some(&i) = first.get(&collection.name) {
            match additions.entry(i) {
                Entry::Vacant(slot) => { slot.insert(collection.md5s); }
                Entry::Occupied(mut slot) => slot.get_mut().extend(collection.md5s),
            }
        } else {
            first.insert(collection.name.clone(), existing.len());
            existing.push(collection);
        }
    }

    for (i, incoming) in additions {
        let held = &mut existing[i].md5s;
        // A small update needs no index, especially when the destination is large.
        if incoming.len() <= 8 {
            for hash in incoming {
                if !held.contains(&hash) {
                    held.push(hash);
                }
            }
            continue;
        }
        // Keep original duplicates intact. Borrow strings for membership checks, then move
        // the first occurrence of each new hash in input order without cloning its text.
        let mut seen = HashSet::with_capacity(held.len() + incoming.len());
        seen.extend(held.iter());
        let keep: Vec<bool> = incoming.iter().map(|hash| seen.insert(hash)).collect();
        held.extend(incoming.into_iter().zip(keep).filter_map(|(hash, keep)| keep.then_some(hash)));
    }
}

/// A count from the file, bounded so it can never drive a huge allocation: no more than the number of entries the
/// remaining bytes could still hold (each entry costs at least one byte), and never more than a fixed bound.
fn initial_capacity(count: i32, remaining: usize) -> usize {
    const MAX_PREALLOC: usize = 8192;
    if count <= 0 {
        0
    } else {
        (count as usize).min(remaining).min(MAX_PREALLOC)
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Cursor<'_> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn read_byte(&mut self) -> Result<u8, ()> {
        let b = *self.bytes.get(self.pos).ok_or(())?;
        self.pos += 1;
        Ok(b)
    }

    /// A little-endian int32 (lazer's `BinaryReader.ReadInt32`).
    fn read_i32(&mut self) -> Result<i32, ()> {
        let rest = self.bytes.get(self.pos..).ok_or(())?;
        if rest.len() < 4 {
            return Err(());
        }
        self.pos += 4;
        Ok(i32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]))
    }

    /// A 7-bit-encoded (ULEB128) length, as .NET's `BinaryReader.Read7BitEncodedInt` reads it: at most five bytes,
    /// and the assembled value must fit a non-negative int32 (a `BinaryReader.ReadString` length).
    fn read_7bit_encoded_len(&mut self) -> Result<usize, ()> {
        let mut result: u64 = 0;
        for i in 0..5 {
            let b = self.read_byte()?;
            result |= u64::from(b & 0x7f) << (i * 7);
            if b & 0x80 == 0 {
                return usize::try_from(result).ok().filter(|&len| len <= i32::MAX as usize).ok_or(());
            }
        }
        // Still continuing after five bytes: .NET throws a FormatException ("too many bytes").
        Err(())
    }

    /// A legacy string: one marker byte, then (unless it is 0, the null string) a .NET `BinaryReader.ReadString`.
    /// Lazer checks only for 0 and accepts any other marker byte (`SerializationReader.ReadString`,
    /// `SerializationReader.cs:28-34`); stable writes 0x0b ([ObjType.StringType] via `SerializationWriter.Write(string)`).
    // lazer: SerializationReader.cs SerializationReader.ReadString
    fn read_string(&mut self) -> Result<Option<String>, ()> {
        if self.read_byte()? == 0 {
            return Ok(None);
        }
        let len = self.read_7bit_encoded_len()?;
        let rest = self.bytes.get(self.pos..).ok_or(())?;
        if len > rest.len() {
            return Err(());
        }
        let slice = &rest[..len];
        self.pos += len;
        // .NET's UTF-8 encoding replaces invalid sequences rather than throwing, as `from_utf8_lossy` does.
        Ok(Some(String::from_utf8_lossy(slice).into_owned()))
    }
}
