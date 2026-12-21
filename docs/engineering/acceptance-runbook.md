# Acceptance runbook

How a reference workflow becomes an acceptance run on a housing fixture, which steps a machine can
judge today, and how a run is recorded. The workflows are in
[workflows.md](../product/workflows.md), the milestone they gate is in [roadmap.md](../roadmap.md),
the fixtures are in [fixtures/README.md](../../fixtures/README.md), the tests a person runs by hand are in
[manual-test-guide.md](manual-test-guide.md), and a capability is complete
only when its workflow steps pass on the fixtures ([ADR-0005](../adr/0005-housing-acceptance-and-independent-validation.md)).

The M1 exit criteria run WF-01, WF-02, WF-04 and WF-05 on fixtures A and B, WF-06 for group
placement and room computation, and the performance targets on fixture A. Both fixtures exist
(fixture A: [#51](https://github.com/ACKaraca/archbuilder/issues/51)); the steps fixture A runs, and
the ones it does not, are listed after WF-06.

## Kinds of step

Every step of a workflow is one of these, and a run names which:

| Kind | Needs | Evidence a run records |
|---|---|---|
| `headless` | the CLI, a built fixture, no window | the command's exit status and JSON answer, and the dump of `inspect` after it |
| `headless, untested here` | the same, but neither fixture exercises the step | the same, captured for that run |
| `window` | the application window and a person driving it | what the person saw, in one sentence, and any number the window shows |
| `tool` | a program outside this repository, or a person's eye on a drawing | the tool's report, or the drawing and what was checked in it |
| `blocked` | a capability that is not in the code yet | nothing; the row names what is missing |

A step is not `headless` because a command with a similar name exists: it is `headless` when a run
of it, on a fixture, produced the evidence the step asks for. The table below says which is which
as of this document.

## The headless gate

Two commands make up the gate that a batch of changes is expected to pass:

```sh
cargo build -p archbuilder-cli
cargo xtask fixture      # builds fixture B and compares it with fixtures/fixture-b/expected.json
cargo xtask fixture --name a   # fixture A, about two minutes: build, compare, reopen, validate
cargo xtask acceptance   # build, reopen, crash, ifc and mvp scenarios, PASS or FAIL each
```

`fixture` takes ten to thirty seconds and `acceptance` about half a minute on a laptop; both write
only under `target/`. `cargo xtask acceptance build|reopen|crash|ifc|mvp` runs one scenario. A failure names the command and the error code (for example `ab.cmd.floor_no_loop`
with the walls it was given) or the expectation that moved.

What the gate does not cover, and no headless run can: how a view looks, whether a gesture feels
right, undo across a batch, and anything a second program has to read.

## MVP: an empty project to a published PDF set

The `mvp` scenario of `cargo xtask acceptance` is the path a person takes to draw a small house,
driven only through the command set (recipe: [`xtask/src/mvp.rs`](../../xtask/src/mvp.rs),
expectations: [`fixtures/mvp/expected.json`](../../fixtures/mvp/expected.json); it takes under ten
seconds). It is the headless evidence for the steps that need no window; the same path by hand is
section 5.28 of [the manual test guide](manual-test-guide.md).

| Step | Kind | Commands | Evidence the scenario checks |
|---|---|---|---|
| 1. A new project from the template | headless | a saved project in millimeters, then `archbuilder.file.new_from_template`, `archbuilder.object.rename` | the project's structure and type counts in `inspect` |
| 2. Two storeys | headless | `archbuilder.storey.delete` (the template's upper two), `archbuilder.storey.add` with `"3.2 m"` | two storeys, two plan views |
| 3. Walls with typed lengths | headless | `archbuilder.wall.create` with `height` `"3.2 m"` and `thickness` `"150 mm"`, a clockwise shell with location line `exterior` | 11 walls; the exterior type keeps its 365 mm, the 150 mm partition gets a one-layer type of that thickness |
| 4. Doors and windows | headless | `archbuilder.door.place`, `archbuilder.window.place` | 4 doors, 5 windows |
| 5. A floor and a roof | headless | `archbuilder.floor.create` by walls, `archbuilder.roof.create` by walls | two slabs of 43.583 m², one roof |
| 6. Rooms with names | headless | `archbuilder.room.place` with number and name | five enclosed rooms: 21.528, 10.458, 10.458 (ground), 21.528, 21.528 m² (first) |
| 7. Annotations in the ground plan | headless | `archbuilder.annotation.wall_dimension`, `.tag` per door, `.text` | five annotations; the chain measures 9.0 m |
| 8. Door and room schedules | headless | `archbuilder.schedule.create` | four door rows, five room rows (and a totals line) in the CSV |
| 9. A section | headless | `archbuilder.view.create_section` | one section view |
| 10. Two sheets | headless | `archbuilder.sheet.create`, `archbuilder.sheet.place_view` | two sheets, three viewports (both plans on A-101, the section on A-201); the door schedule is not on a sheet (see below) |
| 11. Publish to PDF | headless | `archbuilder.file.publish_pdf` | two pages (one per sheet), no viewport skipped, a 9.0 m line measures 90.0 mm at 1:100 |
| 12. Save, reopen and compare | headless | a byte copy of the document opened by a second process | the lists, the objects, both schedule tables and `validate` equal; `inspect --check` has no findings |

The page measurement reads the PDF's drawing operators (the middle of an A1 sheet, so the border
and title block stay out) and merges straight segments that touch end to end; a plan at the wrong
scale fails it.

What the scenario found, and what stays open:

- **Closed.** None of the steps failed on the first run; the values above were checked by hand
  against the geometry (clear room sizes, wall thickness, slab outline) and in a rendering of the
  PDF. Two things look like defects and are the documented convention: a counter-clockwise shell
  with location line `exterior` puts the walls outside the baseline with their exterior faces
  inward (the exterior face is on the left of the baseline; fixture B draws counter-clockwise, which
  is why its rooms measure the full 4.95 m by 7.2 m), and a floor by walls follows the faces that
  look toward its area, so a slab of the house above is smaller than its outer outline (43.583 m²
  against 54 m²). The `mvp` recipe draws clockwise.
- **Open: schedules on sheets.** A door schedule cannot be placed on a sheet yet (sheet items are
  being built); the scenario's second sheet holds the section only. When schedule placement lands, add
  its command to step 10 of the recipe, the sheet's page count stays the same, and a row count of
  the schedule's table belongs in `expected.json`.
- **Open: revisions count per process.** Each `run` is a new process and a document's revision
  counts from its start, so a publication recorded by a CLI run carries revision 0; the record is
  only a freshness stamp within one process.

## WF-01 Set up a housing project

| Step | Kind | How it runs | Evidence |
|---|---|---|---|
| 1. Project from the housing template, project information | headless | `archbuilder.project.new` then `archbuilder.property.set` for `number`, `address` and `client` | the command answers; the project record in `inspect` |
| 2. Display units in millimeters and square meters | headless, untested here | `archbuilder.project.set_units` with the length and area units | the project record's unit settings |
| 3. Coordinate reference system, survey point, true north | headless, untested here | `archbuilder.coordinates.set` (AB-DATUM-014 to AB-DATUM-016) | the project record's base point, survey point, true north and geodetic reference |
| 4. Two buildings on one site, levels with storey flags and plan views | headless | `archbuilder.building.add`, `archbuilder.storey.add`, `archbuilder.level.set_elevation`; a new building brings its first storey and a new storey its plan view | the building, storey, level and view records in `inspect` |
| 5. Structural grid with labels, pinned | headless | `archbuilder.grid.create` per line, then `archbuilder.element.pin` | the grid records and their pinned flag |
| Acceptance: the spatial tree shows one site, two buildings and their storeys | headless on fixture A | `cargo xtask fixture --name a` | one site, two buildings of nine storeys each, the lowest at a negative elevation, in `inspect` |
| Acceptance: a coordinate query at a grid intersection | headless, untested here | `archbuilder.coordinates.query` at the intersection | the point in internal, project, survey and map coordinates |
| Acceptance: an IFC export of the empty project, read by an independent reader | headless for the export, `tool` for the read | `archbuilder-cli export-ifc`; the independent read is `tools/ifc-oracle/validate.py` of `arc-core` | the export's loss report; the reader's report |

## WF-02 Model the shell of a multi-storey block

| Step | Kind | How it runs | Evidence |
|---|---|---|---|
| 1. Exterior and party wall types with layers and core boundaries | headless, untested here | `archbuilder.type.duplicate` then `archbuilder.type.set` with `layers` and `core` | the type record's layers and thickness |
| 2. Walls by finish face and centerline, top constrained to the level above | headless | `archbuilder.wall.create` with `location_line` set to `exterior` or `center` and `top_level` | the wall's thickness, height and top level |
| 3. Floors by picking walls; a hip roof; walls bound to the roof as parapets | headless, untested here for the roof | `archbuilder.floor.create walls=…` (the walls in the order that closes the outline), `archbuilder.roof.create`, `archbuilder.wall.attach_top` | the floor's area and the walls its edges follow; the roof record |
| 4. Doors and windows from types and opening recipes | headless | `archbuilder.door.place`, `archbuilder.window.place` with a type name | the door and window lists: host, distance, width, height, sill |
| 5. Change a level elevation and a wall type's thickness | headless | `archbuilder.level.set_elevation`, `archbuilder.type.set` | the walls' heights and thickness after the change |
| Acceptance: dependent geometry changes in the same transaction | headless | one `run` invocation changes the level, then `inspect` reports the new heights | the wall heights and floor areas in the same dump |
| Acceptance: the thicker wall grows away from its line and inserts keep their face | headless | `archbuilder.type.set` then `inspect` | the wall thickness and the inserts' distance and sill |
| Acceptance: one undo restores the elevation and the geometry | window | there is no undo on the headless surface; the window's undo is the evidence | a person's note |
| Acceptance: the warnings register is empty or lists intended conditions | headless | `archbuilder-cli inspect <file> --check` | the `findings` list |

## WF-04 Author and load a door family

The family definitions, their packages and the family commands exist (ADR 0009); no fixture
exercises them yet, so each step is `headless, untested here`, and the plan-only symbols and the
editing panel are `window`.

| Step | Kind | How it runs | Evidence |
|---|---|---|---|
| 1. A door family from the wall-hosted template | headless, untested here | `archbuilder-cli family check` on a canonical text from the door starter | the check's report |
| 2. Reference planes, labeled dimensions, a frame depth expression | headless, untested here | the family's canonical text; the expression evaluator rejects a unit error or a cycle with the sub-expression | the check's report |
| 3. Frame and leaf solids, a host-cutting void, plan swing symbols | headless for the solids and the void, `window` for the plan symbols | `archbuilder.family_insert.place` cuts the host | the wall's opening in `inspect`; a person's note for the symbols |
| 4. Material slots and subcategories | headless, untested here | the family's canonical text | the check's report |
| 5. Test cases for minimum, typical and maximum sizes | headless, untested here | `archbuilder-cli family check` runs them | the check's report, with the constraints of a conflict |
| 6. Publish to a package and load it into the project | headless, untested here | `archbuilder-cli family publish`, `archbuilder.family.load`; a new version waits for `archbuilder.family.update_preview` and `archbuilder.family.update` | the package's checksum report; the project's family records before and after |
| Acceptance: the door exports as an IFC door with type, operation, void and fill | headless for the export, `tool` for the read | `archbuilder-cli export-ifc`, then the oracle | the loss report; the oracle's report |

## WF-05 Vertical circulation through all storeys

| Step | Kind | How it runs | Evidence |
|---|---|---|---|
| 1. A U stair by components with type rules | headless for the geometry, blocked for the type | `archbuilder.stair.create shape=u_turn` | the stair list: shape, risers, runs, stride |
| 2. Repeat the stair to the top storey; it owns its shaft opening | headless | one `archbuilder.stair.create` per storey; the opening cuts the floor above | the floor area above, reduced by the opening |
| 3. Automatic railings and wall-return extensions | headless, untested here | `archbuilder.railing.create` with `start_extension` and `end_extension` | the railing record |
| 4. An elevator; a ramp at the entrance | headless, untested here for the elevator, headless for the ramp | `archbuilder.elevator.create`, `archbuilder.ramp.create` | the elevator's shaft cuts in the floor areas; the ramp record and its slope check |
| 5. The headroom check | headless, untested here | `inspect --check` lists the stair's headroom finding | the `findings` list |
| Acceptance: each repeated stair has the riser count of its own height, or a warning | headless | `inspect` shows `risers`, `stride_ok`; `inspect --check` shows the warnings | the stair list |
| Acceptance: shaft openings cut every floor and follow the stair | headless | move the stair with `archbuilder.modify.move`, then `inspect` the floor area above | the floor area before and after |
| Acceptance: plan symbols, cut lines and walking lines on both levels | window | the plan view is drawn in the window | a person's note, or a view snapshot when the view pipeline can write one |
| Acceptance: the headroom report | headless, untested here | `inspect --check` | the `findings` list |

## WF-06 Rooms, areas and repeated apartments

| Step | Kind | How it runs | Evidence |
|---|---|---|---|
| 1. One apartment with walls, doors, furniture and rooms | headless without furniture | `archbuilder.room.place` at a point inside a closed region; furniture is AB-OPEN-015, not built | the room list: state, area, perimeter, volume |
| 2. Group the apartment and place it on every storey by level mapping | headless, untested here | `archbuilder.group.create`, `archbuilder.group.place` per storey, `archbuilder.group.exclude` and `archbuilder.group.set_exception` for room numbers (ADR 0010) | the instances' generated elements per storey in `inspect` |
| 3. Gross and net area plans, a color scheme | blocked | area plans are M2 | — |
| 4. Load the space program and compare | blocked | AB-SPACE-013 is not built | — |
| 5. Edit the group definition | headless, untested here | `archbuilder.group.edit` on one instance; every instance regenerates | the walls and rooms of every instance after the edit |
| Acceptance: every instance updates and permitted room numbers stay | headless, untested here | `archbuilder.group.edit`, then `inspect` | the room numbers and areas of the instances |
| Acceptance: room areas update everywhere and no room is stale | headless | move a wall with `archbuilder.modify.move`, then `inspect` the rooms | the room areas after the move |

## Fixture A: what runs headless

`cargo xtask fixture --name a` ([`fixture_a.rs`](../../xtask/src/fixture_a.rs), expectations
[`fixture-a/expected.json`](../../fixtures/fixture-a/expected.json)) builds the document and checks the
rows marked *runs*. The other rows are steps the recipe does not exercise; they are not blocked
unless the table says so.

| Step | On fixture A |
|---|---|
| WF-01 step 4 and its acceptance (two buildings, nine storeys each, a basement) | runs |
| WF-01 steps 1, 2, 3 and 5 (project information, units, coordinates, pinned grid) | not exercised: the recipe sets no information, keeps millimeters from `project.new`, and draws no grid |
| WF-01 acceptance: IFC export read by an independent reader | not run: the export writes the first building only and reports the other |
| WF-02 step 2 (walls constrained to the level above) | runs for the east end walls; the walls of the groups are unconnected at 2.8 m, see the README |
| WF-02 step 3 (floors; a roof) | floors by points and roofs by points run; walls bound to the roof and floors by picking walls do not |
| WF-02 step 4 (doors and windows from types) | runs, 118 doors and 212 windows |
| WF-02 step 5 (a level elevation changes) | runs for the build (each storey is lifted to its elevation); a change of an existing level after the walls stand is not exercised |
| WF-02 acceptance: the warnings register | runs: the task reads `inspect --check`, which reports no findings |
| WF-04 (door family) | not exercised: the fixture places catalog door types only |
| WF-05 steps 1, 2 and 4 (stair per storey, shaft openings, an elevator) | runs: 16 U stairs, 2 elevators, and the slab above a stair is smaller by its shaft |
| WF-05 steps 3 and 5 (railings, headroom) | not exercised |
| WF-06 step 2 (group the apartment, place it on every storey) | runs, 114 instances; the placement uses the storey of the single level of the definition |
| WF-06 steps 1, 3, 4, 5 (rooms, area plans, space program, group edit) | not exercised: fixture A has no rooms |

## Measurement

Numbers a run records come from the CLI, not from a person reading the screen:

- **Counts and derived values.** `archbuilder-cli inspect <file>` reports the walls, doors, windows,
  floors, rooms, stairs, curtain wall panels and mullions, the selection sets and the model
  statistics. `--check` adds the findings. The same dump is what `cargo xtask fixture` compares with
  `fixtures/fixture-b/expected.json`.
- **A step's own answer.** Each `run` invocation reports the revision it ran on and the objects it
  created, deleted and modified, so a step is evidenced by its own output.
- **Timings.** The two tasks print how long the build and each scenario took. The interactive and
  regeneration targets of [the architecture overview](../architecture/overview.md) are measured in
  the window, on fixture A, and are `window` evidence until a headless measurement exists.
- **Tolerances.** Lengths and areas are compared to 1 mm and 1 mm² in the fixture check; a step that
  compares drawings or exports states its tolerance where it is recorded.

## Recording a run

One record per run, as a comment on the tracking issue ([#50](https://github.com/ACKaraca/archbuilder/issues/50))
or, for a milestone, one record per milestone in the milestone issue. A record is a heading and a
table, so that two runs can be compared without reading either log:

```text
Run 2026-11-30 — b1e2f3a — Windows 11, 8 cores — fixture B
WF-01 step 5  headless  grid and pin        PASS  grids=5 pinned=5
WF-02 step 2  headless  walls by line       PASS  walls=12 heights[3.0, 3.0]
WF-02 acc. 3  window    undo of a level     PASS  "elevation and solids came back together"
WF-04 step 1  blocked   family editor       —     #8
```

- The heading holds the date, the commit the run was made on, the machine, and the fixture.
- One row per step: workflow and step, kind, what was run, the result, and the evidence. `PASS`,
  `FAIL` and `—` for blocked are the only results.
- A failing row says what would have to change, not only what happened.
- Numbers in a row are the ones the measurement section above names, in the units the fixture
  records.
- A run does not edit the fixtures. When the recipe has to change for a step to pass, the fixture,
  its `expected.json` and the runbook row change in the same pull request, and the run is repeated.
