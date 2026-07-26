# Security policy

## Supported versions

Only the latest release and the default branch receive security fixes.

## Reporting a vulnerability

Do not open a public issue for a security vulnerability. Use the repository's
private security advisory channel or contact the maintainers privately through
the address listed in the hosting profile.

Include a concise description, affected version/commit, reproduction steps,
impact, and a safe suggested fix if available. Never include live passwords,
tokens, SSH keys, credential-helper output, or private repository contents.

We will acknowledge a report as soon as practical, investigate it, and disclose
a fix after affected users have a reasonable opportunity to upgrade.

## Security guarantees

The project must not scan unregistered roots, escape configured roots through
symlinks, log credentials, expose credential-bearing URLs, run shell-interpolated
commands, or add destructive Git actions without an explicit design review.
