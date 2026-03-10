# CLAUDE.md — Agent Coding Guide for gifdb

This file tells AI coding agents (Claude, Cursor, Copilot, etc.) everything they need to know to work on gifdb effectively. Read this before writing any code.

---

## What This Project Is

`gifdb` is a multi-table database engine where all data — records, schemas, indexes — is stored inside the frames of a valid GIF89a image file. There is no extraction step; the GIF is queried directly. See [ARCHITECTURE.md](ARCHITECTURE.md) for the complete format specification.

**Primary language:** Rust (stable, 1.75+)
**Key constraint:** The output must always be a valid, openable GIF89a file.

---

## Build & Test Commands

```bash
# Build
cargo build

# Build release
cargo build --release

# Run all tests
cargo test

# Run a specific test
cargo test roundtrip

# Run with output (for debugging)
cargo test -- --nocapture

# Check (fast, no codegen)
cargo check

# Lint
cargo clippy -- -D warnings

# Format
cargo fmt

# Run the CLI
cargo run -- create test.gif
cargo run -- inspect test.gif
```

All CI checks must pass: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`.

---

## Architecture in One Paragraph

The `gif/codec.rs` module owns all raw GIF I/O (reads/writes GIF frames using the `gif` crate with a fixed 256-entry identity palette). The `format/` modules define typed structs for each frame kind (HEADER, CATALOG, SCHEMA, DATA, INDEX, TOMB) and handle byte-level encode/decode. The `engine/` modules sit on top — `db.rs` owns the file handle, `writer.rs` appends pages and updates the CATALOG, `reader.rs` seeks frames and decodes R/G/B triplets, `query.rs` filters rows. The `cli/` modules wire everything to clap subcommands.

**Never let CLI modules touch the `gif` crate directly. Always go through `engine/`.**

---

## The RGB Encoding — Most Important Concept

This is the heart of the project. Read it carefully before touching any data path.

One logical DATA page = **three consecutive GIF frames** (R, G, B channels):

```
raw bytes: [b0, b1, b2, b3, b4, b5, b6, b7, b8, ...]
R frame:   [b0, b3, b6, ...]   (bytes 0, 3, 6, ... → pixel indices)
G frame:   [b1, b4, b7, ...]
B frame:   [b2, b5, b8, ...]
```

Each GIF frame uses the **identity palette**: palette entry N = RGB(N, N, N). This means pixel index N encodes byte value N with zero loss. GIF's color quantization never fires because every possible byte value is already in the palette.

**Decoding:** read R[i], G[i], B[i] → emit bytes b[3i], b[3i+1], b[3i+2]. Trim final page to `payload_len`.

**Never** try to pack 3 channels into a single frame's RGB pixel values — GIF frames are indexed color, not true color.

---

## Module Responsibilities (Do Not Cross These Lines)

| Module | Owns | Must NOT |
|--------|------|----------|
| `gif/codec.rs` | GIF frame read/write, identity palette, file seeks | Know about row formats or schemas |
| `format/frame.rs` | FrameType enum, 4-byte frame magic header | Touch the GIF file |
| `format/data.rs` | Row encode/decode, R/G/B split/interleave | Know about GIF internals |
| `format/catalog.rs` | CATALOG frame serialize/deserialize | Modify the GIF file |
| `engine/writer.rs` | Appending pages, updating CATALOG in place | Parse CLI input |
| `engine/reader.rs` | Seeking to frames, decoding triplets, page chain walk | Write to the GIF file |
| `engine/query.rs` | `--where` expression evaluation | Touch frame I/O |
| `cli/*.rs` | Parse args, call engine, print JSON | Touch format or gif modules directly |

---

## Constants (always use these, never magic numbers)

All constants live in `src/format/constants.rs`:

```rust
pub const FRAME_MAGIC: [u8; 2] = [0x47, 0x44]; // "GD"
pub const DB_MAGIC: [u8; 3] = [0x47, 0x44, 0x42]; // "GDB"
pub const FORMAT_VERSION: u8 = 0x01;
pub const FRAME_WIDTH: u16 = 256;
pub const FRAME_HEIGHT: u16 = 256;
pub const FRAME_PIXELS: usize = 65_536; // 256 * 256
pub const DATA_HEADER_LEN: usize = 32;
pub const USABLE_BYTES_PER_CHANNEL_FRAME: usize = FRAME_PIXELS - DATA_HEADER_LEN;
pub const USABLE_BYTES_PER_PAGE: usize = USABLE_BYTES_PER_CHANNEL_FRAME * 3;

// Frame type bytes
pub const FRAME_TYPE_HEADER: u8 = 0x00;
pub const FRAME_TYPE_CATALOG: u8 = 0x01;
pub const FRAME_TYPE_SCHEMA: u8 = 0x02;
pub const FRAME_TYPE_DATA: u8 = 0x03;
pub const FRAME_TYPE_INDEX: u8 = 0x04;
pub const FRAME_TYPE_TOMB: u8 = 0x05;

// Channel bytes
pub const CHANNEL_R: u8 = 0x00;
pub const CHANNEL_G: u8 = 0x01;
pub const CHANNEL_B: u8 = 0x02;
pub const CHANNEL_NA: u8 = 0xFF;
```

---

## Error Handling

Use `thiserror` for all error types. Never use `.unwrap()` in library code (`format/`, `engine/`, `gif/`). `.unwrap()` is only allowed in tests.

Define a top-level error enum in `src/engine/db.rs`:

```rust
#[derive(Debug, thiserror::Error)]
pub enum GifDbError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("GIF codec error: {0}")]
    Gif(String),
    #[error("Corrupt frame {frame_index}: checksum mismatch")]
    ChecksumMismatch { frame_index: u32 },
    #[error("Frame magic not found at index {0}")]
    InvalidFrame(u32),
    #[error("Table not found: {0}")]
    TableNotFound(String),
    #[error("Schema error: {0}")]
    Schema(String),
    #[error("Type mismatch: expected {expected}, got {actual}")]
    TypeMismatch { expected: String, actual: String },
}
```

All public functions in `engine/` and `format/` return `Result<T, GifDbError>`.

---

## Testing Guidelines

- Every `format/` encode function must have a paired round-trip test: encode → decode → assert_eq.
- Tests that write GIF files use `tempfile::NamedTempFile` — never write to the source tree.
- Add `tempfile = "3"` to `[dev-dependencies]`.
- Test corruption detection: write a valid frame, flip a byte, run verify, assert `ChecksumMismatch`.
- Do not write tests that depend on specific frame indices — use the engine API to look up frames.

---

## Byte Order

All multi-byte integers are **little-endian**. Use `byteorder::LittleEndian` (or Rust's `u32::to_le_bytes()` / `u32::from_le_bytes()`). Never assume native endian.

---

## What NOT to Build (Yet)

These are out of scope for v0.1. Do not implement them unprompted:

- `gifdb compact` (tombstone GC / GIF rewrite)
- Transactions / WAL
- Network / server mode
- Full SQL parser
- Reed-Solomon error correction
- Compression of row data before encoding

Add a `// TODO(v0.2):` comment if you see a natural extension point.

---

## Checklist Before Committing

- [ ] `cargo fmt` passes
- [ ] `cargo clippy -- -D warnings` passes
- [ ] `cargo test` passes
- [ ] No `.unwrap()` in non-test code
- [ ] New public functions have doc comments (`///`)
- [ ] New constants go in `format/constants.rs`
- [ ] Any new frame type is documented in ARCHITECTURE.md
