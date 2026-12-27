# Assistance

This area specifies what the optional assistant does in ArchBuilder: answering questions about the
model, proposing documentation, checking against rules, generating early design options and
drafting data, always as previewed commands checked by the product's own engines. The suite rules
for levels, grounding, data handling, provenance and evaluation are in
[assistance](https://github.com/ACKaraca/arc-suite/blob/main/docs/architecture/assistance.md); the
panel itself is [AB-AUTO-015](18-automation-and-extensibility.md) and the protocol endpoint is
[AB-AUTO-006](18-automation-and-extensibility.md). No capability in this file is required for any
workflow; each has a manual and scripted path.

In the desktop application one conversation serves designing and editing. Without a model it
designs new buildings, and it carries out the common changes and answers the common questions about
a standing building from sentences in Turkish and English. A model adds free wording and requests
with conditions. Conversations are kept per document file in the user data folder, never in the
document.

Without a model nothing is guessed: a name that fits several rooms is asked with the rooms listed,
and a number, a storey or "all" is enough as a reply; a missing side or size is asked; words that
were not understood are named; what was assumed is stated.

A standing building, designed or drawn by hand with straight walls, changes in terms of
architecture: rooms (size, division, joining, use, doors between them, furniture), dwellings of
the ground storey that become shops, walls, windows and
doors by room, side, storey or building, storeys (copy, whose dwellings and rooms count on, removal, height), stairs and
elevators through all storeys, the roof, balconies, the
length of the building, and what stands beside it: garage, carport, terrace, veranda, pool and
walls in the garden or around the plot. The tools compute the geometry, run ordinary commands and answer with the
areas before and after and the warnings that are new. What does not fit is refused or left out with
its reason. "A little larger" without a figure is about 15 % more for the room, taken inside the building,
and rooms the person names keep their size. What is built onto the house keeps to the plot, and the
answer says where less than the usual distance to its boundary is left. Paving, parking spaces and
plants make room for it; only buildings, walls and the plot line refuse, and an entrance keeps its
path. A garage takes the parking space beside the house and counts as one. A storey on a house without
a stair comes with one, in a room that is given up when no other place is large enough, and the house
keeps one kitchen and one living room; the roof of a garage or a porch stays where it is. A garage has a door into the
hall, utility room or kitchen behind it, of the fire door type where the project has one; the wall
around the plot has gates at the drive and the path. Areas, counts, window sides
and the entrance are quoted from one list of figures read from the model. A room with a new use is
furnished for it, and no piece stands in front of a door or leaves less than 0.9 m to pass. No wall
moves so far into a hall that less than 0.9 m is left, and a hall that gets narrower is told. Sockets,
switches, boards, radiators and boilers whose wall goes hang on the nearest wall of their room, or are
taken away and told, and a new room gets a light with a switch where the others have them. A
request that ends at its limits closes with what was changed and what is open. A message written
while a proposal is open goes on from it: the next proposal holds both. "Undo it, it was better
before" takes back what the assistant applied last, or the last few, unless the person changed the
model since; then the answer names what would be lost. "Can you make it three shops?" after a design designs the same building again
with that number, in place of the one before.

## Assistance layers

Assistance comes in the two layers of the suite ([assistance layers](https://github.com/ACKaraca/arc-suite/blob/main/docs/architecture/assistance.md#assistance-layers)).

| Layer | In this product |
|---|---|
| Open layer, without a model | The planner, the building types, rule sets and checks, the sentence reader and the edits of a standing building. No provider, network or account |
| Open layer, with the user's model | Everything above with free wording, steering and requests with conditions. The model is a local runtime, a provider with the user's own API key (AB-ASSIST-045), an organization endpoint, or an external assistant program connected over the Model Context Protocol |
| Member service | Optional, operated outside the repositories and used with a membership (AB-ASSIST-048). Its agents work with the same tools, which ArchBuilder runs, checks and shows for approval |

- The open layer is part of this repository and of every release build. Every capability in this file
  is offered in it when its task suite passes; none is reserved for the member service.
- The service's longer agent runs are aimed at tasks with many dependent steps: whole buildings
  developed over several rounds of findings (AB-ASSIST-035, AB-ASSIST-039, AB-ASSIST-044), layout,
  massing and unit-mix options (AB-ASSIST-021 to AB-ASSIST-025), drawing sets brought up to date
  after large edits (AB-ASSIST-040) and existing conditions from drawings and scans (AB-ASSIST-030,
  AB-ASSIST-031).
- The geometry rule holds in both layers: a coordinate that no tool returned in the same run is
  refused, whichever model or agent sent it.
- The assistant host of ArchBuilder is in this repository until it moves to `arc-app`
  ([ADR 0011](../../adr/0011-generative-design.md)). The service client is built once, in `arc-app`,
  so AB-ASSIST-048 follows that move.

## Domain objects

| Object | Key properties | Relationships |
|---|---|---|
| Assistance request | Text, level, scope (selection, storeys, views, documents), protected elements, base revision | Produces answers or proposals |
| Proposal | Items, invocations, change summary, checker findings, citations, assumptions, status | Bound to a base revision; applied as one transaction group |
| Design brief | Site, envelope limits, program lines (use, count, area range), adjacency requirements, locks, units | Input of the layout and massing option engines |
| Layout candidate | Room polygons per storey, measured areas, violations, assumptions, status (feasible, unknown, invalid), engine version | Produced for a design brief; previewed in temporary views; converted by proposal |
| Rule draft | Rules in the project's rule-set form, source clause citations, test results | Saved as a rule set (AB-AUTO-013) after review |
| Building plan | Storeys of cells, doors, stairs, elevators, shafts, metrics, findings, seed | Made from a design brief and a rule set; becomes command steps |
| Provenance mark | Origin, proposal, revision | On elements created or changed by an applied proposal until reviewed |

## Questions and guidance

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-001 | Model questions | The user asks about the model ("which apartments on level 3 exceed 95 m² net", "doors without a fire rating in the cores"); the assistant answers from object and schedule queries, lists the matching elements as citations that select them, and offers the result as a selection set. Counts and areas come from queries and quantity rules, never from the model's own arithmetic. | T2 | 3 |
| AB-ASSIST-002 | Schedule and quantity questions | Answers about quantities, areas and counts cite the schedule or quantity rule (AB-SCHED-012) and the revision they were computed from; when no schedule answers the question, the assistant proposes a schedule definition that the user previews and adds. | T2 | 3 |
| AB-ASSIST-003 | Command and concept guidance | The assistant explains how to perform a task with the product's commands, cites help pages, and opens the relevant command with parameters filled for the user to complete; it explains concepts such as types and instances and the three editing contexts in the interface language. | T2 | 3 |
| AB-ASSIST-004 | Model health review | On request or before publishing, the assistant runs the warnings register and integrity audit (AB-DATUM-031, AB-DATUM-033), groups findings by cause (duplicate instances, overlapping walls, unjoined walls, unbounded rooms, orphaned annotation), explains each group with its elements, and proposes fixes per group; the audit runs again on the previewed result. | T2 | 3 |
| AB-ASSIST-005 | Option and version narratives | For two design options (AB-PHASE-009) or two versions (AB-COLLAB-004), the assistant writes a summary of what differs (elements added, removed and changed, area and count deltas from schedules) with each statement cited to elements or schedule rows. | T3 | 3 |

## Editing by intent

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-006 | Bulk property edits | A request such as "set the doors of the stair cores to EI60 and self-closing" becomes a proposal of parameter edits on the elements in scope; instance or type edits are shown separately, type edits list every affected instance, and values pass the parameter types and rule sets before preview. | T3 | 3 |
| AB-ASSIST-007 | Element edits by intent | Requests to place, move, align or change elements ("set the windows on this storey to 120 cm wide, leave the stair untouched") become proposals of the product's modeling commands within the stated scope; protected elements and elements outside the scope are never changed, and joins and hosted openings are shown in the preview. | T3 | 3 |
| AB-ASSIST-008 | Naming, numbering and classification | The assistant proposes names, numbers (AB-PARAM-015) and classification codes (AB-PARAM-016) for types and elements following the project's naming standard and classification system; the data dictionary lookup (AB-PARAM-017) validates codes and the naming rules check the result. | T3 | 3 |
| AB-ASSIST-009 | Script and graph drafting | The assistant drafts a Python script or a node graph for a repetitive task, shown as source or as a graph with an explanation; it runs only when the user starts it, after the static check, under the script's own permissions. | T3 | 3 |

## Documentation proposals

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-010 | Tagging and dimensioning | For chosen views the assistant proposes tags (AB-ANNO-009) and dimension strings for walls, openings and grids following the project's dimensioning conventions; collision-free placement (AB-ANNO-010) positions them, and the anchoring and overlap checks run on the preview. | T3 | 3 |
| AB-ASSIST-011 | Views and sheets | From a request such as "plans, sections and a door schedule for building B at 1:100", the assistant proposes views from templates, sheets with viewports (AB-SHEET-007), numbering by the project's sheet standard and title-block values; sheet-fit and numbering checks report problems before apply. | T3 | 3 |
| AB-ASSIST-012 | Schedule setup | The assistant proposes schedule definitions (fields, filters, grouping, totals) from a description and the project's schedule templates, previewed as the resulting table. | T3 | 3 |
| AB-ASSIST-013 | Specification draft | From the types and materials in the model and the project's specification template, the assistant drafts specification sections as a text document in which every clause links to the types it covers; a consistency check lists types without a section and sections without a type, and keynotes (AB-ANNO-011) map to the sections. | T3 | 4 |

## Checking and coordination

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-014 | Rule drafting from requirements | From a requirement the user writes or a clause from an attached document, the assistant drafts rules in the project's rule-set form (AB-AUTO-013) or as an IDS specification, each rule citing its source clause; the draft runs against the model and a test fixture and is saved only by the user. | T3 | 3 |
| AB-ASSIST-015 | Findings explained | After a rule set or IDS validation runs (AB-AUTO-013, AB-IO-009), the assistant explains each finding with the rule, the clause it encodes and the violating elements, groups findings with one cause, and proposes fixes that the same rules check again; it never states that the design complies. | T3 | 4 |
| AB-ASSIST-016 | Clash triage | For interference results (AB-LINK-012), the assistant groups clashes by likely cause (one element against many, a type against a type, a level offset), proposes a responsible party and priority per group from the project's rules, and drafts BCF issues (AB-LINK-013) with viewpoints for the user to issue; the interference check runs again on any proposed fix. | T3 | 3 |
| AB-ASSIST-017 | Exchange readiness | Before an IFC exchange the assistant runs export self-validation, IDS validation and the loss report (AB-IO-019, AB-IO-009, AB-IO-017), explains every loss and missing value, and proposes mapping configuration changes (AB-IO-006) and property values; the export validation runs again on the preview. | T3 | 3 |
| AB-ASSIST-018 | Import cleanup | After an IFC, DWG or DXF import the assistant explains the loss report and proposes the conversion of generic or preserved elements to native kinds where the import rules allow it (AB-IO-007), listing what each conversion keeps and drops. | T3 | 3 |
| AB-ASSIST-019 | Accessibility and egress pre-check | The assistant sets up and runs travel-path, headroom and occupant-load checks (AB-CIRC-007, AB-CIRC-016, AB-SPACE-009) against the rule data of the project, and explains the findings with the paths and rooms involved; results are a pre-check, never a compliance statement. | T3 | 4 |

## Early design

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-020 | Layout option engine | A deterministic engine takes a design brief (storey envelopes, fixed cores and obstacles, program lines with counts and hard area ranges, required adjacencies, circulation allowance, locked rooms) and returns up to a set number of room layout candidates within a time limit, each with measured areas, violations and a status: feasible, unknown when the search ended without a result, or infeasible only when the total area provably does not fit. It runs without an assistant, headless and in the application. | T3 | 4 |
| AB-ASSIST-021 | Brief to program | The assistant turns a written brief or an attached room schedule into a design brief: program lines, area ranges, adjacencies and preferences, with hard requirements and preferences kept separate and every line citing the brief text; the user edits the brief before any option is generated. | T3 | 4 |
| AB-ASSIST-022 | Layout candidate review | Candidates open in temporary plan and 3D views that never write to the model; the user compares, pins, rejects or locks a room in place for the next run, and rejected layouts are excluded from later runs. Candidates bound to an older revision or brief are marked stale and cannot be applied. | T3 | 4 |
| AB-ASSIST-023 | Candidate to construction | An accepted candidate becomes a proposal of native rooms, walls of the project's chosen types, doors between required adjacencies and floors; room boundaries are recomputed from the resulting walls, and a candidate whose measured areas or adjacencies no longer hold after wall thickness is reported with the differences before apply. | T3 | 5 |
| AB-ASSIST-024 | Massing options from a brief | From a site with property lines, setbacks and height envelopes (AB-SITE-007, AB-SITE-008) and a program, the assistant proposes massing options as mass commands with mass floors (AB-MASS-036 to AB-MASS-045); envelope containment and program comparison (AB-MASS-044) check every option, and options are stored as design options (AB-PHASE-006). | T3 | 4 |
| AB-ASSIST-025 | Repeated unit placement | The assistant proposes placements of the project's verified apartment and core groups across storeys and buildings to meet a unit mix, with shaft alignment between storeys and locked placements kept; overlap, room-area and alignment checks run on the full resulting model before apply. | T3 | 4 |
| AB-ASSIST-026 | Energy and daylight pre-check | The assistant prepares the analysis model (AB-PERF-001, AB-PERF-005), runs energy and daylight analyses with the project's weather and material data, explains the results, and proposes variants (glazing ratio, shading depth) as design options whose metrics come from re-running the same analyses. | T3 | 4 |

## Whole-building generation

The engine is described in [generative design](../../architecture/generative-design.md). Rows
AB-ASSIST-020 to AB-ASSIST-025 cover options inside a given model; the rows below create a project.

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-035 | Project from an empty brief | The user picks a building type, or nothing, and gets a complete project: storeys, grids, walls with types, doors, windows, floors, stairs, elevators, shafts, roof, named and numbered rooms, and railings. On request a preliminary structure (columns hidden in the walls on the axes of the building, beams, foundations) and preliminary services (pipes, heating or air, lighting and power) are added to a building, designed or drawn, without making twice what stands. Site works (plot line, terrain, pads, paths, parking, planting) and missing drawings (dimensioned plans, sections, elevations, schedules, a site plan, and structural, mechanical and electrical plans with a panel schedule where those stand) are added the same way; services plans are named after the storeys they show, and the site plan names pools and terraces. Stairs of tall buildings are enclosed, with fire lobbies and an elevator for the fire service where the rules ask for them. Every open field of the brief has a default for the type. No provider, network or account is needed. | T3 | 4 |
| AB-ASSIST-036 | Building types | House, apartment block, estate, office, school, clinic, public building, hotel and dormitory each have a default brief and a room program as editable data. The plan is a bar, an L, a U, a T or a ring around a court, chosen by the user or by size and site; a house is a bar or an L. A brief that cannot be built is refused with the limit it breaks and the nearest size that fits. | T3 | 4 |
| AB-ASSIST-037 | Repeatable generation | The same brief, rule set and seed give the same commands in the same order. The report states all three, and another seed gives another option. | T3 | 4 |
| AB-ASSIST-038 | Rule sets for generation | Room sizes, corridors, stairs, railings, elevators, setbacks, travel distances, occupant loads, daylight and parking come from a selectable rule set. Each value shows its unit, its source and whether it was checked against that source; a project can use its own file. Unconfirmed values are listed in every report that used them. | T3 | 4 |
| AB-ASSIST-039 | Checks and ranking of generated plans | Each option shows its findings, metrics (gross and net area, efficiency, unit mix, travel distance, parking need) and a score. Hard rules are never outweighed by the score. After building, rooms are measured in the document and differences are reported. The result is a pre-check and never a statement of compliance. | T3 | 4 |
| AB-ASSIST-040 | Drawing set of a generated project | Generation adds dimensions, tags, two sections, four elevations, a 3D view, door, window and room schedules, and numbered sheets at a scale that fits (services plans with symbols, systems told apart by line and color, sizes and home runs, room names and a legend), dimensions without units, all texts in the language of the project whatever language the person asks in, and can publish the PDF and the IFC file in the same run. After an edit that changes the building the set is brought up to date: every storey keeps its plans, nothing on a sheet overlaps or leaves the frame, no sheet or view is empty and the numbers follow the storeys. | T3 | 4 |
| AB-ASSIST-041 | Generated estates | Several apartment blocks, or detached, twin or row houses, are placed on a site with the gaps and setbacks of the rule set, each with its own storeys. One building keeps to its plot, also between neighbors, and turns to the side its street is at. A house can have a room list with names, areas, storeys, wished sides and rooms that belong to a bedroom. The kinds of buildings are drawn once, with their count. Plot, planting and parking are added as far as the site commands exist, and the parking spaces needed are reported in any case. | T3 | 5 |
| AB-ASSIST-042 | One undoable generation | Building runs in one undo group. A failed step or a cancellation leaves the document as it was. Applying a proposal to a document that has changed since the preview is refused. | T3 | 4 |
| AB-ASSIST-043 | Brief from a sentence | A written request ("five storeys, 20 apartments, mostly two bedrooms") becomes a brief that the user can edit before any option is made. Without a provider, a keyword reader understands types, storeys, areas and counts of dwellings and main rooms in English and Turkish and names the words it did not understand; with one, the assistant writes the brief and states its assumptions. | T3 | 4 |
| AB-ASSIST-044 | Steering and editing a generated project | The assistant compares options, explains findings, chooses with the user and changes the result through commands. Only undoable document commands are open to it, and a coordinate that no tool returned in the same run is refused. | T3 | 4 |
| AB-ASSIST-045 | Provider connection | The user sets the format (chat-completions or Messages), address, model and key; the name of an environment variable with the key is the advanced choice. Local runtimes work without a key. A saved key is kept for its address in the operating system's credential store, or for the session without one; only its last four characters are shown, the request can be inspected before it is sent, and turns, tokens and changes have limits. | T3 | 4 |
| AB-ASSIST-046 | Headless generation | The command line makes a project from flags or a brief file and prints the brief, metrics, findings and skipped steps as JSON, with optional PDF and IFC output. A dry run writes nothing. | T3 | 4 |
| AB-ASSIST-047 | Furnishing generated rooms | Bedrooms, living rooms, kitchens, wet rooms and workplaces get furniture and fixtures from the family library, clear of doors and of each other; an accessible toilet or bathroom keeps a turning circle of 1.5 m and free space beside the toilet. What does not fit is left out and counted. | T3 | 5 |
| AB-ASSIST-048 | Assistance service connection | The user can sign in to an assistance service from the assistant panel and choose it for a conversation in place of a model of their own. The panel names the active layer, shows the operator's data terms before the first request and the remaining allowance after each one. Document tools the service requests run in ArchBuilder under the same limits, checks and approval as any proposal. Nothing is sent before sign-in, signing out returns to the open layer, and no other capability needs the service. | T3 | 5 |

## Content and data

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-027 | Family from a description | From a description ("a 900 by 2100 single-leaf door with a 50 mm frame and a vision panel"), the assistant drafts a declarative family with reference planes, parameters, forms and types; the family's parameter test cases (AB-FAM-010) and geometry validity checks run before the user opens it in the family editor. Simple extruded and swept components are in scope; complex freeform components are not. | T3 | 3 |
| AB-ASSIST-028 | Family from a data sheet | From an attached manufacturer data sheet the assistant drafts a family's type table (AB-FAM-019), dimensions, properties and classification, citing the page and table of every value; values the assistant cannot read with certainty are left empty and flagged for the user. | T3 | 4 |
| AB-ASSIST-029 | Cost and carbon estimate | The assistant maps model materials and types to the project's cost items (AB-SCHED-015) and carbon coefficients (AB-SCHED-014, AB-PERF-025), proposing mappings for unmapped items as assumptions with their source; quantities come from the quantity rules, totals from the estimate engine, and the report lists every assumption and unmapped item. | T3 | 4 |

## Existing buildings

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-030 | Drawing to model | On a linked DWG, DXF or vector PDF plan (AB-LINK-005, AB-LINK-007), the assistant proposes walls, openings, columns and rooms from the linework through drafting-to-model conversion (AB-ANNO-026), with wall types chosen from thickness and hatching and every proposed element traced to its source lines; room closure and join checks run on the preview. | T3 | 4 |
| AB-ASSIST-031 | Scan and photograph to model | From a point cloud (AB-LINK-006), a raster scan of a drawing or site photographs, the assistant proposes walls, floors and openings for existing conditions with deviation from the source shown per element. | T3 | 5 |

## Building systems

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-032 | Services route options | Between chosen equipment and terminals, the assistant proposes duct, pipe or cable-containment routes that the product's sizing and interference checks evaluate, presented as options with lengths, fitting counts and clashes. | T3 | 5 |
| AB-ASSIST-033 | Structural layout options | From a grid, storeys and spans, the assistant proposes column and beam layouts from the project's member types, checked by the analytical model generation and checks (AB-ANALYT-001, AB-ANALYT-009) and exchanged for analysis by the user; member sizes are never presented as designed. | T3 | 5 |

## Review and provenance

| ID | Capability | Behavior | Tier | Phase |
|---|---|---|---|---|
| AB-ASSIST-034 | Assisted content review | Elements carrying a provenance mark are shown with a distinct overlay and filter; the user reviews them in a list and clears the mark, and publishing a sheet set or exporting IFC reports any unreviewed elements on the published sheets or in the export before it proceeds. | T3 | 3 |

## Readiness

Readiness classes are defined in
[assistance](https://github.com/ACKaraca/arc-suite/blob/main/docs/architecture/assistance.md#readiness-classes).

| Class | ID | Checked by | Depends on |
|---|---|---|---|
| R1 | AB-ASSIST-001 | Object queries, schedules | AB-AUTO-006, AB-AUTO-015, AB-SCHED-001 |
| R1 | AB-ASSIST-002 | Quantity rules | AB-SCHED-012, AB-SCHED-013 |
| R1 | AB-ASSIST-003 | Command schemas | Command catalog and help in both languages |
| R1 | AB-ASSIST-004 | Warnings register, integrity audit | AB-DATUM-031, AB-DATUM-033 |
| R1 | AB-ASSIST-005 | Option comparison, version comparison | AB-PHASE-009, AB-COLLAB-004 |
| R1 | AB-ASSIST-006 | Parameter types, rule sets | AB-PARAM-001, AB-AUTO-013 |
| R1 | AB-ASSIST-007 | Joins, hosting, warnings register | Modeling commands of the element kinds |
| R1 | AB-ASSIST-008 | Data dictionary lookup, naming rules | AB-PARAM-015 to AB-PARAM-017 |
| R1 | AB-ASSIST-009 | Static check of scripts and graphs | AB-AUTO-004, AB-AUTO-009 |
| R1 | AB-ASSIST-010 | Anchoring and overlap checks | AB-ANNO-009, AB-ANNO-010 |
| R1 | AB-ASSIST-011 | Sheet fit and numbering checks | AB-SHEET-007, view templates |
| R1 | AB-ASSIST-012 | Schedule preview | AB-SCHED-001 |
| R1 | AB-ASSIST-013 | Type and section consistency check | AB-ANNO-011, a project specification template |
| R1 | AB-ASSIST-014 | Rule-set test run | AB-AUTO-013, AB-IO-009 |
| R2 | AB-ASSIST-015 | Rule sets and IDS validation | Encoded rule data for the project's codes and standards |
| R1 | AB-ASSIST-016 | Interference check | AB-LINK-012, AB-LINK-013 |
| R1 | AB-ASSIST-017 | Export self-validation, IDS, loss report | AB-IO-006, AB-IO-009, AB-IO-017, AB-IO-019 |
| R1 | AB-ASSIST-018 | Import validation, loss report | AB-IO-007, AB-IO-017 |
| R2 | AB-ASSIST-019 | Travel-path and occupant-load checks | AB-CIRC-007, AB-CIRC-016, AB-SPACE-009, rule data |
| R2 | AB-ASSIST-020 | Its own acceptance check of candidates | Room boundaries, area rules (AB-SPACE-002, AB-SPACE-011) |
| R1 | AB-ASSIST-021 | Brief validation (ranges, conflicting locks) | AB-ASSIST-020 |
| R2 | AB-ASSIST-022 | Candidate acceptance check | AB-ASSIST-020 |
| R2 | AB-ASSIST-023 | Room boundary recomputation, joins, program comparison | AB-ASSIST-020, AB-SPACE-013, wall and door commands |
| R2 | AB-ASSIST-024 | Envelope containment, program comparison | AB-SITE-008, AB-MASS-036 to AB-MASS-045, AB-PHASE-006 |
| R2 | AB-ASSIST-025 | Overlap, room-area and shaft alignment checks | AB-PHASE-011, a verified group library |
| R2 | AB-ASSIST-026 | Energy and daylight analyses | AB-PERF-017, AB-PERF-034, bundled or user weather and material data |
| R1 | AB-ASSIST-027 | Family parameter test cases, geometry validity | AB-FAM-004 to AB-FAM-010, canonical text form |
| R1 | AB-ASSIST-028 | Type table validation, user confirmation of flagged values | AB-FAM-019 |
| R2 | AB-ASSIST-029 | Quantity rules, estimate engine | AB-SCHED-014, AB-SCHED-015, AB-PERF-025, cost and carbon data |
| R2 | AB-ASSIST-030 | Room closure, joins | AB-ANNO-026, AB-LINK-007 |
| R2 | AB-ASSIST-039 | Its own checks of plan and document | AB-ASSIST-038 |
| R2 | AB-ASSIST-041 | Overlap and setback checks | AB-ASSIST-036, AB-SITE-007 |
| R2 | AB-ASSIST-047 | Overlap and door clearance checks | The family library |
| R2 | AB-ASSIST-048 | Test server of the service contract, task suite of the open layer | The assistance service contract and its client in `arc-app` |
| R3 | AB-ASSIST-031 | Deviation from source | AB-LINK-006, segmentation of point clouds |
| R3 | AB-ASSIST-032 | Sizing, interference check | AB-HVAC-041, pipe sizing, AB-LINK-012 |
| R3 | AB-ASSIST-033 | Analytical model checks | AB-ANALYT-001, AB-ANALYT-009 |
| R1 | AB-ASSIST-034 | Provenance query | Provenance marks in `arc-core` |
| R1 | AB-ASSIST-035 | Tiling check of the plan, room enclosure, integrity audit | Modeling commands of the element kinds |
| R1 | AB-ASSIST-036 | Brief validation, program check | AB-ASSIST-035 |
| R1 | AB-ASSIST-037 | Comparison of the command lists | AB-ASSIST-035 |
| R1 | AB-ASSIST-038 | Rule file validation | Rule values with sources |
| R1 | AB-ASSIST-040 | Sheet fit, export self-validation | View, schedule, sheet and publishing commands |
| R1 | AB-ASSIST-042 | Revision check, undo test | Undo groups in `arc-core` |
| R1 | AB-ASSIST-043 | Brief validation | AB-ASSIST-035 |
| R1 | AB-ASSIST-044 | Command schemas, permission filter, document checks | AB-ASSIST-042, AB-ASSIST-045 |
| R1 | AB-ASSIST-045 | Recorded requests and replies | An HTTP client on the licence allowlist |
| R1 | AB-ASSIST-046 | Exit status and report | AB-ASSIST-035 |

## Evaluation

The assistance task suite is built from the [reference workflows](../workflows.md) on the housing
fixtures: WF-06 (AB-ASSIST-001, AB-ASSIST-002, AB-ASSIST-020 to AB-ASSIST-025), WF-07
(AB-ASSIST-010 to AB-ASSIST-012), WF-08 (AB-ASSIST-002, AB-ASSIST-029), WF-10 (AB-ASSIST-030),
WF-11 (AB-ASSIST-005), WF-12 (AB-ASSIST-016), WF-13 (AB-ASSIST-014, AB-ASSIST-015, AB-ASSIST-017)
and WF-04 (AB-ASSIST-027). Each task's acceptance check uses the checkers named above, and the
thresholds are recorded with the suite ([OQ-15, OQ-25](../open-questions.md)).
