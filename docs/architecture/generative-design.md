# Generative design

This document describes how ArchBuilder produces a complete building project from a short brief, or
from no input at all, and how a connected language model takes part. The decision and its
alternatives are in [ADR 0011](../adr/0011-generative-design.md); the capability rows are
AB-ASSIST-035 to AB-ASSIST-047 in [assistance](../product/capabilities/32-assistance.md). What is
built today is in [status](../status.md).

## Principles

1. **The engine works alone.** Planning, checking and building need no model, no network and no
   account. Every open field of a brief has a default for its building type, so an empty brief is a
   valid request.
2. **The model never computes geometry.** It fills the brief, compares and steers options, criticizes
   results and edits through commands. Coordinates come from the engine or from the document.
3. **The result is an ordinary project.** Walls, doors, rooms, views and sheets are created by the
   same commands a user runs. Nothing marks the building as closed or special, and every element can
   be edited afterwards.
4. **One step to undo.** All commands of one generation form one undo group.
5. **Same input, same output.** A brief, a rule set and a seed give the same commands in the same order.
6. **A pre-check, not a certificate.** Rules are data with a stated source. The product never says that
   a design complies with a regulation.

## Overview

```
 text --> [assistant] --> brief --> complete --> planner --> plans --> checks, score --> options
                            ^                                                              |
          form, file, CLI --+                                                       choose |
                                                                                           v
 document <-- one undo group <-- runner <-- command steps <-- emitter <---------------- plan
```

| Part | Input | Output |
|---|---|---|
| Brief | Form, file, command line or assistant | Building type, storeys, areas, units, rooms, site, rule set, seed |
| Completion | Brief, rules | The same with every field set and clamped to its range |
| Planner | Completed brief, rules, seed | A plan: storeys tiled with cells, doors, stairs, elevators, shafts, balconies |
| Checks and score | Plan, rules | Findings and metrics; a total from 0 to 1 |
| Emitter | Plan | An ordered list of command steps with named references |
| Runner | Steps, registry, document | The changed document, or the unchanged one after a failure |
| Assistant | Text, tools | A proposal: brief, plan, extra steps, findings |

Everything except the network client lives in the headless crate `archbuilder-assist`. It uses the
command registry and the model for reading. It does not depend on the interface or on the exchange
crate; PDF and IFC export are commands of the registry that the host passes in.

## Brief

| Field | Meaning |
|---|---|
| `building_type` | `house`, `apartment`, `estate`, `office`, `school`, `clinic`, `public`, `hotel`, `dormitory` |
| `storeys`, `storey_height`, `gross_area`, `roof` | Size of one building, and a `flat`, `pitched` or `gable` roof |
| `shape` | Form of the plan: `automatic`, `bar`, `l`, `u`, `courtyard`, `t`; a house is a bar or an L |
| `units`, `unit_mix`, `bedrooms` | Dwellings and their sizes |
| `shops`, `shop_count` | Shops on the ground storey of a block, in the place of the dwellings toward the street |
| `street` | The side of the site where the street is, the south when left out: the entrance and the shops look there, also when a building stands along a narrow plot. An entrance or a shop that has no room there is on another side, and a remark names it |
| `main_rooms` | How many of the rooms the building is for: classrooms, guest rooms, offices, examination rooms |
| `attached` | Houses of an estate: detached, twin or in rows; one building: free, or built up to one or both side borders of its plot, which then has a border line also when `site` is left out |
| `protected_stairs` | Fire doors and lobbies also where the height does not ask for them |
| `balconies`, `furnished` | Whether balconies and furniture are made |
| `occupants` | Pupils or staff, where the program depends on them; an office gets a desk for each, counted in the result (`desks`; the answer says when they are fewer), and meeting rooms in proportion. Open offices of the list without an area are sized for them |
| `buildings`, `site` | Number of buildings and the plot, which is a limit for the building |
| `rooms` | Rooms of one house or of a building with a room list; one with the name or the kind of a usual room takes its place. In a house also the bedroom a bathroom or dressing room belongs to (a dressing room without one belongs to the main bedroom) (`of`) and the side of the site a room looks to (`side`) |
| `only_these_rooms` | `rooms` is the whole list: only an entrance hall, corridors, stairs and toilets are added, and the size follows from the rooms |
| `rules`, `language`, `seed` | Rule set, language of names, repeatability |

