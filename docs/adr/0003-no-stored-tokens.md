# 3. No stored tokens

Date: 2026-12-11

## Status

Accepted.

## Context

The chips show pull request, review and build state from GitHub, GitLab and Bitbucket. Those
need authentication, and a token kept by multigit would be one more secret to leak.

## Decision

multigit keeps no token. It reads the forges through the user's own command line tools,
`gh`, `glab` and `twg`, which hold their own login. A missing tool, or one without a login,
means no chip, silently.

## Consequences

The chips depend on what those tools offer and their output formats; each tool has a
setting to switch its chips off.
