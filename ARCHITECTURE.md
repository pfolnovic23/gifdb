# ARCHITECTURE.md

This document describes the current `gifdb` storage model as implemented on 2026-03-10.

## Overview

`gifdb` uses two layers:

1. A carrier GIF file.
2. An embedded database payload stored in a GIF Application Extension.

The carrier GIF is a normal GIF87a/GIF89a file and may have any dimensions. The embedded payload contains the actual database in `gifdb`'s logical frame format.

This is the key design change from the original frame-owned concept:

- visible carrier frames are preserved
- database discovery no longer depends on visible frame `0` or visible frame `1`
- fixed `256x256` sizing now applies only to internal logical frames

## Carrier Layer

### Carrier Discovery

`gifdb` scans the GIF block stream until the trailer and looks for a GIF Application Extension whose identifier is:

```text
GIFDB001GDB
```

If found, that extension is treated as the embedded database payload. All other image blocks and extension blocks remain part of the carrier GIF.

### Carrier Guarantees

- Existing non-`gifdb` GIF frames are preserved.
- Non-`gifdb` extension blocks are preserved.
- Trailing bytes after the trailer are preserved.
- Only the `gifdb` application extension is removed and replaced during save.

### Important Limitation

The database depends on a custom GIF Application Extension. A third-party GIF optimizer or re-encoder may drop unknown extensions and thereby destroy the embedded database payload.

## Payload Envelope

The application extension stores an envelope with this structure:

```text
Offset  Size  Field
0       4     Magic = "GDBX"
4       1     Version = 0x01
5       8     Payload length, little-endian u64
13      4     CRC32 of payload bytes
17      N     Raw payload bytes
```

The raw payload bytes are a concatenation of fixed-size logical frames.

## Logical Frames

Each logical frame is exactly `256 * 256 = 65,536` bytes.

These logical frames are not the visible GIF frames. They are virtual pages inside the embedded payload.

Logical frame indices are stable within the payload:

- logical frame `0` = database header
- logical frame `1` = catalog
- later frames = schema, data, index, tombstone

`inspect` and `verify` report logical frame indices, not carrier animation frame indices.

## Logical Frame Types

Every non-header logical frame begins with the shared 4-byte header:

```text
Bytes 0..1   "GD"
Byte  2      frame type
Byte  3      channel
```

Frame types:

| Byte | Type |
|------|------|
| `0x00` | HEADER |
| `0x01` | CATALOG |
| `0x02` | SCHEMA |
| `0x03` | DATA |
| `0x04` | INDEX |
| `0x05` | TOMB |

Channel values:

| Byte | Meaning |
|------|---------|
| `0x00` | R |
| `0x01` | G |
| `0x02` | B |
| `0xFF` | not channelized |

## Header Frame

Logical frame `0` is the database header. It stores:

- file-format version
- logical frame count
- table count
- creation timestamp
- modification timestamp
- database name

The header's frame count refers to logical frames inside the embedded payload, not to the carrier GIF's visible frame count.

## Catalog Frame

Logical frame `1` is the catalog. Each catalog entry stores:

- table name
- table id
- schema logical frame index
- first logical DATA frame index
- row count

The catalog is rewritten on schema-altering operations and row-count updates.

## Schema Frames

Each table owns one schema frame. A schema stores:

- table name
- column count
- ordered column definitions

Supported column types in the current implementation:

- `u32`
- `i32`
- `u64`
- `i64`
- `f64`
- `bool`
- `str`
- `bytes`

## Data Frames

Logical DATA pages are still stored as R/G/B triplets of consecutive logical frames.

Each DATA channel frame has an extended 32-byte header containing:

- page id
- table id
- decoded payload length
- row count
- next-page logical frame index
- decoded payload CRC32

The current writer intentionally stores one inserted row per logical DATA page. The format can decode multi-row pages, but the writer avoids them so page-level tombstone deletes remain exact.

## Tombstone Frames

Deletes append a TOMB frame referencing a logical page id. The original DATA triplet remains in the payload and is ignored by scans.

This keeps the write path append-only and avoids in-place structural rewrites of the embedded payload.

## Index Frames

The format includes INDEX frames, and inspect/verify understand them. Query execution does not yet use them for fast lookup.

## Persistence Flow

### Create

- If the target path does not exist, `gifdb` creates a minimal carrier GIF.
- If the target path already exists and is a valid GIF without a `gifdb` payload, `gifdb` attaches a new empty payload in place.
- If the target already contains a `gifdb` payload, create fails.

### Open

- Parse the carrier GIF.
- Find the `gifdb` application extension.
- Decode the payload envelope.
- Split the payload into logical frames.
- Validate header, catalog, and schema relationships.

### Save

- Re-encode logical frames into one raw payload.
- Wrap that payload in the carrier envelope.
- Inject the application extension immediately before the GIF trailer.
- Preserve the rest of the carrier bytes.

## Verification

`gifdb verify` checks:

- the carrier envelope checksum
- per-frame checksums for header/catalog/schema/index/tomb frames
- decoded DATA payload checksums for logical DATA triplets
- logical cross-references such as schema/table alignment

## Module Map

Key implementation modules:

- `src/gif/codec.rs`: carrier GIF parsing and payload injection
- `src/engine/db.rs`: create/open/save and top-level validation
- `src/engine/writer.rs`: table creation, insert, delete
- `src/engine/reader.rs`: scan, get, inspect, verify
- `src/format/*.rs`: logical frame encoding and decoding

## Testing Focus

The current test suite covers:

- CLI end-to-end flows
- carrier attachment to `heart-smoking-heart.gif`
- corruption detection after payload mutation
- low-level parser edge cases in the carrier codec
- logical frame roundtrips and query behavior
