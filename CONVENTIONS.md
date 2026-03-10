# CONVENTIONS.md — Code Conventions for gifdb

This document defines the coding standards for gifdb. All contributors (human and AI) must follow these conventions. Consistency matters more than any individual preference.

---

## Rust Style

### Formatting
- Run `cargo fmt` before every commit. No exceptions.
- Line length: 100 characters (configured in `rustfmt.toml`).
- Trailing commas in multi-line expressions: always.

### Linting
- `cargo clippy -- -D warnings` must pass. All warnings are errors.
- Do not use `#[allow(clippy::...)]` without a comment explaining why.

### Naming

| Item | Convention | Example |
|------|-----------|---------|
| Types, enums, traits | `UpperCamelCase` | `FrameType`, `GifDb` |
| Functions, methods | `snake_case` | `read_frame`, `encode_header` |
| Constants | `SCREAMING_SNAKE_CASE` | `FRAME_WIDTH`, `CHANNEL_R` |
| Modules | `snake_case` | `gif/codec`, `format/catalog` |
| Test functions | `test_<what>_<condition>` | `test_roundtrip_header_empty_name` |
| Error variants | `UpperCamelCase`, descriptive | `ChecksumMismatch`, `TableNotFound` |

### No Magic Numbers
Every numeric constant that relates to the file format **must** be defined in `src/format/constants.rs`. Do not inline `256`, `32`, `0x47`, etc. in logic code.

```rust
// Bad
let pixels = vec![0u8; 256 * 256];

// Good
use crate::format::constants::{FRAME_WIDTH, FRAME_HEIGHT};
let pixels = vec![0u8; FRAME_WIDTH as usize * FRAME_HEIGHT as usize];
```

### Error Handling
- Library code (`format/`, `engine/`, `gif/`): always return `Result<T, GifDbError>`.
- Never call `.unwrap()` or `.expect()` in library code — propagate errors with `?`.
- `.unwrap()` is acceptable in `tests/` and `src/main.rs` (CLI entry point only).
- Use `thiserror` for all custom error types.
- Error messages must be lowercase and not end with a period.

```rust
// Bad
.unwrap()
.expect("this shouldn't happen")

// Good
.map_err(|e| GifDbError::Gif(e.to_string()))?
```

### Documentation
- All `pub` functions, structs, enums, and traits must have a `///` doc comment.
- Doc comments describe *what* a thing does, not *how*.
- Include an example in doc comments for non-trivial public functions.
- Private functions: doc comments optional but encouraged for complex logic.

```rust
/// Reads a single GIF frame by index and returns its raw pixel data.
///
/// Returns `GifDbError::InvalidFrame` if the index is out of bounds.
pub fn read_frame(&mut self, index: u32) -> Result<Vec<u8>, GifDbError> {
```

---

## Module Conventions

### File Structure
- One primary type per file where practical.
- `mod.rs` files should contain only `pub use` re-exports and no logic.
- Keep files under ~300 lines; split if longer.

### Imports
Organize imports in this order, separated by blank lines:
1. `std` imports
2. External crate imports
3. Internal crate imports (`crate::...`)

```rust
use std::io::{Read, Write};

use byteorder::{LittleEndian, ReadBytesExt};
use crc32fast::Hasher;

use crate::format::constants::FRAME_MAGIC;
use crate::gif::codec::GifCodec;
```

---

## Byte Order

All multi-byte integers in the file format are **little-endian**. Use `byteorder::LittleEndian` or Rust's built-in `u32::to_le_bytes()` / `u32::from_le_bytes()`. Never use `u32::to_ne_bytes()`.

```rust
// Writing
buf.extend_from_slice(&row_count.to_le_bytes());

// Reading
let row_count = u32::from_le_bytes(buf[0..4].try_into().unwrap());
```

---

## Testing Conventions

### Test Location
- Unit tests: in the same file as the code under test, in a `#[cfg(test)] mod tests { ... }` block.
- Integration tests: in `tests/` directory, one file per theme (`roundtrip.rs`, `checksums.rs`, etc.).

### Test Naming
Use the pattern `test_<subject>_<condition_or_scenario>`:
```
test_header_roundtrip
test_header_empty_name
test_data_triplet_full_page
test_checksum_detects_single_byte_flip
test_catalog_two_tables
```

### Temp Files
Use `tempfile::NamedTempFile` for any test that writes a GIF file. Never write to the source tree or hardcode paths like `/tmp/test.gif`.

```rust
use tempfile::NamedTempFile;

let tmp = NamedTempFile::new().unwrap();
let path = tmp.path();
GifDb::create(path).unwrap();
```

### Assert Messages
Add a message to assertions that might be non-obvious:
```rust
assert_eq!(decoded_rows.len(), 3, "expected 3 rows after inserting 3 records");
```

---

## Commit Conventions

Follow [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <short description>

[optional body]

[optional footer]
```

Types:
- `feat` — new feature
- `fix` — bug fix
- `test` — adding or fixing tests
- `docs` — documentation only
- `refactor` — code change that is neither feat nor fix
- `perf` — performance improvement
- `chore` — build process, CI, dependency updates

Scope examples: `codec`, `catalog`, `schema`, `cli`, `format`, `engine`

```
feat(codec): implement identity palette generation
fix(catalog): handle empty table name in decode
test(roundtrip): add 3-page chain test
docs(arch): document TOMB frame layout
```

---

## What Belongs Where — Quick Reference

| Thing | Where it lives |
|-------|---------------|
| File format magic bytes and constants | `src/format/constants.rs` |
| Carrier GIF parse/write | `src/gif/codec.rs` |
| Frame type definitions | `src/format/frame.rs` |
| Row encode/decode | `src/format/data.rs` |
| RGB channel split/interleave | `src/format/data.rs` |
| CATALOG read/write | `src/format/catalog.rs` |
| DB-level error type | `src/engine/db.rs` |
| Append logic | `src/engine/writer.rs` |
| Seek + decode logic | `src/engine/reader.rs` |
| WHERE expression parser | `src/engine/query.rs` |
| CLI argument parsing | `src/cli/*.rs` |
| Integration tests | `tests/` |

---

## Things That Are Explicitly Forbidden

- `unsafe` blocks — there is no need for unsafe in this codebase. If you think you need it, you don't.
- `std::process::exit()` outside of `main.rs`
- Hardcoded file paths in library code
- Writing to stdout in `engine/` or `format/` modules (only `cli/` may print)
- Catching and silently swallowing errors (`let _ = some_result;` is banned unless truly intentional, and must have a comment)
