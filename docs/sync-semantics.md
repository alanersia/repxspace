# Synchronization semantics

Ahead and behind compare a named local branch to its configured upstream using
Git ancestry. Diverged means both are nonzero. Unpushed commits are a separate
state and may be confirmed, possible, or unknown when no reliable push target
exists.

Remote state reflects local remote-tracking references and carries a freshness
timestamp. Fetch is explicit and non-pruning by default. Pull executes only
`git pull --ff-only` after validation proves the repository clean, named,
operation-free, fresh, validly upstreamed, and strictly behind.