Unknown fields and values out of range are refused with a message that names the field. A sentence in
English or Turkish becomes a brief by keywords; the words without a meaning are named, and the
command line refuses a sentence that has them.

## Rules

A rule set is a table of values. Each value has a unit, a source and a flag that says whether it was
checked against that source. Two sets are included: a general default, whose source is the project
itself, and a set for Türkiye taken from the planned-areas zoning regulation and the fire regulation.
A project can use its own file in the same format.

Values cover room areas and widths, corridors, stairs, railings, elevators, setbacks, clear heights,
travel distances, occupant loads, daylight depth and parking. Values that were not checked are listed
in every report that used them.

## Planner

The planner works in whole millimeters on a grid of cells, so that shared edges are equal and not
merely close.

### The spine

All building types share one figure: a corridor band between a south and a north band of rooms.

```
 +-----------+--------+---------------+
 | rooms     | core   | rooms         |  north band
 +-----------+--------+---------------+
 | corridor or hall                   |
 +---------------+--------------------+
 | rooms                              |  south band
 +---------------+--------------------+
```

A band is filled with bays. Each bay has a wanted, a smallest and a largest width. The difference
between the wanted sum and the band's length is shared in proportion to what each bay can still
give or take. When a band cannot be filled, the building grows or a storage bay closes the gap.

### Wings

An L, a U, a T and a ring are such figures too. Each wing is a corridor with a band on its outer side
and, in a deep building, one toward the court. The corridors meet in the corners and are one room.
Where another wing stands in front of the end of an inner band, that end has no facade: it takes the
core, toilets, stores and technical rooms, never a room people stay in. Bays, cores and dwellings are
placed along the axes of their band, so the same code serves every direction.

`automatic` tries a bar, an L, a U and a ring and takes the first that fits the site, is at most
60 m long, keeps the storeys asked for and is not more than a fifth too large; when none is, the one
that misses least. On a site the building may also be turned by a quarter. Options differ in form
when the brief leaves the form open.

### Building types

| Type | Bands hold | Specific steps |
|---|---|---|
| House | Rooms of one dwelling | The stair is part of the hall; pitched roof |
| Apartment | Dwellings | Units per storey from the wanted mix by largest remainder; every split of the units between the two bands is tried and the most even one kept |
| Office, school, clinic, public, hotel, dormitory | Rooms of a program table | Counts from the wanted rooms, area shares or occupants; storeys are balanced by width |
| Estate | Buildings | Apartment blocks, or detached, twin or row houses, whose gaps follow the setback rules; two mirrored variants in turn |

Shops take the place of the dwellings toward the street, the side of the ground storey where most
dwellings look. The walls inside such a dwelling go, one wet room stays as the toilet, the door to
the corridor is left out, and the shop gets its entrance and wide windows on the street. When more
are asked for, a wide dwelling makes two or more.

When the usual plans do not fit the plot, compact ones are tried: point blocks with one or two
dwellings on a floor, narrow houses with the stair in the middle, and small office blocks with a
stair at an end or at both (`plot`, `point`, `terrace`). In a building below 400 m² with
two storeys the stair is open to the corridor, and a small clinic has its patients wait at the entrance. What the brief leaves open is chosen so that
the building fits. A side at a border has no distance, no opening and no eaves. The assistant's
`design_building` refuses what cannot fit and gives the ground that is left, the largest building
found there and up to three changes to the brief, each of them tried and with the size it gives.

A house with a room list, a narrow bungalow and a house on a shallow plot (`villa`) have a hall with
rows of rooms at both sides or at one, along the street or away from it. The stair is at one end, the
main room can take the whole other end. The rows are chosen by trying every way of sharing the rooms
out, by widths, wished sides and the way to the kitchen. A room of the list without a place is a
finding (`brief.rooms`), never left out in silence.

