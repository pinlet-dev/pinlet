# Contributing to Pinlet

Use Rust stable with rustfmt and Clippy. For Windows builds, use the x86-64
MSVC Rust toolchain and install the MSVC C++ build tools and Windows SDK.

```sh
cargo install --locked cargo-deny --version 0.22.2
cargo xtask check
```

`cargo xtask check` runs formatting, Clippy with warnings denied, workspace
tests, the 600-line Rust file limit, and dependency policy checks.

Follow the [architecture](docs/architecture.md).
Document thread affinity and failure modes on public trait methods. Record
design choices in `docs/adr/` and update Chapter 3 when a contract changes.
Include a `// SAFETY:` comment on every unsafe block in the Windows backend.

Contributions use the same choice of MIT or Apache-2.0 as Pinlet.
Sign off each commit under the DCO with `git commit --signoff`.
