# 0011 Generative design

Status: Proposed

## Context

ArchBuilder should produce a complete building project (any common building type, from the site to the
sheets) from a short brief or from no input, and a connected language model should be able to steer it.
The suite rules set the frame: assistance is optional and provider neutral, proposals are previewed
and applied as one undoable transaction (suite ADR-0014), and results are checked by deterministic
checkers (suite ADR-0019, proposed). Rows AB-ASSIST-020 to AB-ASSIST-025 describe layout options
inside a given envelope; they do not cover a whole project.

Language models state wrong dimensions with confidence, and a building is only usable when walls
close, stairs fit and doors have room.

## Decision

- **A staged deterministic planner makes the building.** Brief, rule set and seed give a plan of
  cells; walls, doors and openings are derived from the cells; checks and a score rank several seeds.
  It works without a model.
- **One figure for all types.** A corridor band between two bands of rooms. House, apartment, office,
  school and the others differ in what fills the bands.
- **The model never computes geometry.** It writes the brief, asks the planner for a building, and edits
  through commands. The host refuses a coordinate that no tool returned in the same run.
- **Output is existing commands.** The plan becomes a list of steps run through the command registry
  in one undo group. No new record kind and no change to the file format.
- **Preview on a private copy.** The proposal carries its base revision; applying it to a document that
  has moved on is refused.
- **Rules are data.** Each value has a source and a flag for whether it was checked. Two sets are
  included; a project can bring its own.
- **A new headless crate, `archbuilder-assist`** (`layer(2)`), beside the exchange crate. It depends
  on the model and the commands. Its two users from the start are the command line and the application.
- **Host and provider adapters live in that crate for now.** The suite architecture places them in the
  shared application crate, which has none yet. The provider and transport traits are free of
  ArchBuilder types, so they can move there when a second product needs them.
- **Providers.** A neutral trait with two adapters, the chat-completions format and the Messages
  format, over plain HTTP requests. A maintained client library would be asynchronous, would need a
  newer compiler than the pinned one and would serve one format only.
- **The key is never a setting.** A key entered in the application is kept for its provider address in
  the operating system's credential store (on Windows, for this machine only); without a store it lasts
  for the session. Settings can also name an environment variable that holds the key; a saved key is
  used before it.
- **HTTP client behind a feature.** `ureq` with `rustls` and the platform's certificate verifier, off
  by default in the crate. The bundled root certificates are not used: their licence is not on the
  allowlist.

## Maintainer approval

The parts below are built and wait for the maintainer's review before this decision is accepted:

1. The new crate `archbuilder-assist`.
2. The new dependencies `ureq`, `rustls` and `rustls-native-certs`.
3. The temporary placement of the assistant host in the product.

## Consequences

- A user without a provider gets complete projects; a provider adds language and judgment.
- Results are repeatable, so they can be tested without a network.
- Buildings look alike: rectangular, with a central corridor. More variety means more figures, each
  with its own tests.
- The generator depends on the behavior of many commands. A command that changes its parameters breaks
  a generation test, which is intended.
- Elements carry no mark of their origin until provenance exists in the shared document crate.
- Provider formats change, so the adapters need upkeep. Recorded requests pin what is sent.
- Rule values age. A wrong value gives a wrong pre-check, therefore the source is shown and nothing is
  called compliant.

## Alternatives considered

**The model writes commands or code for the whole building.** Rejected: it would compute geometry,
could not run without a provider, and gives a different building each time. Errors appear only
after hundreds of commands.

**A trained plan generator.** Rejected: it needs training data with clear rights, runs heavy at the
user's side, and its output still has to be repaired into closed rooms and valid walls.

**A stochastic search over free room polygons** (evolutionary or tree search). Rejected for now: the time
to a valid result varies, small overlaps have to be repaired, and most of the search space is not a
building. It can later replace one stage, for example the filling of a band.

**A library of fixed plans.** Rejected as the core: it cannot follow a brief. Verified unit plans can
become another source of dwellings through groups (AB-ASSIST-025).

**One command that generates everything.** Rejected: a command cannot run other commands, and it would
repeat what the existing ones do.

## Reopen when

- A second product needs the assistant host or the provider adapters.
- Users need footprints that the corridor figure cannot make.
- The shared document crate records the origin of a transaction.
