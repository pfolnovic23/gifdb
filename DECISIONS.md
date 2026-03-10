# DECISIONS.md — Architectural Decision Log

This file records every significant design decision made in gifdb, the reasoning behind it, and the alternatives considered. When in doubt about why something is the way it is, check here first.

---

## ADR-001: GIF89a as the container format

**Date:** 2025  
**Status:** Accepted

### Decision
Use GIF89a as the physical file format for the database container.

### Reasoning
GIF89a supports multi-frame sequences with per-frame custom palettes, making it suitable as a container for typed data pages. It is universally readable, produces files that open in standard image viewers, and has stable, well-documented tooling in Rust (`gif` crate). The novelty of a "database inside a GIF" is intentional and serves as a distinguishing characteristic of the project.

### Alternatives Considered
- **PNG (APNG):** More modern, better compression, but APNG is not universally supported and Rust tooling is less mature for multi-frame access.
- **TIFF:** Supports multi-frame and arbitrary metadata, but obscure and rarely openable in standard viewers.
- **Custom binary format:** Would be more efficient but loses the "valid GIF" property that makes this project interesting.

---

## ADR-002: Fixed-size 256×256 frames as database pages

**Date:** 2025  
**Status:** Accepted

### Decision
All data frames are exactly 256×256 pixels. This is non-negotiable for data frames; non-data frames (HEADER, CATALOG, SCHEMA, etc.) also use 256×256 for simplicity.

### Reasoning
Fixed-size pages are the foundation of every real database engine (PostgreSQL uses 8 KB pages, SQLite uses 4 KB). They enable O(1) seek by frame index, predictable memory usage during decoding, and simple page chain arithmetic. 256×256 was chosen because it is a natural power-of-two square, gives ~192 KB of usable storage per data page (a reasonable page size), and produces a GIF that is visually interesting without being enormous.

### Alternatives Considered
- **Variable-size frames:** More space-efficient for small records, but requires scanning to find frames — eliminates the seekability property.
- **Larger frames (512×512 or 1024×1024):** Larger pages reduce overhead but make small databases wasteful and slow to open in image viewers.
- **Smaller frames (64×64):** Too small; the per-frame overhead (palette, header) becomes proportionally expensive.

---

## ADR-003: RGB triplet encoding (3 frames per data page)

**Date:** 2025  
**Status:** Accepted

### Decision
Each logical data page spans three consecutive GIF frames — one frame per color channel (R, G, B). Each frame uses a 256-entry grayscale identity palette.

### Reasoning
GIF frames are 8-bit indexed color. Storing 1 byte per pixel (using an identity palette) is safe and lossless. To achieve higher density without corrupting data, we split each data page across three grayscale frames and interleave at decode time. This gives 3 bytes per pixel with zero corruption risk.

