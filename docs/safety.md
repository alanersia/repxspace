# Safety

`repxspace` is read-only by default. It never scans an unregistered root,
escapes a workspace through symlinks, logs credentials, uses a shell string,
modifies Git configuration silently, or edits repository contents.

The action surface contains fetch, fast-forward-only pull, structured project
commands, and explicit editor/terminal launch. It contains no reset, clean,
force checkout, push, branch deletion, commit, staging, stash, merge, rebase, or
cherry-pick implementation. Batch operations show scope before confirmation.

