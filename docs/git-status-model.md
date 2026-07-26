# Git status model

Working-tree state is `conflicted`, `dirty`, `clean`, or `unavailable`; staged
changes are dirty. File records retain index and worktree states independently.
Aggregate counts cover staged, modified, deleted, renamed, conflicted,
untracked, and ignored paths.

HEAD is named, detached, or unborn. Repository operations record merge, rebase,
cherry-pick, revert, and bisect independently. Snapshots include stash, shallow,
worktree, commit, remote, branch, freshness, and diagnostic state.