True RGB per-pixel encoding (packing 3 channels into one frame's pixel values) is **not possible** in GIF because GIF pixels are palette indices, not RGB triples. Attempting to use RGB values directly would require a 16-million-entry palette, which GIF cannot support.

### Alternatives Considered
- **1 byte per pixel, 1 frame per page:** Safe but 3× less dense. Rejected in favor of the triplet approach.
- **RGB via custom GIF extension blocks:** Possible but non-standard and would break GIF viewers.
- **1 bit per pixel:** Maximum safety but 24× less dense than the triplet approach. Overkill for a filesystem-resident file.

---

## ADR-004: Identity palette (grayscale ramp, entry N = RGB(N,N,N))

**Date:** 2025  
**Status:** Accepted

### Decision
All gifdb frames use a fixed, pre-declared 256-entry palette where entry N maps to the color RGB(N, N, N). The same palette is used for every frame.

### Reasoning
GIF encoders (including the `gif` crate) may apply color quantization if the image uses colors not present in the declared palette. The identity palette pre-populates all 256 possible byte values as grayscale colors, guaranteeing that every pixel index is already in the palette. Quantization never fires. Data integrity is preserved unconditionally.

As a side effect, all gifdb frames look like grayscale images when opened in a viewer — the visual result is colored noise patterns, which is aesthetically acceptable and intuitively conveys that the file contains data.

### Alternatives Considered
- **Per-frame optimal palette:** More visually appealing but risks quantization-induced corruption. Rejected.
- **True RGB palette (mapped to some encoding):** Cannot represent all 256 byte values in a 256-entry RGB palette without collision. Rejected.

---

## ADR-005: CRC32 checksums per frame (not Reed-Solomon)

**Date:** 2025  
**Status:** Accepted

### Decision
Each frame stores a CRC32 checksum of its payload. Corruption is detected but not corrected.

### Reasoning
gifdb files reside on standard filesystems. Silent bit-level corruption in GIF files stored on a local disk or NFS mount is extremely rare — filesystems have their own error detection (EXT4 checksums, ZFS, etc.). CRC32 provides sufficient protection against accidental truncation, partial writes, and manual edits while adding negligible overhead (~4 bytes per frame) and zero implementation complexity.

Reed-Solomon adds approximately 20–30% file size overhead and significant implementation complexity. For v0.1, this tradeoff is not justified.

### Alternatives Considered
- **No checksums:** Too risky. Silent corruption would produce wrong query results with no error. Rejected.
- **SHA-256 per frame:** Stronger but 8 bytes overhead and slower. CRC32 is sufficient for integrity detection (not cryptographic security). Rejected.
- **Reed-Solomon (R-S ECC):** Enables recovery from corruption. Deferred to v0.2+ as an optional mode for high-durability use cases.

---

## ADR-006: Tombstone deletes (no in-place rewrite)

**Date:** 2025  
**Status:** Accepted

### Decision
Deletes write a new TOMB frame pointing to the deleted page's `page_id`. The original DATA frames are not removed or modified.

### Reasoning
GIF frames cannot be efficiently removed from the middle of a file — doing so would require rewriting the entire file, invalidating all stored frame indices. Tombstone deletion is O(1) (append one frame) and keeps the format append-only, which simplifies the write path and eliminates any risk of data loss during a failed delete operation.

Space reclamation is handled by the future `gifdb compact` command, which rewrites the GIF from scratch omitting tombstoned pages.

### Alternatives Considered
- **In-place deletion (zero out the frame):** Would invalidate frame indices for all subsequent frames. Rejected.
- **Linked list of free pages:** Too complex for v0.1. Deferred.
- **Copy-on-write pages:** Elegant but requires a more complex page management layer. Deferred to v0.2.

---

## ADR-007: Rust as the implementation language

**Date:** 2025  
**Status:** Accepted

### Decision
gifdb is implemented in Rust.

### Reasoning
Rust is ideal for a binary format project: memory safety without a GC, precise control over byte-level layout, excellent error handling (Result/thiserror), good ecosystem for this use case (`gif`, `crc32fast`, `byteorder`, `clap`). The project author has prior Rust experience.

### Alternatives Considered
- **Python:** Faster to prototype but too slow for serious DB workloads and lacks the type-level guarantees useful for a binary format.
- **Go:** Good alternative, but the Rust ecosystem is a better fit and author preference favors Rust.

---

## ADR-008: Multi-table support from v0.1

**Date:** 2025  
**Status:** Accepted

### Decision
gifdb supports multiple named tables with independent schemas from the first release. There is no single-table mode.

### Reasoning
A single-table design would be easier to implement initially but would require a breaking format change to add multi-table support later. Starting with the CATALOG + per-table SCHEMA design costs minimal extra implementation effort and produces a much more useful tool from day one. The CATALOG frame is a small addition that pays large dividends.

### Alternatives Considered
- **Single table per file:** Simpler, but a user would need one GIF file per table. Rejected as too limiting.
- **Namespaced keys in a flat store:** A key-value approach with `tablename/key` namespacing. Rejected because it cannot enforce typed schemas or column constraints.
