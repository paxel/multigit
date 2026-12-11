# 4. Domain, application and infrastructure layers

Date: 2026-12-11

## Status

Accepted.

## Context

Most of multigit is deciding what to run and how to read the answer; little of it touches
the system. That part should be testable without git, a disk or a screen.

## Decision

`src/domain` holds data and pure logic: parsers, argument builders, states, lessons.
`src/application` holds the engine that schedules work on a `Backend` trait.
`src/infrastructure` implements that trait with processes and files. The core and the two
frontends sit on top.

## Consequences

Tests run the core against a fake backend; the infrastructure has its own tests on real
temporary repositories.
