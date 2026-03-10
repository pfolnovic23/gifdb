# gifdb

> A queryable multi-table database stored inside a valid GIF file.

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-orange.svg)](https://www.rust-lang.org/)
[![Status: Pre-alpha](https://img.shields.io/badge/status-pre--alpha-red.svg)]()

`gifdb` is an embedded database with a carrier-GIF architecture:

- the outer file is a normal GIF87a/GIF89a image or animation
- the database payload is stored in a custom GIF Application Extension
- the logical database pages are fixed-size internal frames, independent of the carrier GIF's dimensions

That means an existing animation like `heart-smoking-heart.gif` can now host a database without being resized into a 256x256 noise file.

## Quick Start

Create a brand-new database in a minimal carrier GIF:

```bash
cargo run -- create demo.gif
cargo run -- table create demo.gif users id:u32 name:str email:str
cargo run -- insert demo.gif users '{"id":1,"name":"Pavel","email":"p@gifdb.dev"}'
cargo run -- get demo.gif users --where "id=1"
```

Attach a database to an existing GIF in place:

```bash
cp heart-smoking-heart.gif heart-db.gif
cargo run -- create heart-db.gif --name heart-db
cargo run -- table create heart-db.gif users id:u32 name:str
cargo run -- insert heart-db.gif users '{"id":1,"name":"Pavel"}'
cargo run -- verify heart-db.gif
```

## How It Works

`gifdb` no longer assumes the database owns the visible GIF frames.

- `create <path.gif>` on a missing path writes a minimal 1x1 carrier GIF and attaches an empty database payload.
- `create <path.gif>` on an existing valid GIF keeps the original animation as the carrier and attaches the payload in place.
- `open`, `inspect`, and `verify` scan the GIF for the `gifdb` Application Extension instead of assuming the header is in visible frame `0`.

Inside that payload, `gifdb` still uses the original logical page model:

- logical frame `0` is the database header
- logical frame `1` is the table catalog
- schema, data, index, and tombstone frames follow
- each logical DATA page is still stored as an internal R/G/B triplet of fixed-size `256x256` frames

The carrier GIF dimensions can be arbitrary. The fixed `256x256` size now applies only to internal logical frames, not to the visible animation.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the current storage layout.

## Features

- Multi-table typed schemas
- Filtered queries with `--where`
- Tombstone deletes
- CRC32 verification
- Carrier GIF preservation for existing files
- Works with arbitrary valid GIF dimensions
- Functional CLI for create/inspect/verify/table/insert/scan/get/delete

## CLI Reference

```bash
# Database management
gifdb create <file.gif>                          # create a new DB or attach one to an existing GIF
gifdb inspect <file.gif>                         # print logical frame map + metadata
gifdb verify <file.gif>                          # verify payload checksums

# Table management
gifdb table create <file.gif> <table> <col:type...>
gifdb table list <file.gif>
gifdb table drop <file.gif> <table>

# Data operations
gifdb insert <file.gif> <table> '<json>'
gifdb get <file.gif> <table> --where "<expr>"
gifdb delete <file.gif> <table> --where "<expr>"
gifdb scan <file.gif> <table>
```

## Current Limits

- Index frames exist in the format, but indexed lookup is not wired into query execution yet.
- The current writer stores one logical row per logical DATA page. This keeps tombstone deletes exact.
- `gifdb` relies on a custom GIF Application Extension. Some third-party GIF optimization tools may strip unknown extensions and destroy the embedded database payload.

## Status

As of 2026-03-10, the repository contains a working Rust implementation with:

- carrier-mode create/open/save for arbitrary GIFs
- CLI commands for create/inspect/verify/table create/list/drop/insert/scan/get/delete
- integration tests against `heart-smoking-heart.gif`
- line coverage above 90% and region coverage targeted above 90%

Still pending:

- index-backed query acceleration
- compaction
- benchmarking and release packaging

## Build And Test

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo llvm-cov --summary-only --tests
```

## License

MIT. See [LICENSE](LICENSE).
