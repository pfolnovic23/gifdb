# CONTRIBUTING.md — Contributing to gifdb

Thank you for your interest in contributing to gifdb! This document explains how to get set up, what kinds of contributions are welcome, and how the review process works.

---

## Table of Contents

1. [Getting Started](#getting-started)
2. [Development Setup](#development-setup)
3. [What to Work On](#what-to-work-on)
4. [Making a Change](#making-a-change)
5. [Pull Request Process](#pull-request-process)
6. [Reporting Bugs](#reporting-bugs)
7. [Code of Conduct](#code-of-conduct)

---

## Getting Started

gifdb is a Rust project. You'll need:

- **Rust 1.75+** — install via [rustup](https://rustup.rs/)
- **Git**
- A GIF viewer (Firefox, Chrome, or any standard image viewer) for visual verification

Clone and build:

```bash
git clone https://github.com/YOUR_USERNAME/gifdb
cd gifdb
cargo build
cargo test
```

All tests should pass on a clean clone. If they don't, please [open an issue](https://github.com/YOUR_USERNAME/gifdb/issues).

---

## Development Setup

### Recommended Tools

```bash
# Install clippy and rustfmt (usually bundled with rustup)
rustup component add clippy rustfmt

# Install cargo-watch for auto-rebuild (optional but useful)
cargo install cargo-watch

# Auto-test on file change
cargo watch -x test
```

### Editor Setup

Any editor works. For VSCode, the `rust-analyzer` extension provides the best experience. For Neovim, `rust-tools.nvim` or `nvim-lspconfig` with `rust-analyzer`.

### Before You Commit

Run this before every commit:

```bash
cargo fmt
cargo clippy -- -D warnings
cargo test
```

All three must pass. CI will reject PRs that fail any of these.

---

## What to Work On

### Good First Issues

Look for issues tagged [`good first issue`](https://github.com/YOUR_USERNAME/gifdb/labels/good%20first%20issue) on GitHub. These are scoped, well-defined tasks that don't require deep knowledge of the whole codebase. Examples:

- Implementing a specific column type in `format/schema.rs`
- Adding a round-trip test for a frame type
- Improving error messages
- Documentation improvements

### Feature Work

Check the [ROADMAP.md](ROADMAP.md) for planned milestones. If you want to work on a milestone item, comment on the relevant issue first to avoid duplicate work.

For anything not in the roadmap, open an issue to discuss before writing code. It saves everyone time.

### What's Out of Scope (for now)

Please don't send PRs for:
- `gifdb compact` (tombstone GC) — planned for v0.2
- Reed-Solomon error correction — planned for v0.2
- Network/server mode
- SQL parser
- These are listed in ROADMAP.md as future work

---

## Making a Change

### 1. Fork and Branch

```bash
# Fork on GitHub, then:
git clone https://github.com/YOUR_USERNAME/gifdb
cd gifdb
git checkout -b feat/my-feature-name
```

Branch naming:
- `feat/<description>` — new feature
- `fix/<description>` — bug fix
- `test/<description>` — tests only
- `docs/<description>` — documentation only
- `refactor/<description>` — refactoring

### 2. Write the Code

Follow [CONVENTIONS.md](CONVENTIONS.md). Key points:
- No magic numbers — use `format/constants.rs`
- No `.unwrap()` in library code
- All public items need `///` doc comments
- New frame types must be documented in ARCHITECTURE.md

### 3. Write Tests

Every feature needs tests. See the testing conventions in [CONVENTIONS.md](CONVENTIONS.md). A PR without tests for new functionality will not be merged.

Minimum test coverage for a new feature:
- Happy path (it works as expected)
- Error path (it fails gracefully with the right error)
- Round-trip (encode → decode → assert_eq, for any format code)

### 4. Update Documentation

If your change affects:
- The file format → update `ARCHITECTURE.md`
- A significant design decision → add an entry to `DECISIONS.md`
- The CLI → update the CLI reference in `README.md`
- The roadmap → update `ROADMAP.md`

### 5. Commit

Use [Conventional Commits](https://www.conventionalcommits.org/) format:

```
feat(codec): implement identity palette generation

Adds `identity_palette()` which generates the fixed 256-entry grayscale
palette used by all gifdb frames. Entry N maps to RGB(N, N, N).

Closes #12
```

---

## Pull Request Process

### Opening the PR

- Target the `main` branch.
- Fill in the PR template (auto-populated when you open a PR).
- Link any related issues with `Closes #N` or `Fixes #N`.
- Keep PRs focused — one feature or fix per PR. Large PRs are hard to review.

### PR Template

```markdown
## What does this PR do?
<!-- 1-2 sentence summary -->

## How to test it?
<!-- Commands to run, expected output -->

## Checklist
- [ ] `cargo fmt` passes
- [ ] `cargo clippy -- -D warnings` passes
- [ ] `cargo test` passes
- [ ] Tests added for new/changed behavior
- [ ] Documentation updated if needed
```

### Review Process

- PRs require one approval from a maintainer.
- CI must pass (fmt + clippy + test on Linux, macOS, Windows).
- Reviewers may request changes — address them with new commits (don't force-push during review).
- Once approved, the maintainer will squash-merge.

### Response Time

This is a small open-source project. Expect a first response within a few days. If you haven't heard back after a week, ping the issue.

---

## Reporting Bugs

Open a GitHub issue with:

1. **gifdb version** (`gifdb --version`)
2. **OS and Rust version** (`rustc --version`)
3. **What you did** (exact commands)
4. **What you expected**
5. **What actually happened** (full error output)
6. **The `.gif` file** if possible (attach or link)

For security vulnerabilities, do **not** open a public issue. Email the maintainer directly (see GitHub profile).

---

## Code of Conduct

This project follows the [Contributor Covenant Code of Conduct](https://www.contributor-covenant.org/version/2/1/code_of_conduct/). Be kind, be constructive, and assume good faith. Harassment of any kind will not be tolerated.

---

## Questions?

Open a [GitHub Discussion](https://github.com/YOUR_USERNAME/gifdb/discussions) for questions, ideas, or anything that isn't a bug report or feature request.
