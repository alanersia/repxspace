# Architecture

`repxspace` is a Rust workspace with a thin CLI and small responsibility-focused
crates. `repxspace-core` owns serializable domain state and sanitization.
Configuration and discovery produce bounded repository identities. Git and
status crates inspect repositories; sync, command, and editor crates contain
explicit actions. Workspace, audit, cache, and TUI consume domain records
without coupling core models to Ratatui.

Status inspection runs in bounded blocking workers because libgit2 operations
are synchronous. Project and Git processes run through Tokio with separate
arguments, null stdin, output drains/caps, timeouts, cancellation, and
kill-on-drop. Per-repository errors remain local.

