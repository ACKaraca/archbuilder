# 0012 A message box for start errors on Windows

Status: Accepted

## Context

A release build for Windows has no console window. An error that stops the start would then be seen
nowhere: the application would not appear and would say nothing. `cargo xtask layers` reports the
crate that shows the error, `rfd`, as outside the technology baseline.

## Decision

`rfd` (license MIT) is in the baseline. The `archbuilder` application uses it on Windows only, with
default features off, to show the error that stops the start. It stays in the list of crates the
headless layers may not reach.

## Consequences

The layer check passes. No new code enters the build: the windowed shell of arc-core already uses
`rfd` for its dialogs, at the same version.

## Alternatives considered

- A function for the message box in arc-core's shell: no direct dependency here, but it needs a new
  public function and a new pin for one call.
- Calling the system function directly: needs `unsafe`, which the suite rules limit to named FFI
  crates.
- Keeping the console window: it opens beside the application on every start.

## Reopen when

arc-core's shell offers a way to show a start error.
