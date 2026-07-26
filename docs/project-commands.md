# Project commands

Project commands are TOML arrays whose first item is the executable. No shell is
started. Detection checks only configured marker paths in the repository root.
Runs show scope, require confirmation by default, use bounded concurrency, cap
and sanitize output, enforce timeout, support cancellation, and record exit
status. Archived repositories are excluded from batch runs.

