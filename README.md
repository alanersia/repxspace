# repxspace

**One workspace for every repository on your machine.**

`repxspace` is a local multi-repository workspace manager for developers who
maintain many Git repositories. It discovers repositories only below registered
roots, inspects them concurrently, and presents local worktree state separately
from the latest locally known remote state.

```text
┌ Workspaces ─────────┬ Repositories ─────────────────────────────────────────┐
│ all                 │ REPOSITORY       BRANCH    STATUS      SYNC     AGE   │
│ omnimusha           │ collamn          main      ✓ clean     synced   2h    │
│ llm-ops             │ tuenel           dev       ● modified  ahead 1  1d    │
│ computer-vision     │ framelm          feature/x ✓ clean     unpushed 8d    │
│ dirty               │ omnimusha-auth   main      ✓ clean     behind 3 4d    │
├─────────────────────┴───────────────────────────────────────────────────────┤
│ tuenel · ~/projects/tuenel · origin/dev · remote data 3h old               │
└─────────────────────────────────────────────────────────────────────────────┘
```

## Positioning

`repxspace` manages local multi-repository workspaces. It does not replace
repository-level Git tools such as lazygit.

Lazygit is excellent for operating on one repository. `repxspace` answers which
repository needs that attention. It is also not a GitHub dashboard: it requires
no hosting API, account, or token and works with GitHub, GitLab, Bitbucket,
self-hosted servers, local remotes, and repositories without remotes.

## Installation

Build from source with stable Rust and Git:

```bash
cargo install --path apps/cli
```

Release archives contain the `repxspace` executable and shell completions for
Linux, macOS, and Windows.

## Quick start

```bash
repxspace workspace add ~/projects --name projects
repxspace config validate
repxspace status
repxspace
```

`repxspace` scans only explicitly registered workspace roots. It never scans the
entire filesystem or home directory automatically.

For a clean checkout, the shortest working flow is:

```bash
repxspace workspace add ~/projects --name projects
repxspace status
repxspace status --format json > workspace-status.json
repxspace inspect tuenel
```

Use `repxspace --help` or `repxspace <command> --help` for the complete option
list. Repository selectors accept a repository name, display name, UUID, or
exact path; ambiguous names are rejected instead of guessed.

## Workspace registration and grouping

```bash
repxspace workspace add ~/projects/omnimusha --name omnimusha
repxspace workspace list
repxspace repository add ~/special/mirrabase --workspace omnimusha
```

Workspaces provide primary grouping. Project overrides add display names, tags,
priority, and `active`, `maintenance`, `experimental`, or `archived` lifecycle
metadata. An explicitly registered project may live outside its workspace root;
only that exact project path is inspected.

## Repository discovery

Discovery recognizes `.git` directories, linked-worktree `.git` files, and bare
repository layouts. Traversal is bounded by depth, directory, and repository
limits. Symlinks are not followed by default; enabled symlinks must resolve
inside the workspace. Dependency/build/cache directories are hard-excluded.

Preview a root without registering it:

```bash
repxspace scan ~/projects --dry-run
```

See [repository discovery](docs/repository-discovery.md).

## Status model and dirty repositories

Working-tree state has the priority `conflicted`, operation in progress, `dirty`,
`clean`, then `unavailable`. Staged changes count as dirty. Counts cover staged,
modified, deleted, renamed, conflicted, untracked, and ignored paths; retained
file summaries are capped while aggregate counts remain available.

```bash
repxspace status
repxspace status --dirty
repxspace inspect my-repository
```

## Ahead, behind, and unpushed commits

Ahead and behind compare `HEAD` with the configured upstream. Diverged means
both counts are nonzero. Unpushed state is modeled separately because push and
fetch targets may differ, especially in triangular and multi-remote workflows.
If no reliable target exists, the result is shown as `possibly unpushed` or
`unknown`, never as confirmed remote truth.

Remote synchronization state reflects the latest locally available remote
tracking references. Fetch explicitly to obtain fresher remote information.

## Remote-state freshness and fetch

The UI and reports mark stale remote-known data. Fetch is explicit, cancellable,
bounded, and does not prune unless requested.

```bash
repxspace fetch my-repository
repxspace fetch --workspace omnimusha
repxspace fetch --all --prune
```

Existing Git credential helpers and SSH configuration are used. Credentials and
credential-bearing URLs are never stored or logged.

## Safe pull behavior

Pull operations use fast-forward-only mode by default and are blocked for dirty,
conflicted, diverged, or otherwise unsafe repositories.

The branch must be named, have a valid upstream, be strictly behind, have fresh
remote-known state, and have no merge, rebase, cherry-pick, revert, or bisect in
progress. The command is `git pull --ff-only`; automatic stash, merge, and rebase
are not offered.

## Stale branches

```bash
repxspace branches my-repository
```

Local branches are stale after 30 days by default. Protected names such as
`main`, `master`, `develop`, `dev`, `production`, `staging`, and `release/*` are
not marked stale. Branch inspection is read-only and never deletes branches.

## Project commands and batch operations

Commands are argument vectors, not shell strings:

```toml
[[command]]
name = "test"
display_name = "Run tests"
command = ["cargo", "test", "--workspace"]
detect = ["Cargo.toml"]
```

```bash
repxspace run test framelm
repxspace run test --workspace rust-libraries --jobs 1
```

