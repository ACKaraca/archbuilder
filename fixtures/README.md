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
| A | two buildings on one site, eight storeys of different heights and a basement each, two cores per building, repeated apartment units, pitched and flat roofs, curved and straight walls | the full acceptance run, the performance targets and the export validation [`xtask/src/fixture_a.rs`](../xtask/src/fixture_a.rs), expectations [`fixture-a/expected.json`](fixture-a/expected.json) ([#51](https://github.com/ACKaraca/archbuilder/issues/51)) |
| B | a two-storey duplex, 10.0 m by 7.2 m, with a stair, one curtain wall, mirrored doors and four rooms | the fast gate on every batch of changes | [`xtask/src/fixture.rs`](../xtask/src/fixture.rs), function `build_b` |

A third recipe, the **MVP house**, is not a housing fixture of the release gates: a two-storey house of
9.0 m by 6.0 m drawn from a template to a published PDF set of two sheets (recipe
[`xtask/src/mvp.rs`](../xtask/src/mvp.rs), expectations [`mvp/expected.json`](mvp/expected.json),
scenario `cargo xtask acceptance mvp`). It is the end-to-end check of the authoring path; its steps
are in [the acceptance runbook](../docs/engineering/acceptance-runbook.md).

Fixture B is small enough to read through by hand: every room is a rectangle of the same size, the
stair sits in one corner and the grid has five lines. Fixture A is the one that finds scale
problems.

## Building and checking

```sh
cargo build -p archbuilder-cli        # the headless CLI the recipes drive
cargo xtask fixture                   # builds target/fixtures/fixture-b.archb and checks it
cargo xtask fixture --name a          # builds target/fixtures/fixture-a.archb, checks it, reopens it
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

## What fixture A contains

Two blocks on one site, 45 m apart (`Block A` at the origin, `Block B` offset by 45 m and 6 m). Each
block is a corridor 3 m wide with three apartments of 8.0 m by 5.5 m on each side and a core zone of 6 m by 6 m at its
west end that holds a stair and an elevator. Everything is made by `archbuilder.*` commands, one
`run` invocation per command, about 310 of them.

| Content | Count | How the recipe makes it |
|---|---|---|
| Buildings | 2 | `archbuilder.project.new`, then `archbuilder.building.add` for Block B |
| Storeys | 9 per building, 18 | a basement at -3.5 m (A) and -3.2 m (B), a ground storey at 0.0 m and seven levels above it; floor-to-floor heights 4.2, 3.0, 3.1, 3.0, 2.9, 3.0, 3.1 m (A) and 3.8, 3.0, 3.0, 3.2, 3.0, 3.0, 3.1 m (B); `archbuilder.storey.add` with an elevation, `archbuilder.level.set_elevation` |
| Model groups | 4 definitions, 114 instances | `Apartment` (a corridor wall with a door, a facade wall with two windows, one party wall) and `Core` (three walls and the lobby wall with a door) per block, each drawn once on the ground storey, `archbuilder.group.create`, the originals removed with `archbuilder.wall.delete`, then `archbuilder.group.place` per storey: six apartments per storey (the north side turned by half a circle) on the eight storeys above the basement, and the core on all nine |
| Walls | 434 in the list: 420 placed, 14 members of the four definitions | apartments 2 x 144, cores 2 x 36, basement shells 2 x 5, three open end walls per storey 2 x 24 (each with a window), curved lobby screens 2 x 1 |
| Doors, windows | 118 and 244 | the same counts include the definitions' own members |
| Curved walls | 2 | `archbuilder.wall.create` with `bulge` 0.3, a lobby screen in the corridor of each ground storey |
| Floors | 18, one per storey | `archbuilder.floor.create` by points, 372.6 m² on the basement; the stair cuts its shaft out of the slab above |
| Stairs | 16 | one U stair per storey below the top one, in each block |
| Elevators | 2 | one per block from the basement, stopping at every level |
| Roofs | 2 | `archbuilder.roof.create` by points: 30 degrees on Block B, the minimum slope of 1 degree on Block A (see below) |

`cargo xtask fixture --name a` compares the dump with [`fixture-a/expected.json`](fixture-a/expected.json)
(counts per kind, per list and per group, the storeys and extreme levels of each building, the curved
walls, the basement slab area, no findings), then reads the saved file with a second process and
checks that the dump is equal and `validate` passes. The dump is that of `inspect --check`, so the
expectation of no findings includes the open corners and overlapping walls the product reports.

### Sizes of the first build

Measured on a 4-core machine with the unoptimized `dev` profile, which is the profile the task runs.

| Measure | Value |
|---|---|
| Objects in the document | 1025 (434 walls, 244 windows, 118 doors, 114 group instances, 18 floors, 16 stairs) |
| File size | 1.05 MiB (1 101 824 bytes in the last run), 311 saves |
| Build, 311 commands | 25 s (11 s for Block A, 14 s for Block B) |
| `inspect --check` of the finished document | about 50 s, no findings: the per-wall net volumes and the floor cleanup lay out every storey (see below) |
| `cargo xtask fixture --name a`, end to end | about 2 min 10 s, four fifths of it in the two `inspect --check` runs |

The first build found a defect that the small fixtures hide: with groups in the document, reading the
doors of each wall of a storey read every door of the document once per wall, and `inspect` took over
five minutes. `spatial::children` now filters by owner before it tests group membership and
`cleanup::storey_deps` reads the doors and windows once; the same `inspect` takes about 50 s. The remaining
time is geometry: layers laid out per storey and the per-wall net volumes, in an unoptimized build.

### What fixture A leaves out or does differently

- **Walls of the groups have one height.** A group member keeps its stored top; a wall constrained to
  the level above would point at the wrong level on the other storeys. The wall members of the groups
  are 2.8 m tall (the least floor-to-floor height less the slab), whatever the storey's height. The
  east end walls are constrained to the level above as usual.
- **The flat roof is a roof of the minimum slope.** A roof needs at least one sloped edge, from 1 degree up;
  there is no roof of zero slope and no roof with a courtyard, which the scope of the issue lists.
- **The curved walls are single lobby screens**, not curved facades; a roof over a curved facade is not
  exercised.
- **Cores have no stair or elevator enclosure beyond three walls and a lobby wall;** the elevator's
  doors face the lobby wall and no shaft walls are drawn around the car.
- **The buildings have no rooms, grid or curtain walls**; apartments are not divided inside.
- **One group instance per apartment and storey**, so a storey takes six `group.place` calls; a group
  that spans several storeys would need the level mapping with several levels and is not used.
- **Each apartment has one party wall**: the south apartments on their west side, the north ones, turned by half a circle, on their east side, so each side ends in an ordinary wall.
- **IFC export writes the first building only** (the other is reported), so `--ifc` is not offered for
  fixture A yet.
- **The window cannot open it yet for measurement**: the interactive and regeneration targets of the
  overview are not recorded.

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
