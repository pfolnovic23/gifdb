# gifdb 🎞️

> A fully queryable, multi-table database engine — stored entirely inside a GIF file.

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-orange.svg)](https://www.rust-lang.org/)
[![Status: Pre-alpha](https://img.shields.io/badge/status-pre--alpha-red.svg)]()

`gifdb` is a novelty-but-serious embedded database where every record, schema, and index lives inside the frames of a valid GIF89a file. No extraction. No side-car files. You query the GIF directly.

```bash
gifdb create mydb.gif
gifdb table create mydb.gif users id:u32 name:str email:str
gifdb insert mydb.gif users '{"id":1,"name":"Pavel","email":"p@gifdb.dev"}'
gifdb get mydb.gif users --where "id=1"
# → {"id":1,"name":"Pavel","email":"p@gifdb.dev"}
```

The resulting `mydb.gif` is a valid GIF file. Open it in any image viewer — it looks like colorful noise. Under the hood, it's a structured database.

---

## How It Works

GIF89a stores sequences of frames. `gifdb` repurposes each frame as a **typed database page**:

- **Frame 0** — DB header (version, timestamps, table count)
- **Frame 1** — Catalog (table registry with schema pointers)
- **Frame N** — Schema, Index, Data, or Tombstone pages

Data is encoded using a **3-channel RGB trick**: every logical data page spans 3 consecutive GIF frames (one per color channel — R, G, B). Each frame uses a fixed 256-entry grayscale identity palette, so GIF's color quantization never corrupts byte values. The decoder zips triplets back into raw bytes.

This means **1 pixel = 3 bytes of data**, and a 256×256 frame page holds ~192 KB of structured records.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the full format specification.

---

## Features

- 🗂️ **Multi-table** — define named tables with typed schemas
- 🔍 **Queryable in place** — no extraction, reads GIF frames directly
- 📐 **Fixed-size pages** — 256×256px frames, seekable like a real DB
- 🧮 **CRC32 checksums** — per-frame integrity verification
- ☠️ **Tombstone deletes** — logical deletion without rewriting frames
- 🦀 **Written in Rust** — fast, safe, zero unsafe code goal
- 📁 **Valid GIF output** — opens in any GIF viewer

---

## Installation

```bash
cargo install gifdb
```

Or build from source:

```bash
git clone https://github.com/YOUR_USERNAME/gifdb
cd gifdb
cargo build --release
./target/release/gifdb --help
```

---

## CLI Reference

```bash
# Database management
gifdb create <file.gif>                          # Create a new database
gifdb inspect <file.gif>                         # Dump frame map and metadata
gifdb verify <file.gif>                          # Verify all frame checksums

# Table management
gifdb table create <file.gif> <table> <col:type...>   # Create a table
gifdb table list <file.gif>                           # List all tables
gifdb table drop <file.gif> <table>                   # Drop a table

# Data operations
gifdb insert <file.gif> <table> '<json>'         # Insert a record
gifdb get <file.gif> <table> --where "<expr>"    # Query records
gifdb delete <file.gif> <table> --where "<expr>" # Delete records (tombstone)
gifdb scan <file.gif> <table>                    # Full table scan
```

### Supported Column Types

| Type | Description |
|------|-------------|
| `u32` | Unsigned 32-bit integer |
| `i32` | Signed 32-bit integer |
| `u64` | Unsigned 64-bit integer |
| `f64` | 64-bit float |
| `str` | UTF-8 string (length-prefixed) |
| `bool` | Boolean (1 byte) |
| `bytes` | Raw byte blob |

---

## Capacity

| Frames | Data Pages | Usable Storage |
|--------|-----------|----------------|
| 1,000  | ~333      | ~62 MB         |
| 5,000  | ~1,666    | ~312 MB        |
| 10,000 | ~3,333    | ~620 MB        |

A practical embedded database comfortably fits in **1,000–5,000 frames**.

---

## Project Status

`gifdb` is **pre-alpha**. The format specification is stable; the implementation is in progress.

- [x] Format specification
- [ ] GIF frame I/O layer (`gif` crate integration)
- [ ] Header + Catalog encoding/decoding
- [ ] Schema system + column types
- [ ] Data page encoding (RGB triplet frames)
- [ ] CRC32 checksum verification
- [ ] Insert + full scan
- [ ] Index frames + fast lookup
- [ ] Tombstone deletes
- [ ] CLI (clap)
- [ ] Benchmarks

See [ROADMAP.md](ROADMAP.md) for the detailed plan.

---

## Contributing

Contributions are very welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a PR.

---

## License

MIT — see [LICENSE](LICENSE).

---

> *"Why store your database in a GIF? Because you can."*
