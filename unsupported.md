# Unsupported features

This file is the honest boundary of the current `repxspace` implementation.
Anything listed here is either deliberately excluded for safety or not yet
wired into the current MVP. These are not promises that the feature exists.

## Deliberately excluded Git mutations

`repxspace` does not implement or invoke:

- push, force-push, or remote deletion;
- commit, amend, staging, or unstaging;
- reset, hard reset, clean, or force checkout;
- merge, rebase, cherry-pick, revert, or automatic stash operations;
- branch creation, switching, deletion, or upstream configuration changes;
- diff editing, conflict resolution, or repository file modification.

Use a repository-level Git tool such as lazygit for those operations after
reviewing the workspace state.

## Not yet wired into the TUI

The TUI currently provides the repository table, details panel, background
refresh, search, selection, filtering, stale-cache display, and keyboard help.
The following actions remain CLI-first and do not have modal keybinding flows:

- fetch/pull confirmation modals (`F`, `P`, and batch previews);
- editor/terminal launch (`E`, `T`);
- project-command picker (`C`);
- branch inspector modal (`b`);
- diagnostics/help/configuration panels;
- clipboard actions (`y`, `u`);
- workspace sidebar and saved-view navigation.

Equivalent supported CLI commands are `fetch`, `pull`, `open`, `terminal`,
`run`, `branches`, `diagnostics`, and `config`.

## Remote and watcher limitations

- No GitHub, GitLab, Bitbucket, or other hosting API integration.
- No pull-request, issue, CI, cloud-sync, backup, or telemetry integration.
- No automatic fetch or continuous remote polling.
- No filesystem watcher backend yet; timed/manual refresh is the portable mode.
- Remote freshness is inferred from locally available Git metadata such as
  `FETCH_HEAD`; it is not a live remote assertion.
- Complex push configurations may be reported as `possibly unpushed` or
  `unknown`.

## Output and platform limitations

- JSON is versioned as schema 1 but exposes the current domain snapshot shape;
  consumers should tolerate additional fields.
- CSV is intended for simple exports, not round-tripping configuration.
- Clipboard integration is not currently wired into the action layer.
- Release CI defines cross-platform targets, but release artifacts still need
  platform-specific smoke testing before a public release.

## Planned hardening

The next implementation tranche should add streamed per-repository scan events,
the remaining TUI action/modals, watcher support, persistent fetch timestamps,
full diagnostic-code coverage, and integration tests for local bare-remotes,
divergence, fetch failures, and command cancellation.