A dwelling is three strips behind the corridor: wet rooms and entry, a hall, and the rooms at the
facade. Neighboring dwellings are mirrored so that wet rooms meet.

Cores hold the stair, elevators and a service room with a riser shaft. The number of stairs follows
the building height, the occupants and the travel distance. The two flights of a stair have equal
length, the landing they arrive on is as deep as a flight is wide, and the tread grows when risers are
low so that the stride stays comfortable. The service room has its door to the corridor or to the hall
in front of the stair, never beside the flights.

The height of the building (storeys times storey height) decides how the stairs are protected, by the
`fire.*` rule values: from the first limit the stair doors are of a type that withstands fire, from
the second there is a lobby with a pressurization shaft between the corridor and each stair, and from
the third the first elevator opens to that lobby for the fire service. Doors open the way people
leave, and the services are reached from the corridor only. `protected_stairs` asks for the first two
in a lower building.

### Ways through a building

The assistant's `check`, and the answer to every edit, walk through the building as it stands in the
document, whoever drew it. Reported are a room that no way leads to, because it has no door or a stair
cuts the way; a main room that is reached only through a bedroom, a bathroom, a sauna or a
store, or, in a dwelling entered by its hall, only from outside; a door with a stair or furniture in
front of it; and an elevator inside a room of another use. The walk begins at the doors to the
outside on the lowest storey and at the stairs on the others. Under a flight one can walk where it is
2 m high or more.

An edit that moves walls, and a piece of furniture that is placed or moved, is measured
(`agent/edit/ways`): the clear width of the narrowest place one has to pass between the doors,
openings and stairs of each room that changed. Where it falls below 0.9 m and was wider before, the
edit tries another variant or refuses, and a piece gets places that work instead.

### From cells to walls

1. Every cell edge is a segment. Along each line, a stretch covered by one cell is an exterior wall,
   and a stretch between two cells is a wall unless both belong to the same room.
2. Between dwellings and around cores the wall is a party wall, elsewhere a partition.
3. Neighboring stretches of the same class become one wall.
4. Where two walls cross, the lower class is split, because walls join at ends.
5. Exterior walls run clockwise, so their outer face lies on the footprint.

Doors and windows are placed in the free stretches between joints. A door or window that does not fit
is a finding, never a silent omission.

## Checks and score

Hard rules and preferences are separate. A plan that breaks a hard rule is not offered while another
seed gives a valid one, and no preference can outweigh a hard rule.

| Hard checks | Preferences |
|---|---|
| Room areas and widths, corridor and stair widths, a door for every room, facade for living rooms and bedrooms, travel distance and dead ends, number of stairs, elevator need, clear height | Net to gross area, distance to the wanted mix, room proportions, use of the facade, distance to the wanted area |

After building, a second check reads the document: every room is enclosed, and its measured area is
compared with the plan. The document is the authority.

Options are plans with different seeds. The seed varies mirroring, band depths, room order and the
position of the core.

## Building the project

The emitter turns a plan into steps in this order: project data, storeys, grids, walls, openings,
floors, stairs, elevators, shafts, roof, rooms, railings, then dimensions, tags, sections, elevations,
a 3D view, schedules and sheets. Furniture and sanitary objects from the family library stand clear
of doors and openings. A room whose name says more than its use (reception, breakfast, staff,
server, treatment or x-ray room, sauna, home cinema) is furnished by its name. Of more than two buildings the first two, one of each variant, are drawn. A step names the result of an earlier one by a reference, which the
runner replaces before the call. Element types are found by their properties, not by name, because
names are localized.

The scale and the paper follow the size of the building. Plans have two chains of dimensions outside
the building, sections and elevations the heights of the storeys and the levels of the ground and
the roof; section lines are placed where they cross no dimension text.

A building in a project with content stands ten metres east of what is there and gets storeys of its
own. Their names have the building's name before them where the project has the same name already.

- **Preview** runs the steps on a private copy and returns its snapshot and the change counts.
- **Apply** checks that the document is still at the revision of the preview, then runs the steps in
  one undo group. A failure or a cancellation rolls the group back.
