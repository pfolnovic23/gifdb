# ROADMAP.md — gifdb Development Plan

This document tracks the development plan for gifdb across milestones. Each milestone produces a usable, testable artifact.

---

## Milestone 0 — Scaffolding ✅ (design phase)

- [x] Format specification (ARCHITECTURE.md)
- [x] Agentic coding guide (CLAUDE.md)
- [x] Conventions (CONVENTIONS.md)
- [x] Decision log (DECISIONS.md)
- [x] Contributing guide (CONTRIBUTING.md)
- [ ] Initialize Cargo workspace (`cargo new gifdb --bin`)
- [ ] Set up `src/format/constants.rs` with all magic bytes and frame type codes
- [ ] Set up error types in `src/engine/db.rs`
- [ ] Configure CI (GitHub Actions: fmt + clippy + test)

---

## Milestone 1 — GIF Frame I/O

**Goal:** Read and write raw GIF frames with the identity palette. No database semantics yet — just pixels in, pixels out.

- [ ] `src/gif/codec.rs` — `GifCodec` struct with file handle
- [ ] `identity_palette()` — generate 256-entry grayscale palette
- [ ] `append_frame(pixels: &[u8])` — write a 256×256 frame to the GIF
- [ ] `read_frame(index: u32) -> Vec<u8>` — seek to frame by index and read pixel data
- [ ] `frame_count() -> u32` — how many frames exist
- [ ] Round-trip test: write 3 frames of random bytes, read back, assert equality
- [ ] Verify the output is a valid GIF (opens in an image viewer)

**Exit criteria:** `cargo test roundtrip` passes. Output `.gif` opens in Firefox/Chrome.

---

## Milestone 2 — Frame Format Layer

**Goal:** Typed frame structs that encode/decode to/from raw pixel byte arrays.

- [ ] `src/format/frame.rs` — `FrameType` enum, `FrameHeader` struct, encode/decode
- [ ] `src/format/header.rs` — `DbHeader` struct, encode/decode (first 64 bytes of frame 0)
- [ ] `src/format/catalog.rs` — `Catalog` + `CatalogEntry`, encode/decode
- [ ] `src/format/schema.rs` — `Schema` + `ColumnDef` + `ColumnType` enum, encode/decode
- [ ] `src/format/tomb.rs` — `TombFrame`, encode/decode
- [ ] Round-trip tests for every struct: encode → bytes → decode → assert_eq

**Exit criteria:** All format structs round-trip cleanly with zero data loss.

---

## Milestone 3 — Database Create & Inspect

**Goal:** `gifdb create` and `gifdb inspect` commands work end-to-end.

- [ ] `src/engine/db.rs` — `GifDb::create(path)` writes HEADER + empty CATALOG frames
- [ ] `src/engine/db.rs` — `GifDb::open(path)` reads and validates HEADER
- [ ] `src/cli/create.rs` — `gifdb create <file.gif>`
- [ ] `src/cli/inspect.rs` — `gifdb inspect <file.gif>` prints frame map + DB metadata
- [ ] `src/cli/verify.rs` — `gifdb verify <file.gif>` checks all CRC32s

**Exit criteria:**
```bash
gifdb create test.gif
gifdb inspect test.gif   # prints header info, frame 0=HEADER, frame 1=CATALOG
gifdb verify test.gif    # all frames OK
```

---

## Milestone 4 — Schema Management

**Goal:** Create and list tables with typed schemas.

- [ ] `src/engine/writer.rs` — `create_table(name, columns)` appends SCHEMA frame, updates CATALOG
- [ ] `src/engine/reader.rs` — `get_schema(table_name)` reads SCHEMA frame
- [ ] `src/cli/table.rs` — `gifdb table create`, `gifdb table list`
- [ ] Validation: duplicate table names rejected, column type parsing from CLI strings

**Exit criteria:**
```bash
gifdb table create test.gif users id:u32 name:str email:str
gifdb table create test.gif posts id:u32 user_id:u32 body:str
gifdb table list test.gif   # → users, posts
gifdb inspect test.gif      # shows SCHEMA frames
```

---

## Milestone 5 — Insert & Full Scan

**Goal:** Write records and read them back. The core database loop.

- [ ] `src/format/data.rs` — row encode/decode per schema, R/G/B channel split/interleave
- [ ] `src/engine/writer.rs` — `insert_rows(table, rows)` writes DATA triplets, updates CATALOG
- [ ] `src/engine/reader.rs` — `scan_table(table)` walks page chain, yields decoded rows
- [ ] Page chaining: `next_page_frame` pointer when a page fills up
- [ ] `src/cli/insert.rs` — `gifdb insert <file> <table> '<json>'`
- [ ] `src/cli/scan.rs` — `gifdb scan <file> <table>`

**Exit criteria:**
```bash
gifdb insert test.gif users '{"id":1,"name":"Pavel","email":"p@gifdb.dev"}'
gifdb insert test.gif users '{"id":2,"name":"Ana","email":"a@gifdb.dev"}'
gifdb scan test.gif users
# → {"id":1,"name":"Pavel","email":"p@gifdb.dev"}
# → {"id":2,"name":"Ana","email":"a@gifdb.dev"}
```

---

## Milestone 6 — Filtered Queries

**Goal:** `--where` expression support for get/delete.

- [ ] `src/engine/query.rs` — parse and evaluate simple `--where` expressions
  - Supported: `field=value`, `field>value`, `field<value`, `field!=value`
  - Combine with `AND` / `OR`
- [ ] `src/cli/get.rs` — `gifdb get <file> <table> --where "<expr>"`
- [ ] `src/cli/delete.rs` — `gifdb delete <file> <table> --where "<expr>"` (writes TOMB frames)

**Exit criteria:**
```bash
gifdb get test.gif users --where "id=1"
# → {"id":1,"name":"Pavel","email":"p@gifdb.dev"}
gifdb delete test.gif users --where "id=2"
gifdb scan test.gif users   # → only Pavel
```

---

## Milestone 7 — Index Frames

**Goal:** Fast key lookups without full scans.

- [ ] `src/format/index.rs` — `IndexFrame` + `IndexEntry`, encode/decode
- [ ] `src/engine/writer.rs` — build index on PRIMARY KEY column during `create_table`
- [ ] `src/engine/writer.rs` — update index on every `insert`
- [ ] `src/engine/reader.rs` — use index for equality queries (`id=N`)
- [ ] Benchmark: index lookup vs full scan on 10,000 rows

**Exit criteria:** Equality queries on indexed columns are O(log n) via binary search on the index frame. Benchmark shows measurable speedup over scan at >1,000 rows.

---

## Milestone 8 — Polish & Release v0.1.0

- [ ] `cargo install gifdb` works (publish to crates.io)
- [ ] All public API has `///` doc comments
- [ ] `cargo doc --open` generates readable docs
- [ ] README gif/screenshot showing a real session
- [ ] GitHub release with pre-built binaries (x86_64-linux, x86_64-darwin, x86_64-windows)
- [ ] CHANGELOG.md initialized
- [ ] All tests pass on Linux, macOS, Windows

---

## Future (v0.2+)

- `gifdb compact` — rewrite GIF dropping tombstoned pages
- `gifdb export <table> --format csv/json` — dump to standard formats
- Batch insert from JSON array or CSV file
- Secondary indexes (non-primary-key columns)
- `gifdb diff <a.gif> <b.gif>` — show what changed between two DB snapshots
- Programmatic Rust API (lib crate, not just CLI)
- WASM build — query a gifdb file in the browser
