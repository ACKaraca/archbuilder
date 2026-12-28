# Documentation

This map lists every document in the repository with one line on its purpose.

## Guide

- [guide/getting-started.md](guide/getting-started.md) — build and start the application, draw a small two-storey house, and publish its drawings.

## Product

- [product/vision.md](product/vision.md) — purpose, users, principles, scope, non-goals, positioning, differentiators.
- [product/capabilities/README.md](product/capabilities/README.md) — capability index, identifier legend, tiers, phases.
- [product/capabilities/](product/capabilities/) — one file per capability area with identified capabilities.
- [product/editing-behavior.md](product/editing-behavior.md) — how selecting, dragging, typing, snapping and joining
  behave on the canvas, with acceptance scenarios.
- [product/workflows.md](product/workflows.md) — reference workflows used as acceptance scenarios.
- [product/open-questions.md](product/open-questions.md) — behaviors to verify and decisions to settle.

## Architecture

- [architecture/overview.md](architecture/overview.md) — crates, use of `arc-core`, runtime flow, threading, performance targets, automation, testing.
- [architecture/domain-model.md](architecture/domain-model.md) — object types, relationships, identity, invariants, regeneration rules.
- [architecture/families.md](architecture/families.md) — family definitions, typed parameters, expression language, recipes, nesting, versions, packages.
- [architecture/generative-design.md](architecture/generative-design.md) — whole buildings from a brief: planner, rules, checks, drawing set, and the part of a connected model.
- [architecture/views-and-documentation.md](architecture/views-and-documentation.md) — editing contexts, view-generation pipeline, annotation anchoring, sheets.
- [architecture/interoperability.md](architecture/interoperability.md) — formats by fidelity and direction, mapping, validation, loss reporting.

## Planning and decisions

- [roadmap.md](roadmap.md) — milestones mapped to suite phases with exit criteria.
- [status.md](status.md) — what is built today.
- [releases/0.2.1.md](releases/0.2.1.md) — what is new for users in 0.2.1.
- [releases/0.2.2.md](releases/0.2.2.md) — what is new for users in 0.2.2.
- [releases/0.2.3.md](releases/0.2.3.md) — what is new for users in 0.2.3.
- [releases/0.2.4.md](releases/0.2.4.md) — what is new for users in 0.2.4.
- [releases/0.2.5.md](releases/0.2.5.md) — what is new for users in 0.2.5.
- [releases/0.2.6.md](releases/0.2.6.md) — what is new for users in 0.2.6.
- [releases/0.2.7.md](releases/0.2.7.md) — what is new for users in 0.2.7.
- [releases/0.2.8.md](releases/0.2.8.md) — what is new for users in 0.2.8.
- [releases/0.2.9.md](releases/0.2.9.md) — what is new for users in 0.2.9.
- [releases/0.2.10.md](releases/0.2.10.md) — what is new for users in 0.2.10.
- [releases/0.2.11.md](releases/0.2.11.md) — what is new for users in 0.2.11.
- [releases/0.2.0.md](releases/0.2.0.md) — what is new for users in 0.2.0 and its known limits.
- [adr/README.md](adr/README.md) — product decision index and template.
- [glossary.md](glossary.md) — product vocabulary.

## Engineering

- [engineering/acceptance-runbook.md](engineering/acceptance-runbook.md) — per workflow step: headless, window, tool or blocked; how a result is measured and recorded.
- [engineering/manual-test-guide.md](engineering/manual-test-guide.md) — step-by-step manual tests of the window, the CLI and IFC round trips, known limitations, how to record results.