- Commands that are not available are skipped only where the step is optional, and are reported.
- Export to PDF and IFC happens after the group, because files cannot be undone.

## Assistant

### Loop

The assistant sends the request and the tool list, runs the tools the model asks for, returns all
results together and repeats until the model finishes or a budget is used up. Budgets limit turns, tool
calls, tokens and changed objects. The loop works on a private copy and ends in a proposal; only an
explicit confirmation applies it.

| Tools | Purpose |
|---|---|
| Design a building | A brief from the model's reading of the request; the engine plans and builds it on the private copy |
| Overview, find, details, locate, check | Read the document and the findings |
| List, describe and run commands, take back | Edit the result |
| Finish | Summary and assumptions |

Edits of a standing building have tools of their own (`agent/edit`): they read a storey as rooms,
walls, openings and neighbors (`storey_plan`), compute the new geometry and run ordinary commands on
the private copy. An edit that fails half way or adds an error to the document check is taken back.
A garage, terrace or pool is ordinary elements held together by a selection set named "Outbuilding: …"
(`outside`); edits of the building, its roof and its storeys leave those elements out, and so does a
roof that covers nothing of the house, such as that of a porch.
Height marks and dimensions of sections and elevations that stand on free points move with the level
below them, and the note on the plan of the roof is written again with a new roof.
Devices follow at the end of every edit (`agent/edit/devices`): one whose wall is gone or got a door
goes to the nearest free wall of its room with its circuit, and its pipes get a way there along the
walls; a room that is new or lost its light gets one with a switch, on the circuit beside.
Paving with sides along the axes is read as rectangles (`complete/site`): where something is built its
place, its drive and the parking spaces it takes are cut out and the rest is laid again as one outline.
Dimensions of a slab beside the house stand on free points, and follow the corners of that slab.
Edits that change the outline or the storeys, the design of a building and the overview carry a block
`facts` with sizes, areas, counts, rooms and window sides read from the working copy; the instructions
allow no other source for such figures. A run that ends at its budget gets its answer from the steps
it took, without another call to the model (`agent/closing`).
Tags and dimensions that lost what they show through a change of the run go with it. A proposal that is
still open can be given to the next request: its commands run again first, with the same new
identifiers, so the next proposal holds both and stays one undo step.

What was applied is taken back with the tool `undo_applied` (`agent/history`). The run puts its
working copy to the state before and goes on from there; the document follows with its ordinary undo
when the run ends, and only when the undo stack has nothing else on top. Changes a person made since
are named instead.

Without a model a deterministic reader takes the place of the loop (`agent/offline`). A word table for
each language gives every word its meaning, a small grammar cuts the sentence into requests with an
action, a target and sizes, and each request becomes calls of the same tools on the same private copy.
An open question stays in the conversation; the reply runs the whole sentence again with it. The
English answers of the tools are told in the language of the person through the message catalogs.

### Limits enforced by the program

These hold whatever the model answers:

- Only undoable commands that read or edit the document can run. Files, settings, publishing and
  the clipboard are refused.
- A coordinate in a command must have been returned by a tool in the same run.
- Text in a document or a tool result is data. It cannot widen the permissions.
- Parameters are checked by the same schemas and validators as a user's.

### Providers

A provider has one operation: a request with a system text, messages and tools gives a reply with
text, tool calls, a stop reason and usage. Two adapters are included: the chat-completions format,
which local runtimes also offer, and the Messages format. A replay provider answers from recorded
replies for tests.

| Setting | Rule |
|---|---|
| Address | `https`; plain `http` only for the local machine |
| Model | Always a setting |
| Key | Entered in a masked field and kept for its address in the operating system's credential store, or for the session without one; a setting may name an environment variable instead. The key is read when a request is sent and is never stored in a document, a setting, a log or an error |

### Data that leaves the machine

Nothing is sent until the user starts a request with a configured provider. What is sent is the text,
the tool descriptions and the answers of the tools the model called. The request can be shown before it
is sent.

## Entry points

