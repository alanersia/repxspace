# Repository discovery

Only configured workspace roots and exact explicitly registered repositories
are inspected. Roots are expanded, canonicalized, validated, and rejected when
they are filesystem or platform pseudo-filesystem roots.

The `ignore` walker enforces hidden, symlink, depth, directory, and repository
limits. Hard-excluded dependency/build/cache names are never descended into.
Normal `.git` directories, linked-worktree `.git` files, and bare layouts are
recognized. Nested discovery is disabled by default. Limit or permission errors
return partial results with warnings.

