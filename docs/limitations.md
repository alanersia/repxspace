# Limitations

- Remote-known state can be stale until an explicit fetch.
- Exotic or ambiguous push configuration yields conservative unpushed status.
- Branch analysis is read-only and does not determine every possible default
  branch or merge policy.
- Timed/manual refresh is the portable baseline; filesystem watching may be
  unavailable.
- The JSON cache is optimized for the 2,000-repository MVP, not shared or
  multi-host operation.
- Hosting APIs, push, repository editing, cloning, backup, telemetry, and cloud
  synchronization are out of scope.

