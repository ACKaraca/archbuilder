# Housing fixtures

The reference fixtures that the acceptance scenarios run on. Both are defined in
[workflows.md](../docs/product/workflows.md) and required as release gates by
[ADR-0005](../docs/adr/0005-housing-acceptance-and-independent-validation.md).

A fixture is a **recipe, not a file**: a task builds the document from nothing through the command
set, so a fixture is also a test of the commands and of the headless path that drives them
(AB-AUTO-001, AB-AUTO-003). The built documents are written under `target/fixtures/`, which is not
committed; only the recipes and their expected contents are.

## The two fixtures

| Fixture | Shape | Run by | Recipe |
|---|---|---|---|
| A | two buildings on one site, eight storeys of different heights and a basement each, two cores per building, repeated apartment units, pitched and flat roofs, curved and straight walls | the full acceptance run, the performance targets and the export validation | not built yet ([#51](https://github.com/ACKaraca/archbuilder/issues/51)) |
| B | a two-storey duplex, 10.0 m by 7.2 m, with a stair, one curtain wall, mirrored doors and four rooms | the fast gate on every batch of changes | [`xtask/src/fixture.rs`](../xtask/src/fixture.rs), function `build_b` |

A third recipe, the **MVP house**, is not a housing fixture of the release gates: a two-storey house of
9.0 m by 6.0 m drawn from a template to a published PDF set of two sheets (recipe
[`xtask/src/mvp.rs`](../xtask/src/mvp.rs), expectations [`mvp/expected.json`](mvp/expected.json),
scenario `cargo xtask acceptance mvp`). It is the end-to-end check of the authoring path; its steps
are in [the acceptance runbook](../docs/engineering/acceptance-runbook.md).

Fixture B is small enough to read through by hand: every room is a rectangle of the same size, the
stair sits in one corner and the grid has five lines. Fixture A is the one that finds scale
problems; it needs a second building, curved walls and repeated units first.

## Building and checking

```sh
cargo build -p archbuilder-cli        # the headless CLI the recipes drive
cargo xtask fixture                   # builds target/fixtures/fixture-b.archb and checks it
cargo xtask fixture --out target/my   # writes the document somewhere else
cargo xtask fixture --ifc             # also writes an IFC4 file and prints its loss report
cargo xtask acceptance                # the headless acceptance scenarios (see below)
cargo xtask acceptance reopen         # just one of them (build, reopen, crash, mvp)
```

`cargo xtask fixture` needs the CLI beside its own binary or named by `ARCHBUILDER_CLI`. The build
takes ten to thirty seconds on a laptop: one `run` invocation per command, about thirty of them.

The task compares the built document with [`fixture-b/expected.json`](fixture-b/expected.json) and
names every difference. `cargo xtask acceptance` runs four scenarios and prints `PASS` or `FAIL`
for each:

| Scenario | What it establishes |
|---|---|
| `build` | the recipe produces fixture B from nothing and every expectation holds |
| `reopen` | a document saved by one process opens unchanged in the next: same identifiers, same save counter, `validate` passes |
| `crash` | a process killed while it saves leaves a document that opens and validates at the state before or after the save, over a range of kill moments |
| `mvp` | the MVP house goes from a template to a published two-page PDF that measures true scale, and its reopened copy equals the saved document |

The acceptance scenarios that need a window or a person are not in the task; they are listed per
workflow step in [the acceptance runbook](../docs/engineering/acceptance-runbook.md).

## What fixture B contains

| Content | Count | How the recipe makes it |
|---|---|---|
| Project, site, building | 1 each | `archbuilder.project.new` with millimeters, then `storey.delete` for the third storey and `building.rename` |
| Storeys | 2 | Ground Floor at 0.0 m and First Floor at 3.0 m, each with its plan view |
| Grid lines, pinned | 5 | `archbuilder.grid.create` for A, B, C and 1, 2, then `archbuilder.element.pin` |
| Wall types | 3 used | the built-in exterior cavity wall and the interior partition, placed by their name, and the curtain wall type `Duplex glazing` made by the recipe |
| Walls | 12 | seven on the ground floor (four exterior, a partition, a stub wall and its mirror), five on the first floor (the curtain wall, three exterior and a partition) |
| Doors | 5 | four on the ground floor (an entrance, two in the stubs and one in the partition) and one on the first floor |
| Windows | 3 | two on the ground floor and one on the first |
| Curtain wall | 1, 8 panels, 25 mullions | `archbuilder.curtain.type` with vertical lines at most 1.25 m apart and one horizontal line at 3.0 m, then `archbuilder.curtain.wall` on the whole south facade of the first floor |
| Floors | 2 | by picking the walls of each storey; the stair's shaft opening cuts 7.238 m² out of the first floor slab |
| Stair | 1, 17 risers | `archbuilder.stair.create` with a U shape from the ground floor to the first |
| Rooms | 4 | 101 and 102 on the ground floor, 201 and 202 on the first, each 35.64 m² and enclosed |
| Mirrored doors | 1 pair | `archbuilder.modify.mirror` of the stub wall together with its door across the duplex's long axis |

The numbers above are the ones in `expected.json`; a change to the recipe belongs with a change to
that file, and the reason belongs in the pull request.

## What the recipe deliberately leaves out

- **A sloped site.** Terrain, pads and cut and fill are specified as AB-SITE, which is phase 3;
  until then the site is the flat plane the project starts with.
- **Panel overrides.** Replacing a curtain wall panel with a door or a solid panel (AB-WALL-021) is
  part of WF-03, not of the fixture definition; the fixture keeps one plain glazed facade.
- **Roofs.** Fixture B stops at the top of the second storey. Roofs belong to fixture A, which is
  where the pitched and flat roofs of the definition are.
- **Furniture and component families.** Components and families are in the command set, but the
  recipe does not place them; the rooms carry no contents.