Detection checks only configured marker files. Execution is explicit, confirmed,
bounded, cancellable, timed out, and rooted in the canonical repository path.
Archived projects are skipped. Batch fetches and commands preview their scope;
noninteractive use requires `--yes`.

## Editor and terminal integration

```toml
[editor]
command = ["code", "{path}"]

[terminal]
command = ["kitty", "--directory", "{path}"]
```

Only `{path}`, `{name}`, and `{workspace}` are accepted. Expanded values remain
individual process arguments and cannot become shell syntax.

```bash
repxspace open collamn
repxspace terminal collamn
```

## JSON and CSV output

```bash
repxspace status --format json
repxspace status --format csv
```

JSON includes `schema_version: 1`; CSV includes a `schema_version` column.
Remote URL credentials are stripped before serialization.

## Privacy mode

```bash
repxspace --privacy status --format json
repxspace --privacy
```

Privacy mode abbreviates home paths and masks remote owners and author email
local-parts for display/export. It does not alter paths passed to Git or other
configured programs.

## Configuration

The platform-standard configuration file is available through:

```bash
repxspace config path
repxspace config show
repxspace config validate
```

```toml
version = 1

[[workspaces]]
name = "projects"
path = "~/projects"
max_depth = 5
exclude = ["**/generated/**"]

[status]
maximum_files_per_repository = 500
maximum_workers = 8

[sync]
fetch_concurrency = 4
fetch_timeout_seconds = 30

[commands]
allow_execution = true
require_confirmation = true
maximum_concurrency = 2
timeout_seconds = 900

[[command]]
name = "test"
display_name = "Run tests"
command = ["cargo", "test", "--workspace"]
detect = ["Cargo.toml"]
```

Defaults cap scans at depth 5, 100,000 directories, and 2,000 repositories;
status workers at 8; fetch workers at 4; commands at 2; changed files at 500;
Git output at 4 MiB; and refresh at 30 seconds.

## Command reference

```text
repxspace                         open the TUI
repxspace scan [PATH]             discover repositories; --dry-run is accepted
repxspace status                  print terminal, JSON, or CSV status
repxspace inspect REPOSITORY      show repository details and changed files
repxspace refresh REPOSITORY      rescan and inspect one selected repository
repxspace fetch REPOSITORY        fetch one remote after confirmation
repxspace fetch --workspace NAME  fetch a workspace after confirmation
repxspace fetch --all             fetch every discovered repository
repxspace pull REPOSITORY         safe fast-forward-only pull
repxspace branches REPOSITORY     inspect stale/local branch state
repxspace run NAME REPOSITORY     run one configured argv command
repxspace run NAME --workspace W  run a command in a bounded batch
repxspace open REPOSITORY         open configured editor
repxspace terminal REPOSITORY    open configured terminal
repxspace diagnostics             print repository findings
repxspace doctor                  print environment and workspace diagnostics
```

Workspace and configuration administration:

```bash
repxspace workspace list
repxspace workspace add PATH [--name NAME]
repxspace workspace remove NAME
repxspace repository add PATH [--workspace NAME]
repxspace repository remove PATH
repxspace config path
repxspace config show
repxspace config validate
repxspace completions bash|zsh|fish|powershell
```

Fetch, pull, and project-command batches always print their scope first. Use
`--yes` only when that explicit preview has been reviewed or is being run from a
trusted automation context. Noninteractive batches without `--yes` fail closed.

## Keybindings

The initial TUI supports `j`/`k` or arrows, `g`/`G`, `/` search, `Esc` clear,
`1` all, `2` dirty, `3` behind, `4` unpushed, `q`, and `Ctrl-C`. Status symbols
include text so meaning never depends on color.

## Platform support

CI covers Linux, macOS, and Windows. Release targets are Linux x86_64/aarch64,
macOS x86_64/aarch64, and Windows x86_64. Git and terminal capabilities are
reported by `repxspace doctor`.

## Performance and cache

Discovery and status are incremental and bounded. A failed or slow repository
does not invalidate successful results. Cache data contains repository metadata
and status summaries, never credentials, file contents, diffs, keys, or commit
bodies. Manual refresh remains authoritative.

## Security model

`repxspace` never uses interpolated shell commands and has no implementation for
force push, hard reset, clean, branch deletion, staging, committing, automatic
stash, merge, or rebase. It never silently edits repository files or Git
configuration. Terminal-controlled content and subprocess output are sanitized.
See [safety](docs/safety.md).

## Unsupported features

Remote state is only as fresh as local tracking references. Some unusual Git
configurations can only produce a conservative `possibly unpushed` result.
The complete list of intentionally unsupported or not-yet-wired behavior is in
[unsupported.md](unsupported.md). Unsupported behavior is not silently
simulated: commands fail or the UI leaves the action unavailable.

## Development

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check
cargo build --workspace --release
```

Tests use temporary repositories and local bare remotes; normal test runs do not
require GitHub or network access.

## Security disclosure

Report vulnerabilities privately through the repository's security advisory
channel. Do not include live credentials, private keys, private repository
contents, or credential-helper output in reports.

## License

repxspace is free and open-source software licensed under the [MIT License](LICENSE).
The complete license text is included in this repository. Contributions are
accepted under the same license; see [CONTRIBUTING.md](CONTRIBUTING.md).
