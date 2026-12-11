# 1. Two frontends on one core

Date: 2026-12-11

## Status

Accepted.

## Context

multigit runs as a desktop window and as a terminal board. Each feature has to exist in both,
and they must not drift apart.

## Decision

All state and behaviour live in one core, `App<G>` in `src/app.rs` and `src/app/`, generic
over the frontend's own state `G`. The window (`src/ui`, egui) and the terminal (`src/tui`,
ratatui) only draw that state and turn input into calls on the core. A feature ships in both
frontends at once, in the same change.

## Consequences

Behaviour is tested once on the core; each frontend has its own drawing tests. A frontend
never runs git or keeps state of its own beyond what drawing needs (cursors, scroll, open
menus).
