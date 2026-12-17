# ADR 0000 — Milestone 1 workspace skeleton

- The initial shared package version is `0.1.0`. The version-printing
  `pinlet` stub builds on all targets so `cargo test --workspace` can run
  before the native entry point exists. The empty Windows backend library
  has a crate-level `cfg(windows)`, and its dependencies are target-gated.
- `windows` is pinned to `=0.62.2`, the latest release in the
  [0.6x series specified by §1.1](https://docs.rs/crate/windows/latest).
  The manifest keeps the full §1.2 feature allow-list. Other external
  dependencies are declared centrally for the steps that first use them.
  Cargo allows unused skeleton declarations, and cargo-deny allows unused
  entries in the dependency and license lists. Code linting and license
  enforcement still apply to the parts in use.
- The stable Rust requirement takes precedence over the nightly-only
  [`imports_granularity`](https://rust-lang.github.io/rustfmt/#imports_granularity)
  setting in Chapter 2. Formatting uses Rust 2021, 100 columns, and LF endings.
- The line checks include untracked Rust sources and count an unterminated
  final line. They skip the root Git metadata and Cargo build output.
- CI tests the portable crates on Linux and macOS. The Windows job runs
  `cargo xtask check` for all workspace members and links the release stub
  for the x86-64 MSVC target. CI and local setup use cargo-deny 0.22.2.
- The MIT notice uses the project attribution `2026 Pinlet contributors`.
