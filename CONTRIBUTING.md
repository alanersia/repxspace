# Contributing to repxspace

Thanks for helping improve repxspace. Small, focused pull requests are easiest
to review.

## Development setup

Install stable Rust, Git, and `cargo-deny`, then run:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check
cargo build --workspace --release
```

Tests should use temporary repositories or local bare remotes. Do not require
GitHub credentials, network access, or private workspace paths.

## Safety requirements

Changes must preserve the read-only default, explicit-root scanning, argv-only
process execution, output sanitization, bounded workers, cancellation, and
confirmation gates. Never add a destructive Git command as a convenience.

## Pull requests

Describe behavior, safety impact, test coverage, and any user-visible CLI or
configuration change. Update README/docs when supported behavior changes and
move unsupported behavior to `unsupported.md` when it is not implemented.

By submitting a contribution, you agree that it is provided under the MIT
License in this repository.
