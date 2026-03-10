# ROADMAP.md

## Current Status

As of 2026-03-10, `gifdb` is functional end to end.

Completed:

- carrier GIF support for arbitrary valid GIF dimensions
- logical frame format for header/catalog/schema/data/index/tomb
- CLI create/inspect/verify
- table create/list/drop
- insert/scan/get/delete
- corruption detection with CRC32
- integration coverage for `heart-smoking-heart.gif`

Still incomplete:

- using index frames for accelerated lookups
- compaction / vacuuming tombstoned data
- denser page packing than one row per logical DATA page
- benchmark suite
- release/publishing polish

## Next Milestones

### Milestone 1: Indexed Reads

- build and maintain primary-key indexes during writes
- route equality queries through index frames when available
- keep full-scan behavior as fallback

### Milestone 2: Compaction

- add `gifdb compact <file.gif>`
- rewrite the payload without tombstoned pages
- preserve the original carrier GIF while replacing only the embedded payload

### Milestone 3: Storage Efficiency

- pack multiple rows into one logical DATA page
- introduce row-level delete semantics or page rewrite rules that remain correct
- measure write amplification and read cost

### Milestone 4: Release Readiness

- benchmark realistic datasets
- tighten CLI output and docs
- prepare crates.io publishing and release artifacts

## Notes

- `create` now doubles as an attach operation: if the target path already exists and is a valid GIF without a `gifdb` payload, the database is initialized inside that GIF in place.
- Inspect and verify operate on logical database frames, not on the carrier GIF's visible animation frames.
