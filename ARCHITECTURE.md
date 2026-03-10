# ARCHITECTURE.md — gifdb Format Specification v0.1

This document defines the `gifdb` file format and internal architecture. It is the canonical reference for anyone implementing an encoder, decoder, or tool that reads `.gif` database files.

---

## Table of Contents

1. [High-Level Overview](#1-high-level-overview)
2. [GIF89a Constraints & Choices](#2-gif89a-constraints--choices)
3. [RGB Encoding Strategy](#3-rgb-encoding-strategy)
4. [Frame Types](#4-frame-types)
5. [Frame 0 — HEADER](#5-frame-0--header)
6. [Frame Type: CATALOG](#6-frame-type-catalog)
7. [Frame Type: SCHEMA](#7-frame-type-schema)
8. [Frame Type: DATA](#8-frame-type-data)
9. [Frame Type: INDEX](#9-frame-type-index)
10. [Frame Type: TOMB](#10-frame-type-tomb)
11. [Multi-Table Layout](#11-multi-table-layout)
12. [Checksum Strategy](#12-checksum-strategy)
13. [Capacity Reference](#13-capacity-reference)
14. [Crate & Module Structure](#14-crate--module-structure)
15. [Data Flow Diagrams](#15-data-flow-diagrams)

---

## 1. High-Level Overview

A `gifdb` file is a **valid GIF89a file** whose frames encode a structured, multi-table database. No side-car files exist. The GIF is the database.

Core design principles:

- **Frames as pages.** Every GIF frame is a fixed-size 256×256 pixel database page (~192 KB of usable data per logical page).
- **Typed frames.** Each frame declares its role in the first 4 bytes: HEADER, CATALOG, SCHEMA, DATA, INDEX, or TOMB.
- **RGB density.** Three consecutive frames form one logical data page (one frame per color channel: R, G, B), yielding 3 bytes of data per pixel.
- **Identity palette.** A fixed 256-entry grayscale palette (entry N = RGB(N,N,N)) prevents GIF's color quantization from corrupting byte values.
- **Seekable layout.** Frame indices are deterministic. Given a frame number, the engine can seek directly without scanning.
- **Checksums.** Every frame stores a CRC32 of its payload. Corruption is detectable.

---

## 2. GIF89a Constraints & Choices

### Why GIF89a?

GIF89a supports multiple frames, custom palettes, and arbitrary pixel data — exactly what we need. It is universally readable and produces files that open in any image viewer (appearing as colorful noise).

### The Quantization Problem

GIF encoders typically apply color quantization — reducing pixel colors to the nearest palette entry. This would silently corrupt byte values. We avoid this entirely by using an **identity palette**: 256 grayscale entries where entry `N` maps to RGB(`N`, `N`, `N`). Since all pixel values are already in the palette by construction, no quantization ever occurs.

### LZW Compression

GIF uses LZW compression internally on pixel data. This is transparent to us — the `gif` crate handles it. Because our data is effectively random bytes, LZW compression yields little benefit and may slightly inflate file size. This is acceptable.

### Frame Size

All data frames are exactly **256×256 pixels** = 65,536 pixels = 65,536 bytes per channel frame. Three channel frames = **196,608 bytes (~192 KB) per logical data page**. After subtracting the frame header (32 bytes), usable payload per page is **196,576 bytes**.

---

## 3. RGB Encoding Strategy

### The Core Idea

GIF frames are 8-bit indexed (one palette index per pixel). To store 3 bytes per pixel:

1. Split the raw data stream into three byte streams: R-bytes, G-bytes, B-bytes (interleaved: byte 0→R, byte 1→G, byte 2→B, byte 3→R, ...).
2. Write R-bytes as pixel indices into a GIF frame using the identity palette.
3. Write G-bytes as pixel indices into the next GIF frame.
4. Write B-bytes as pixel indices into the next GIF frame.
5. Tag all three frames as a triplet belonging to the same logical page (via the frame header).

### Decoding

1. Read three consecutive DATA frames (or three frames sharing the same `page_id`).
2. For each pixel index `i`: output bytes `(R_frame[i], G_frame[i], B_frame[i])`.
3. Trim to `payload_len` bytes (stored in the frame header).

### Why This Is Safe

- The identity palette has exactly 256 entries, one per possible byte value.
- Pixel index N → palette entry N → displayed as RGB(N,N,N).
- No quantization or rounding ever occurs.
- Any standard GIF encoder/decoder that respects the palette will round-trip the data perfectly.

---

## 4. Frame Types

Every frame begins with a **4-byte frame header** embedded in the first row of pixel data:

```
Bytes [0..2]  Magic:     0x47 0x44 ("GD")
Byte  [2]     FrameType: see table below
Byte  [3]     Channel:   0x00=R, 0x01=G, 0x02=B, 0xFF=N/A
```

| FrameType Byte | Constant | Description |
|----------------|----------|-------------|
| `0x00` | `HEADER`  | DB-level metadata. Always frame index 0. |
| `0x01` | `CATALOG` | Table registry. Maps table names to schema frame indices. |
| `0x02` | `SCHEMA`  | Column definitions for one table. |
| `0x03` | `DATA`    | One channel of a data page (part of an R/G/B triplet). |
| `0x04` | `INDEX`   | Index page for fast key lookups within a table. |
| `0x05` | `TOMB`    | Tombstone. Marks a logical page as deleted. |

Non-DATA frames use channel byte `0xFF`.

---

## 5. Frame 0 — HEADER

Frame 0 is always the HEADER frame. It uses the full 256×256 pixel area; only the first 64 bytes carry structured data. The rest is zero-padded.

```
Offset  Size  Type    Field
------  ----  ------  -----
0       3     [u8;3]  Magic: "GDB"  (0x47 0x44 0x42)
3       1     u8      Format version (currently 0x01)
4       4     u32 LE  Total GIF frame count
8       4     u32 LE  Table count
12      4     u32 LE  Created (Unix timestamp)
16      4     u32 LE  Last modified (Unix timestamp)
20      4     u32 LE  CRC32 of bytes [0..20]
24      40    [u8;40] DB name, null-terminated UTF-8
64      ...   --      Zero-padded to end of frame
```

---

## 6. Frame Type: CATALOG

There is exactly one CATALOG frame (frame index 1). It stores a directory of all tables.

### CATALOG Frame Layout

```
[Frame header: 4 bytes]
[Entry count: u16 LE]
[Entry 0]
[Entry 1]
...
```

### CATALOG Entry

```
Offset  Size  Type     Field
------  ----  -------  -----
0       1     u8       Table name length (bytes)
1       N     [u8;N]   Table name (UTF-8, not null-terminated)
N+1     4     u32 LE   Schema frame index
N+5     4     u32 LE   First data frame index (0 if empty)
N+9     4     u32 LE   Row count
N+13    4     u32 LE   CRC32 of this entry
```

The CATALOG frame is rewritten on every schema-altering operation (table create/drop). It is never part of an R/G/B triplet — it is always a standalone frame using channel `0xFF`.

---

## 7. Frame Type: SCHEMA

One SCHEMA frame exists per table. It defines the table's column layout.

### SCHEMA Frame Layout

```
[Frame header: 4 bytes]
[Table name length: u8]
[Table name: UTF-8 bytes]
[Column count: u16 LE]
[Column 0]
[Column 1]
...
[CRC32 of entire payload: u32 LE]
```

### Column Definition

```
Offset  Size  Type   Field
------  ----  -----  -----
0       1     u8     Column name length
1       N     bytes  Column name (UTF-8)
N+1     1     u8     Column type (see below)
N+2     1     u8     Flags (0x01 = NOT NULL, 0x02 = PRIMARY KEY)
```

### Column Types

| Byte | Type    | Encoded Size |
|------|---------|--------------|
| `0x01` | `u32`  | 4 bytes |
| `0x02` | `i32`  | 4 bytes |
| `0x03` | `u64`  | 8 bytes |
| `0x04` | `i64`  | 8 bytes |
| `0x05` | `f64`  | 8 bytes |
| `0x06` | `bool` | 1 byte |
| `0x07` | `str`  | 4-byte length prefix + UTF-8 bytes |
| `0x08` | `bytes`| 4-byte length prefix + raw bytes |

---

## 8. Frame Type: DATA

Data pages are stored as **R/G/B triplets** of consecutive GIF frames. The three frames share the same `page_id` (embedded in their frame headers).

### Extended DATA Frame Header

Data frames use an extended 32-byte header (starting at pixel 0):

```
Offset  Size  Type    Field
------  ----  ------  -----
0       2     [u8;2]  Magic: 0x47 0x44
2       1     u8      FrameType: 0x03
3       1     u8      Channel: 0=R, 1=G, 2=B
4       4     u32 LE  page_id (same across the R/G/B triplet)
8       4     u32 LE  table_id (index into CATALOG)
12      4     u32 LE  payload_len (total bytes in this page, across all 3 channels)
16      4     u32 LE  row_count (number of rows in this page)
20      4     u32 LE  next_page_frame (frame index of next page, 0 if last)
24      4     u32 LE  CRC32 of [payload_len] bytes of decoded data
28      4     u32 LE  Reserved / zero
32      ...   --      Row data begins here
```

### Row Encoding

Rows are encoded sequentially with no separator. Each field is encoded according to its column type (see §7). Strings and byte blobs are length-prefixed (4-byte u32 LE). The decoder uses the schema to know field boundaries.

### Page Chaining

If a table's data exceeds one page (~192 KB), pages are chained via `next_page_frame`. A full table scan follows the chain from the first data frame to `next_page_frame == 0`.

---

## 9. Frame Type: INDEX

Index frames store a sorted array of `(key_value → page_frame_index)` pairs for one column of one table. The index is a simple sorted list (binary searchable); no B-tree structure is maintained in v0.1.

### INDEX Frame Layout

```
[Extended frame header: 32 bytes, FrameType=0x04]
[table_id: u32 LE]
[column_index: u8]
[entry_count: u32 LE]
[Entry 0]
[Entry 1]
...
[CRC32: u32 LE]
```

### Index Entry

```
[key_len: u32 LE]
[key_bytes: key_len bytes]  ← encoded per column type
[frame_index: u32 LE]       ← GIF frame index of the R-frame of the data page
```

Index frames are **not** part of R/G/B triplets — they are standalone (channel `0xFF`). If the index data exceeds one frame, it chains via `next_page_frame` in the header.

---

## 10. Frame Type: TOMB

A TOMB frame marks a logical data page (R/G/B triplet) as deleted. The original DATA frames remain in the GIF but are ignored by the engine.

### TOMB Frame Layout

```
[Frame header: 4 bytes, FrameType=0x05]
[page_id: u32 LE]       ← the page_id of the deleted triplet
[table_id: u32 LE]
[deleted_at: u32 LE]    ← Unix timestamp
[CRC32: u32 LE]
```

Tombstoning is the only delete mechanism in v0.1. A future `gifdb compact` command will rewrite the GIF dropping all tombstoned pages.

---

## 11. Multi-Table Layout

A typical gifdb file with two tables (`users`, `posts`):

```
Frame 0         HEADER
Frame 1         CATALOG
Frame 2         SCHEMA     (users)
Frame 3         SCHEMA     (posts)
Frame 4         INDEX      (users.id)
Frame 5         DATA/R     (users page 0) ─┐
Frame 6         DATA/G     (users page 0)  ├─ page_id=0
Frame 7         DATA/B     (users page 0) ─┘
Frame 8         DATA/R     (users page 1) ─┐
Frame 9         DATA/G     (users page 1)  ├─ page_id=1
Frame 10        DATA/B     (users page 1) ─┘
Frame 11        INDEX      (posts.user_id)
Frame 12        DATA/R     (posts page 0) ─┐
Frame 13        DATA/G     (posts page 0)  ├─ page_id=0
Frame 14        DATA/B     (posts page 0) ─┘
...
```

New frames are always **appended**. The file grows monotonically. The CATALOG is updated (rewritten in place) to reflect new row counts and first-frame pointers after every write.

---

## 12. Checksum Strategy

Every frame type stores a **CRC32** checksum of its payload bytes (excluding the checksum field itself). The `gifdb verify` command reads every frame, recomputes the checksum, and reports any mismatch.

For DATA triplets, each channel frame checksums its own channel bytes independently. The extended DATA header also stores a CRC32 of the fully decoded (re-interleaved) payload as a cross-channel integrity check.

We use `crc32fast` for performance.

---

## 13. Capacity Reference

| Frame count | Data pages | Usable storage |
|-------------|-----------|----------------|
| 100         | ~33       | ~6 MB          |
| 1,000       | ~333      | ~62 MB         |
| 5,000       | ~1,666    | ~312 MB        |
| 10,000      | ~3,333    | ~620 MB        |
| 50,000      | ~16,666   | ~3.1 GB        |

Practical target for most use cases: **1,000–5,000 frames** (62–312 MB).

---

## 14. Crate & Module Structure

```
gifdb/
├── Cargo.toml
├── src/
│   ├── main.rs                  # CLI entry point (clap)
│   │
│   ├── gif/
│   │   └── codec.rs             # Raw GIF frame read/write via `gif` crate
│   │                            # Owns: identity palette, frame seek, append
│   │
│   ├── format/
│   │   ├── mod.rs
│   │   ├── constants.rs         # Magic bytes, type codes, sizes
│   │   ├── frame.rs             # FrameType enum, frame header encode/decode
│   │   ├── header.rs            # HEADER frame struct + serde
│   │   ├── catalog.rs           # CATALOG frame + CatalogEntry
│   │   ├── schema.rs            # SCHEMA frame + ColumnDef + ColumnType
│   │   ├── data.rs              # DATA frame header + row encode/decode
│   │   ├── index.rs             # INDEX frame + IndexEntry
│   │   └── tomb.rs              # TOMB frame
│   │
│   ├── engine/
│   │   ├── mod.rs
│   │   ├── db.rs                # GifDb struct: open/create, owns file handle
│   │   ├── writer.rs            # Append pages, update CATALOG
│   │   ├── reader.rs            # Seek to frame, decode triplet, page chain walk
│   │   ├── query.rs             # Filter evaluation (--where expressions)
│   │   └── compactor.rs        # (future) Rewrite GIF dropping tombstones
│   │
│   └── cli/
│       ├── mod.rs
│       ├── create.rs
│       ├── table.rs
│       ├── insert.rs
│       ├── get.rs
│       ├── scan.rs
│       ├── delete.rs
│       ├── inspect.rs
│       └── verify.rs
│
└── tests/
    ├── roundtrip.rs             # Encode then decode, assert equality
    ├── multi_table.rs
    ├── checksums.rs
    └── corruption.rs            # Intentionally corrupt bytes, verify detection
```

### Key Dependencies

```toml
[dependencies]
gif         = "0.13"        # GIF89a frame I/O
clap        = { version = "4", features = ["derive"] }
crc32fast   = "1"           # CRC32 checksums
serde       = { version = "1", features = ["derive"] }
serde_json  = "1"           # CLI record input/output
thiserror   = "1"           # Error types
byteorder   = "1"           # LE integer read/write
```

---

## 15. Data Flow Diagrams

### Write Path (insert)

```
User JSON input
      │
      ▼
  CLI: parse + validate against schema
      │
      ▼
  engine/writer: serialize rows to bytes
      │
      ▼
  format/data: split bytes into R / G / B streams
      │
      ▼
  gif/codec: write 3 GIF frames (identity palette)
      │
      ▼
  engine/writer: update CATALOG row_count + next_page_frame
      │
      ▼
  gif/codec: overwrite CATALOG frame in place
```

### Read Path (get --where)

```
  gif/codec: read CATALOG frame → find table → first_data_frame_index
      │
      ▼
  engine/reader: seek to frame, read R/G/B triplet
      │
      ▼
  format/data: interleave channels → raw bytes
      │
      ▼
  format/data: decode rows per schema
      │
      ▼
  engine/query: evaluate --where expression
      │
      ▼
  CLI: serialize matching rows to JSON → stdout
```

### Verify Path

```
  gif/codec: iterate all frames
      │
      ▼
  format/frame: parse frame header → FrameType
      │
      ▼
  format/*.rs: recompute CRC32 of payload
      │
      ▼
  compare against stored CRC32
      │
      ▼
  report OK / CORRUPT per frame
```
