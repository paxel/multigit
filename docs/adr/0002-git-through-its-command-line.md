# 2. Git through its command line

Date: 2026-12-11

## Status

Accepted.

## Context

multigit shows and changes repositories the user also works in with git itself, lazygit and
their IDE. A git library reimplements git and can disagree with it on hooks, configuration,
credentials and new repository formats.

## Decision

multigit runs the user's own `git` for everything, reading and writing, and parses its
output (`src/infrastructure`). Every command it runs is shown in the output panel as the user
would type it.

## Consequences

What multigit does is what git does, with the user's configuration and credentials. The
parsers of git's output are the risky part; they are unit tested and fuzzed.
