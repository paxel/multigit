# 5. Release on the feature branch

Date: 2026-12-11

## Status

Accepted.

## Context

gates v1.5.0 lets a release be tagged on a pull request's branch. Tagging `summer` after the
merge means a release that fails its gate leaves a merged but unreleasable `summer`.

## Decision

A release is prepared on its own branch (such as `release/1.0`) with an open pull request
into `summer`. Once the pull request's checks are green, `vX.Y.Z` is tagged on the branch's
head; the release workflow runs the gates release gate, which judges the commit by the open
pull request and requires every check `summer` requires to have passed on it. The pull
request is merged with a merge commit after the release went through.

## Consequences

`summer` only receives released code. The tag is set by the maintainer; the agent pushes
the branch and opens the pull request.