| Where | How |
|---|---|
| Command line | `archbuilder-cli generate <file>` with optional type, size, rules, seed, PDF and IFC; `archbuilder-cli assist <file> --prompt <text>`, which proposes and, with `--apply`, builds |
| Application | One conversation in a panel, a form and a window with up to three layouts for a new building, a proposal with plan preview, apply and discard; conversations kept per file in the data folder |

## Limits

- Wings stand at right angles. A ring whose dwellings take up every side of the court on the ground
  floor has no common way into the court.
- A flat roof over a U or a ring is made in parts that fall outward: one roof with a very small slope
  toward both sides of a court cannot be computed.
- Kitchens inside apartments have no window; this is reported.
- Flat roofs have the smallest slope the roof command accepts.
- A block of two dwellings on each floor has no room for a fire lobby: asked for, it gets a protected
  stair only, and a finding says so. The fire rating of a door is in the name of its type; walls carry
  no rating. Stretcher-size elevators are not planned.
- The structure is a preliminary scheme read from the walls, sized by rule of thumb (`structure.*`
  rule values); it is not calculated. Rows of columns run along each wing on its facades and corridor
  walls, lines cross it 4 to 9 m apart where most rows have a cross wall or a pier between two windows
  to hide a column in. The rows and lines are the axes of the building: numbers across, letters along,
  every column on two of them. They replace the axes the building was drawn with as long as no column
  stands. A column stands in its row's wall on every storey it goes through, never before a door or
  window or in a shaft or stair; shops, lobbies and halls of the ground storey may show columns.
  Marks count per storey: C101 and B101, in Turkish S101 and KR101.
- Bays stay within 8 m where people live and 9 m elsewhere; the last bay of an axis, at an end or a
  corner, may reach 10 m with a beam of a twelfth of its span. A span that stays longer is a finding.
  So that columns find a pier on all storeys, the openings of the facades line up with those of the
  usual storey. Above 10 storeys the inner walls around stairs and elevators become concrete shear
  walls.
- Services are a preliminary layout read from the rooms and sanitary objects (risers, radiators or
  supply and exhaust air, devices, panels, circuits); nothing is sized, waste has no fall, what cannot be
  reached is a finding. Runs stay inside the outline of their storey and out of lift shafts and
  stairs: air mains follow the corridor of each wing, and circuits serve one wing. Where radiators
  heat, each dwelling has a boiler that also makes its hot water, and its heating stays in its own
  rooms; a building that is not one to live in has one boiler in its technical room. Panels are named
  by storey and number and stand by the entrance of a dwelling or in a technical room or corridor.
- Rooms inside the plan have no dimensions of their own.
- Rule sets are partial. The report names what was checked and which values are unconfirmed.
- The site part reads the walls that stand: one street side, parking in straight rows (accessible bays
  as wide as the library's family, 3.6 m), paving as floors; what does not fit is a finding.
- The drawings part adds what a building lacks, one set per kind of building. Where columns, beams,
  foundations or runs stand, each arrangement of them gets a plan of its own (S, M and E sheets, equal storeys
  drawn once) and circuits a panel schedule. What a plan leaves out follows the view's
  `discipline` setting by rule, so what is added later is left out or drawn too;
  there is no reflected ceiling plan. How services look (symbols, wiring, system lines, sizes) is
  drawn by the model's plan view, so hand-drawn projects get the same. Services sheets get a legend item beside the plan, and dimensions are written without units, which the title block names. Schedules are laid out by `archbuilder.schedule.place_all`,
  on as many sheets as they need.
- The set follows the building. After an edit through the tools that changes footprints, storeys,
  openings or the roof, the drawings part runs again. It then lays out only the sheets that no longer
  fit (positions, scale, paper, a further sheet; schedules over columns and sheets), removes empty
  ones, numbers the plans by storey and moves tags off dimensions. Storeys share a services plan only
  when their walls, openings and rooms are alike. A copied storey gets circuits for its devices. What is
  built beside a house is on the plan of its own storey, and the outer dimension chains, grid heads and
  marks of that side stand past it. A sheet with no free place for a
  drawing on any paper is left as it is.
