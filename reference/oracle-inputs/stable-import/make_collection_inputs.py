#!/usr/bin/env python3
"""Writes the four fixed collection.db inputs for the `stable-collections` oracle command.

Bytes follow lazers own formats (reference/upstream/osu):
  - LegacyCollectionImporter.readCollections: int32 version, int32 collection count,
    then per collection a SerializationReader string name, int32 map count, that many strings.
  - SerializationWriter.Write(string): one ObjType.StringType byte (0x0B) then
    BinaryWriter.Write(string) (7-bit encoded UTF-8 byte length + bytes).
  - SerializationReader.ReadString: a leading 0x00 byte means a null string.

Run: python3 make_collection_inputs.py   (rewrites the .db files next to this script)
"""
import pathlib

HERE = pathlib.Path(__file__).parent

SHARED = "0123456789abcdef0123456789abcdef"   # also seeded in the scratch Realm by the C# command
SECOND = "fedcba9876543210fedcba9876543210"
JAP_MD5 = "33333333333333333333333333333333"
LONGNAME = "A" * 130


def w_str(b: bytearray, s: str) -> None:
    data = s.encode("utf-8")
    b.append(0x0B)  # ObjType.StringType
    n = len(data)
    while True:
        byte = n & 0x7F
        n >>= 7
        if n:
            b.append(byte | 0x80)
        else:
            b.append(byte)
            break
    b += data


def w_i32(b: bytearray, v: int) -> None:
    b += int(v).to_bytes(4, "little", signed=True)


def build_normal() -> bytearray:
    b = bytearray()
    w_i32(b, 20240601)  # version; the reader ignores the value
    w_i32(b, 4)
    w_str(b, "Favourites"); w_i32(b, 2); w_str(b, SHARED); w_str(b, SECOND)
    w_str(b, "Empty"); w_i32(b, 0)
    w_str(b, "お気に入り"); w_i32(b, 1); w_str(b, JAP_MD5)
    w_str(b, LONGNAME); w_i32(b, 0)
    return b


def main() -> None:
    (HERE / "collection-normal.db").write_bytes(bytes(build_normal()))

    # (b) truncated in the middle of the second collection's first string (its name "Empty"):
    # everything through the first collection, then the string marker and length of "Empty"
    # with only 2 of its 5 name bytes.
    b = bytearray()
    w_i32(b, 20240601); w_i32(b, 4)
    w_str(b, "Favourites"); w_i32(b, 2); w_str(b, SHARED); w_str(b, SECOND)
    b.append(0x0B); b.append(5); b += b"Em"
    (HERE / "collection-truncated.db").write_bytes(bytes(b))

    # (c) empty file
    (HERE / "collection-empty.db").write_bytes(b"")

    # (d) first name string is the null marker byte 0x00; one collection, no maps.
    # BeatmapCollection(null) turns the null name into "".
    b = bytearray()
    w_i32(b, 20240601); w_i32(b, 1)
    b.append(0x00)
    w_i32(b, 0)
    (HERE / "collection-null-name.db").write_bytes(bytes(b))


if __name__ == "__main__":
    main()
