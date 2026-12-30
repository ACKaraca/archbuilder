# Domain model

This document defines the object types of an ArchBuilder document, their key properties and
relationships, the invariants every committed revision satisfies, identity rules, and what
recomputes when something changes. It is the schema contract for `archbuilder-model`.

## Storage principles

- Every object is a typed record in an `arc-doc` object table with a stable 128-bit identifier and a
  per-table payload schema version.
- Records store **authored data only**. Geometry, joins, room areas, view drawings, schedule rows
  and quantities are derived and never stored as authority. Caches may be stored in the package for
  speed, keyed by revision, and are discarded when stale.
- Lengths are meters, angles radians, model space is right-handed with Z up. Values are typed
  quantities; display units apply only at the interface.
- References between records are by identifier. A reference to a missing record is invalid except
  where a state field explicitly allows it (orphaned annotations, unresolved links).
- A record holds its fields by place, and its schema version tells which fields it has: a field
  is read as present when the version of the record is at least the version the field came
  with. So the order and the versions of the fields a type has are never changed. The fields
  every element has (the reference to a work plane, the parameter values, the two phases and
  the design option) are appended by rule behind the fields of the type, each with the version
  after the latest. A new field of an existing element type therefore never goes into the
  list of the type's own fields, where it would move those fields and raise their versions and
  every saved record of the type would be read wrongly: it goes into `types::late_fields`,
  which appends it behind everything the type had with the next version. A test pins the
  places and versions for each type that has such fields
  (`the_place_of_a_room_label_stands_behind_every_field_a_room_had`).

## Object catalog

### Project, spatial and datum objects

| Type | Key properties | Relationships |
|---|---|---|
| `Project` | Information fields, settings, units, boundary rule, template flag | One per document; root of spatial tree |
| `CoordinateRecord` | Base point, survey point, true north, CRS, map conversion, precision distance | One per document; kept as optional fields of the `Project` record (see Location) |
| `Site` | Name, boundary, terrain references | Child of project |
| `Building` | Name, elevation, address | Child of site; `archbuilder.building.add` makes one with its first storey at its elevation |
| `Storey` | Name, level reference | Child of building; contains elements |
| `Level` | Name, elevation, elevation base, storey flag | Belongs to a building; referenced by constraints and views |
| `Grid` | Label, curve segments, extents | Belongs to a building or the site |
| `ReferencePlane` | Name, plane, bounds, strength | Belongs to a storey, family or view |
| `DatumExtentVolume` | Name, box | Assigned to datums and views |

### Physical elements

All physical elements share: `id`, `category`, `type_id` (where applicable), `storey_id`,
`created_phase`, `demolished_phase`, `option_id`, `group_member_of`, `work_area`, `parameters`,
`classification`, `ifc_mapping_override`, `pinned`.

| Type | Key properties | Relationships |
|---|---|---|
| `Wall` | Location curve, location line, base and top constraints, profile override, cross-section, flip, function, structural usage, room-bounding, roof binding, band overrides | Type `WallType`; hosts `Insert`, `Opening`; joins via derived `Join` |
| `CurtainWall` | Location curve, constraints, grid rule overrides, manual grid lines, cell map (cell key to panel type) | Type `CurtainWallType`; owns `CurtainGridLine`, `Mullion`, `CurtainPanel` |
| `Floor`, `Ceiling` | Boundary profile, level, offset, slope, shape points, pattern origin | Types `FloorType`, `CeilingType`; host inserts and edges |
| `Roof` | Footprint or extrusion profile, per-edge slope, pitch, overhang, courtyard flags, base level | Type `RoofType`; owns `Dormer` children; hosts edges and inserts |
| `ForeignElement` | Source class, predefined type, object type, tag, source schema, mesh (project coordinates, meters) | Made only by an import; owned by a storey; carries no parameters; its source data is a foreign data row of the object; exported as its source class. Picked over the plan box of its mesh; moved, rotated, copied and pasted with the mesh transformed; a mirror is refused (`ab.cmd.foreign_mirror`) |
| `Dormer` | Host roof, placement, dimensions, owned wall IDs, owned opening ID | Reconciles its children |
| `EdgeElement` | Kind, profile, host edge references | Hosted by floor or roof edges |
| `Insert` | Family type, host, host-local position, height, hand, facing | Hosted by a wall, floor, ceiling, roof or face |
| `Opening` | Kind, profile, constraints, hosts (derived for shafts) | Cuts hosts; may be owned by a stair |
| `Component` | Family type, placement, mirror, work plane | Freestanding |
| `Stair`, `Ramp` | Constraints, runs, landings, supports, repeat members | Types; own railings and openings |
| `Railing` | Path, host | Type `RailingType` |
| `ElevatorAssembly` | Cabin type, served levels, part map | Owns walls and doors |
| `TerrainSolid`, `Pad`, `PropertyLine` | Points or TIN, boundaries, setbacks | Site children |
| `StructuralColumn`, `Framing`, `Foundation`, `BeamSystem`, `Truss` | Section, material, axis, end offsets, usage | Analytical counterparts; hosts for reinforcement and connections |
| `Reinforcement` | Shape, set layout, host, cover | Hosted by a concrete element |
| `SteelPart`, `Connection`, `Fastener`, `Weld` | Geometry, profile, grade, parent parts, connection parameters | Steel assemblies; numbering |
| `AnalyticalMember`, `AnalyticalPanel`, `Load`, `BoundaryCondition` | Analytical geometry, releases, load cases | Associated with physical elements |
| `ServiceSegment`, `ServiceFitting`, `ServiceEquipment`, `ServiceSystem`, `ServiceSpace` | Size, route, connectors, system classification, flow | Systems connect through `Connector` records of family instances |
| `Run` (`archbuilder.run`) | Domain (duct, pipe, tray, conduit), cross section, centerline points (z above the storey level), size, insulation, lining, hanger spacing | Owned by a storey; optional `System` and `RunType` of the project; body, plan symbol and length are derived |
| `System` (`archbuilder.system`), `RunType` (`archbuilder.run_type`) | Name and class; domain, material, roughness, bend loss factor | Owned by the project |
| `Mass`, `MassFloor`, `DividedSurface` | Forms, levels, UV grids | Faces referenced by face-based walls, roofs and curtain systems |

#### The wall of the first slice

The first implemented `Wall` is a reduced record, `archbuilder.wall`, owned by its storey (the wall
stands on the storey's level; the storey must exist). It stores authored data only, lengths in
meters:

| Field | Meaning | Rule |
|---|---|---|
| `name` | Unique within the storey, `Wall <n>` by default | Not blank |
| `start_x`, `start_y`, `end_x`, `end_y` | The baseline's two points, project coordinates | Within 100 km of the origin; the baseline is at least 1 mm long |
| `thickness` | Distance between the two faces: the total of the wall type's layers | 1 mm to 5 m; written only with the type (schema 1.2 makes it a copy of the type) |
| `height` | Height above the base of an unconnected wall; the fallback of a constrained one | 10 mm to 1000 m; 3 m by default |
| `top_level` | The level the top is constrained to; absent for an unconnected wall | Optional reference to a level, cleared when the level is deleted; by default the level of the next higher storey, when there is one |
| `base_offset` | The base's distance above the storey's level | -1000 m to 1000 m; 0 by default |
| `start_join`, `end_join` | How each end joins: `auto`, `butt`, `square` or `disallowed` (schema 1.1; absent in older files, read as `auto`) | `auto` by default; the only authored part of a join |
| `location_line` | Which line of the wall the baseline is: `center`, `exterior` (the exterior finish face), `interior` (the interior finish face), `core_center`, `core_exterior` or `core_interior` (the middle and the faces of the type's core layers; schema 1.2) | `center` by default; changing it keeps the wall's physical position: the stored baseline moves across by the difference of the offsets, and the joins are kept as a move keeps them (neighbors stretch along their own lines to the new corners), so the rooms and floors around the wall stay |
| `wall_type` | The wall type (schema 1.2) | A reference to a wall type of the project; a type in use cannot be deleted; absent only in files from before types until they are upgraded |
| `core_exterior`, `core_interior` | The thickness of the type's layers outside the core on the exterior and the interior side (schema 1.2) | Copies of the type, written only with it; 0 when absent |
| `pinned` | Whether the wall is pinned (schema 1.3) | Absent or false in older files: unpinned; see pin below |
| `top_offset` | The top's distance above its `top_level` (schema 1.4) | -1000 m to 1000 m; absent: 0; no effect on an unconnected wall |
| `top_attach` | The roof or floor the top is attached to (schema 1.4) | Optional reference to a roof or floor, cleared when it is deleted; while set, the top follows that element's underside and `top_level`, `top_offset` and `height` wait unchanged for a detach |

The solid is derived, never stored: a prism over the rectangle of the baseline and the thickness,
from the storey's level elevation plus the base offset, up by the height. With a `top_level` the
height is derived: that level's elevation minus the base, so raising the level raises the wall; a
level that is not above the base is refused. Setting the height of a wall, or giving one when it is
created, leaves it unconnected. The side of a wall is
named from the baseline's direction: the face on the left of the direction from the start point to
the end point is the exterior face, the right one the interior face, so `exterior` puts the body to
the right of the baseline and `interior` to the left. Faces keep their identity through the solid
kernel's face tags (`Side` of the footprint loop: the exterior face is curve 2 and the interior
face is curve 0 of the loop that runs start-right, end-right, end-left, start-left; the two ends
are curves 1 and 3; the caps are `Top` and `Bottom`).

Joins are derived, never stored: when the solids are made, the walls of a storey are read
together and each wall's footprint gets its ends closed against the walls it meets. Only the
per-end style above is authored. Walls whose ends coincide (within 0.1 mm) form a node: two walls
of the same build-up miter; of two walls of different build-ups, without a choice at either end,
the one with priority runs through to the far face of the other, which stops at its face
(`join::through_first`). The build-up of a wall is what its record holds of its type: the
thickness, and the thickness of the layers outside the core on each side. The wall with
priority is the one with the thicker core; then the thicker wall; then, of two with the same
core and thickness, the one with more outside its core on the exterior side. This order does not
depend on which wall was made first or on an identifier; two types that differ only in the
materials or functions of their layers count as one build-up. Three or four walls close a star, two collinear walls with equal faces meet flush, and a straight
run through a node lets the others stop at its face. An end on the interior of another wall's
baseline is a T and stops at that wall's near face without entering it. All rules use the faces
(the location line and thickness decide where they are), so walls of different thickness and
location line close without gap or overlap. `butt` and `square` make a corner of two walls run
one wall through (this end stops at the other's face; `square` cuts it square), and the style of
the other end decides which wall runs through; both ends butt cancel into the miter. `disallowed`
takes the end out of every join (square end, overlap allowed). A miter that would reach more
than three times the larger thickness past the end, or past the middle of the wall, falls back
to a butt where the ends leave the choice (the longer wall runs through); a corner that cannot be
made that way either is refused and the ends of that node stay square; the volume of a wall (the property grid, `inspect` and the IFC `NetVolume`: one rule) is that of its cleaned layers with the openings cut and the slab above it taken into account, so a
closed rectangle counts each corner once. The viewport extracts the walls of a storey again when
any of them is created, changed or deleted. The cleaned layers, the plan lines and the cleaned slabs are kept while
the objects they are made from (the walls of the storey, their types and openings, the slab, the stairs, the levels)
are unchanged, so an edit that touches none of them recomputes nothing.

**Corner arrangements.** The ways the walls whose ends meet at one point can join there are listed
by `archbuilder_model::corner::arrangements` ([editing behavior](../product/editing-behavior.md),
section 7.1): the join without a choice (two walls of one build-up mitered, of two of different
build-ups the one with priority running through, more in a star or stopped at the walls that run
on), for two walls the miter by choice (both ends `butt`), each wall stopped at the other (`butt`, and `square` where that is another shape), no join,
and for three walls or more the join without each one of them. Two entries that give the same
footprints are listed once, so the list is finite and has no repeats, and each entry carries the
footprints `join::footprints` makes of it, which is the preview. `archbuilder.wall.corner`
applies an entry by its position or stepped from the present one, by writing the join styles of
the ends at that corner only (one undo step); `archbuilder.wall.corner_list` lists them. A
corner is also a T: an end that lies on the body of a wall (`through` in the result); the wall
that runs through has no end there and nothing to choose, so the list is the stem stopped at its
face or not joined. Two walls that only cross have no corner. When the ends of a corner have
styles no entry gives (two of four ends taken out of the join by hand), the corner has no
present entry: `current` is absent, every entry can be applied, and a step forward starts at the
first. Each entry is made from the walls that decide the footprints of the corner's walls (those
at their ends and at the far ends of those), which gives what the whole storey gives
(`the_arrangements_among_many_walls_are_those_of_the_storey_joined_whole`); among 1012 walls the
list takes 1 ms in a release build. The
corner tool (`apps/archbuilder/src/corner_tool.rs`) picks a corner, steps with previous and next,
ghosts the entry in turn, and applies or cancels. Not built: the order in which three or more
walls butt.

**Layers at joins.** The footprint above is divided into the layers of the wall's type, and where
walls meet, each layer is cleaned by its function. The functions have a priority, from the highest:
structure, substrate, thermal, finish. At a corner (two walls, or a star) the layers of two
neighbors are matched in order from the faces that look at each other: layers of the same function
connect and turn the corner together, and where the next layers differ the one of the lower priority
stops on the line of the higher one, which goes on. The cores therefore meet core to core and the
finishes wrap the outer side of a corner, whatever the thicknesses. A wall that ends on another
(a T, or the four ends of a cross) runs each layer on until the first layer of the other wall with
the same or a higher priority and stops on its near line, passing over layers of a lower priority;
where layers of different walls still overlap (the through wall's layers under such a layer, or two
walls that cross) the higher priority keeps the area, the lower wall number on equal priority.
The plan draws the lines between the layers that result: a boundary of a layer of one wall with a
layer of another wall is drawn only where their functions or their core status differ, so layers
that connect show no line between them. A butt or square end gets the same cleanup as a T (its layers stop at the near line of the wall it meets). What
the ends of a star of three or more walls leave open in its middle is closed with the core of the strongest wall of the
node, and anything the cleaned layers leave open or push out of the walls' footprints at a node is given back to, or
cut from, the proportional layers, so the layers of a node cover exactly the footprints with no gap and no overlap.
Ends of a disallowed join keep the footprint's end divided in proportion. The cleaned layers are the solids of a wall: its 3D body is the
solid of each layer, in bands of height where doors and windows open it, and the viewport draws
the core, the finish layers and the others in three shades. Nothing of this is stored.

**Wrapping.** A wall type says, for free ends (ends in no join) and for the openings of doors and
windows, which side's finish layers wrap: `none`, `exterior`, `interior` or `both` (see the wall
type below). Every layer outside the core on a wrapped side (membranes have no
thickness) turns into the end or the reveal: each becomes an L whose foot covers the end across the thickness (up to the
middle of the core when both sides wrap), nested outward in, and the core stops short of the end by the total of the
feet, so the length of the wall and the clear opening do not change. The plan lines and the solids show it.

Known limits: walls have no base attachment, and the only inserts are the doors and windows below; a node of three or more walls without a
straight run (a Y) leaves a small notch at its center; two collinear walls of different layer stacks
meet square and show the difference in their lines; at a node of walls of different thickness the
closed star can leave slivers; layer cleanup applies only at ends with the style `auto`; styles other than `auto` apply only at a
corner of two walls and at a T. The viewport extracts a wall again when its storey or the level of its storey changes. A storey
that has walls cannot be deleted; the walls are never deleted with it. `archbuilder.wall.flip` moves a wall's body to the other side of its location line (the
baseline stays; a center line has no side), and `archbuilder.wall.delete`
deletes walls (the named ones, else the selected ones) in one transaction, so one undo restores
them; `archbuilder.object.delete`, the Delete key, deletes the selected walls, else the selected
storey.

#### Wall shapes

A wall record carries optional fields, all appended in schema 1.6, so a document from before them
opens unchanged and reads every field as absent (a straight, vertical wall with its rectangle and
no bands). Only authored numbers are stored; the facets, solids, joins and openings derive.

| Field | Meaning | Rule |
|---|---|---|
| `bulge` | The tangent of a quarter of the baseline's sweep from the start to the end, positive counter-clockwise | At most 10 in size; 0 or absent is a straight wall. The faces are concentric arcs: the radius of the nearer face must stay at least 5 cm, else the wall is refused. `distance` of a door or window and the wall's length are measured along the arc |
| `lean_exterior`, `lean_interior` | The lean of each face from the vertical, positive when the top moves toward the left (exterior) side | At most 60 degrees; equal values are a slant, different values a taper; the thickness at the top must stay at least 10 mm. The layers lean in proportion between the faces |
| `profile` | The sketched elevation: points of distance along the baseline and height above the base, each with its loop; the first loop is the outline, the others are openings | At most 256 points; simple polygons; the outline inside the wall's rectangle; openings inside the outline and apart. Absent restores the rectangle |
| `bands` | A list of bands: face, horizontal or vertical, position from the base (start) or the top (end), width and signed depth | At most 32; depth 1 mm to 2 m (negative for a recess); the range lies within the wall |

The commands are `archbuilder.wall.set_arc` (a bulge, or a point the arc passes through, or 0),
`archbuilder.wall.set_lean`, `archbuilder.wall.set_profile` and `archbuilder.wall.set_bands`;
`archbuilder.wall.create` takes `bulge` or `through`, and `archbuilder.wall.create_arc` starts the
wall tool on an arc by its ends. Each is one transaction and one undo step; the model's rules refuse
a shape that makes no solid (`ab.model.wall_shape_invalid`), shapes that cannot be combined
(`ab.model.wall_shape_combination`), a profile that leaves a door or window outside it
(`ab.model.wall_profile_inserts`, naming them) and a band that does not fit.

`archbuilder.wall.draw` places the walls of a shape of `archbuilder_model::shape` (rectangle,
polygon, circle, arc around a center, arc by its ends, tangent arc) or of a path of straight runs,
one wall per segment in one transaction. A closed shape or path runs clockwise, so the walls'
exterior faces out and the location line is read against the enclosed side. An offset moves the
shape outward, a corner radius rounds straight corners with arc walls, and `join: false` sets both
ends of each wall to not joined (`archbuilder.wall.create` takes `join` too). A shape that leaves a
side shorter than a wall is refused (`ab.cmd.wall_shape`), as is one whose arcs are too tight for
the wall (`ab.cmd.wall_tight`); the tool previews such a shape with its reason and keeps its points.
Width, depth, radius, angle and arc length can be typed while drawing. The keyword `top` of both commands'
prompts moves the walls' top to the next level up, then to unconnected.

The shapes `pick_line` and `pick_face` take one point and place one wall along what lies nearest it
on the storey: a grid line, reference plane, room separation line, wall center line or floor edge,
or the face of a wall, column, floor or mass. The side of the point is the wall's interior side and
the side an offset moves toward. A picked line takes the chosen position line; against a face the
exterior face is the position line, and it is not flipped. The optional `except` lists objects the
pick passes over; the wall tool passes what its view does not show (a grid or reference line only
where it is hidden temporarily, by element or kind). Nothing within 0.3 m is refused
(`ab.cmd.nothing_to_pick`), as is a wall on the center line of an existing one
(`ab.cmd.wall_there`); the wall tool picks within its pointer aperture and also refuses the same
click again while the wall it gave is there.

The shape `fillet` takes a point on each of two straight walls, on the part that stays. Both walls
are cut back and an arc wall with the type, height and position line of the first joins them; the
radius is that of its baseline, 1 m when none is set. The arc also takes the first wall's top offset
and attachment, and meets the second wall on the line of it that continues the first's, whichever way
the walls were drawn. An arc that already joins the two is reshaped instead of adding another.
Parallel walls, walls too short for the radius, a negative radius, a pinned wall and a door or
window in a part cut off are refused; `except` lists walls that are passed over.

- **Arc walls.** A wall on an arc is derived as straight facets on the chords of its baseline, flat
  within 2 mm, which join each other by miters and join other walls like straight walls: layers,
  cleanup, plan lines, rooms (which are bounded by the facets) and picking use them; the facets of one
  layer are united into one polygon. The wall's own solid keeps the arcs. A door or window in an arc
  wall is made on the tangent of the baseline at its center, so its opening is chord-faceted: the
  deviation over the width of an opening is the sagitta of the arc over it. Moving, rotating,
  mirroring, copying, flipping and moving an end keep the arc. Limits: the edit commands align,
  offset, trim, extend, split and merge (and the arrays of walls) are for straight walls and refuse an
  arc wall naming it; a wall ending on the baseline of an arc wall in a T is not joined (ends meeting
  at their end points are); a floor edge cannot follow the face of an arc wall (it is reported); a
  curtain wall is not embedded in an arc wall.
- **Leaning walls.** Each layer polygon at the base moves sideways with height by the lean of its
  position across the wall, so every side is planar. The joined ends keep their vertical cut at the
  base and lean with the faces. A leaning wall has no arc, no profile and no bands, and keeps its
  own top where it would follow a roof.
- **Profile.** The profile is extruded across each layer; its ends stay square, so a wall with a
  profile has no join cleanup, and is not cut by slabs or a roof. Doors and windows must lie in
  its material.
- **Bands.** A projecting band is united with the layer it stands on, a recessed one is cut from the
  layers it meets; both stop at doors and windows. At a joined end a projecting band goes on to
  the next wall on its side of the corner: to its band at the same height, so equal bands miter,
  else to its face. It runs through a wall that ends on it. Bands apply to a straight, vertical
  wall without a profile.
  `archbuilder.wall.add_band` adds the usual ones to the walls named or selected: a plinth, a
  cornice (three steps from the top), a string course or a groove, on the exterior or the interior
  face, or takes the bands off a face.

A wall type has one more optional field in schema 1.6, `stack`: records of a wall type (a reference
that blocks deleting the type) and a height, 0 for the one variable segment. The type's own layers
are those of the variable segment, so the instance's thickness, core and joins are those of one wall.
`archbuilder.wall.stack_type` makes such a type and refuses fewer than two or more than sixteen
segments, not exactly one variable one, a curtain or stacked segment, and segments of different total
thickness (`ab.model.wall_stack_invalid`, with the reason). The layers of each segment come from its
type: the layout of a storey is derived once for each segment of its tallest stack, and a band of
heights uses the layout of its segment.

A wall can have a **cladding** and a roof, a vault or a dome can be **glass** (`archbuilder_model::skin`):
`skin` names a curtain wall type and `skin_gap` the distance of a cladding (6 cm when absent). The grid
of the type is laid on the faces of the body each time: on each slope of a roof, over the developed
profile of a vault, on each sector of a dome, on the exterior face of a wall. A glass roof has the
thickness of its panel and bars in place of that of its roof type; a cladding leaves the wall as it is
and its panels open joints of 8 mm. A wall type that a skin names is not deleted.

Wall bands are per wall instance. The IFC body of a shaped wall is the faceted solid of its
layers, as for every wall; see the IFC table in the interoperability document.

#### The door and window of the first slice

The first implemented `Insert` kinds are two reduced records, `archbuilder.door` and
`archbuilder.window`, built-in parametric kinds rather than loadable families. The host wall is the
header owner, so an insert is contained in its wall: deleting the wall deletes its inserts in the
same transaction (the command result and the application name how many), and one undo brings wall and
inserts back. Authored data only, lengths in meters, one layout for both kinds:

| Field | Meaning | Rule |
|---|---|---|
| `name` | Unique among the doors (or windows) of the wall, `Door <n>` or `Window <n>` by default | Not blank |
| `distance` | From the baseline's start to the center of the opening | 0 to 100 km; the opening lies in the clear span (below) |
| `width`, `height` | Size of the opening | 0.1 m to 20 m; copies of the type, written only with it |
| `sill` | Bottom of the opening above the wall's base | 0 to 100 m; the type's default sill when placed or retyped, then the instance's own; the head stays 10 mm below the wall's top |
| `frame_width`, `frame_depth` | Width of the four frame bars, depth across the wall | 10 mm to 0.5 m and 10 mm to 2 m; copies of the type; the solids, the plan symbol and the IFC body use the depth clamped to the host wall's thickness; the frame leaves at least 20 mm clear |
| `operation` | `single_swing`, `double_swing`, `sliding`, `folding` or `pivot` for a door; `fixed`, `casement`, `awning`, `hopper`, `sliding`, `folding` or `pivot` for a window | A copy of the type; the kind decides what is allowed |
| `insert_type` | The door or window type (schema 1.1) | A reference to a type of the kind; absent only in files from before types until they are upgraded |
| `pinned` | Whether the door or window is pinned (schema 1.2) | Absent: unpinned |
| `hand` | `left` or `right`: the hinge side seen from the side the leaf swings toward | `left` by default |
| `facing` | `exterior` or `interior`: the side of the wall the leaf swings toward | `exterior` by default |

Rules: the opening, with 10 mm of clearance, lies in the wall's clear span, the stretch of the
baseline where the joined solid has both faces, so an insert cannot reach into a mitered corner or
a T (a wall that would be created, joined or shortened over an insert is refused with the insert named; an opening may not open into the body of another wall that meets or crosses its wall,
as is a level that moves a wall's top below one); two inserts of a wall keep 10 mm between their
openings at any height; at most 1000 inserts stand in a wall. Moving a wall keeps its inserts at their
distance along it; `archbuilder.wall.flip` reverses the baseline, so it also sets each distance to the
wall's length minus the distance and flips each facing, which keeps every insert where it is and swinging
the same way in the room.

IFC mapping as implemented (`archbuilder-io`, IFC4, lengths in meters, every `GlobalId` from the
object's identifier): a wall maps to `IfcWall`, contained in the `IfcBuildingStorey` of its storey and
placed on the storey with its origin at the baseline's start, base offset up and the x axis along the
baseline. Its body is the extrusion of the joined footprint by the derived height (the corners the
joins give, so the volume is the one of `inspect`); a wall of several layers has instead the cleaned
layers as one faceted B-rep (joins, wrapping, the slabs that meet it and the roof it follows), without the openings, which void it; `GrossVolume` is that body and `NetVolume` the layers with the openings cut. `Qto_WallBaseQuantities` holds `Length` (baseline),
`Width`, `Height`, `GrossVolume` (the joined prism) and `NetVolume` (the volume with the openings
cut, the same rule as the property grid). The wall's own `PredefinedType` stays `NOTDEFINED`; its type
carries one (see element types below), and `Pset_WallCommon` holds `IsExternal` and `LoadBearing`
from the type's function flags. Each door or window maps to an `IfcOpeningElement` (identifier derived from the insert's with
the role `INSERT_OPENING`) that voids the wall and is filled by an `IfcDoor` or `IfcWindow`, both
placed at the center of the opening at the sill. The opening's body is the prism of the width and the
height through the wall's thickness. The insert's body is one faceted B-rep of the frame bars and the
leaf or pane (and a door's handle), the same solids the viewport draws; they are separate closed
solids in one shell. The insert's placement has its y axis toward the side a door swings to, so a
door's `OperationType` follows the hinge: the product reads a door's hand facing the leaf from the side it swings toward, IFC4 reads it looking along the placement's y axis (the swing direction), the opposite viewpoint. A product `left` door has its hinge at +x and is `SINGLE_SWING_RIGHT`; a `right` door has its hinge at -x and is `SINGLE_SWING_LEFT`; a double door is `DOUBLE_DOOR_SINGLE_SWING`, a sliding door `SLIDING_TO_RIGHT` (left hand) or `SLIDING_TO_LEFT`; a folding door `FOLDING_TO_RIGHT` (left hand), `FOLDING_TO_LEFT` or, from four leaves, `DOUBLE_DOOR_FOLDING`; a pivot door has no IFC4 value and is written as a user-defined `PIVOT`; fixed, casement, awning, hopper and pivot windows are `SINGLE_PANEL`, sliding and folding windows `DOUBLE_PANEL_VERTICAL`. IFC4 has no operation on the window itself, so the operation,
hand and facing of a casement, awning, hopper, pivot or folding window are reported as approximated and a fixed window loses nothing. Each door and window also has a `Qto_DoorBaseQuantities` or `Qto_WindowBaseQuantities` set (`Width`, `Height`, `Area`).
`OverallWidth` and `OverallHeight` come from `width` and `height`.

Derived, never stored: the wall's solid is the joined solid with each opening cut through its whole
thickness by the foundation's prism subtraction (the volume of the property grid and `inspect` is that
net volume); the insert's own solids are the four bars of the frame, the closed leaf (door, with a
handle opposite the hinge on the facing side) or the glass pane (window), drawn in their own colors.
`archbuilder.door.place` and `archbuilder.window.place` place one insert (a click on a wall, or a
typed distance along the selected wall; the options width, height, sill, hand and facing; chains
continue until Enter or Escape, one undo step each), `archbuilder.insert.flip_hand` and
`archbuilder.insert.flip_facing` flip the selected ones, and `archbuilder.object.delete` deletes the selected
inserts. A double door has two leaves meeting in the middle, a sliding door or window two panels in
two tracks, a folding door or window two leaves (four from 1.5 m wide) side by side. The operations are the
opening recipes: a door or window type is a recipe (operation, size and frame, without a family), and
`archbuilder.door.place` and `archbuilder.window.place` take an `operation` that gives the insert a type of
that operation (an existing one of the same size, else a new one); a door may swing, slide, fold or pivot and a
window may be fixed, casement, awning, hopper, sliding, folding or pivoting, and the model refuses any other
combination. Converting a recipe type to an editable family waits for families. Known limits: no families.
`archbuilder.insert.rehost` moves doors, windows and wall openings to another wall in one step (each keeps its place in
the plan, projected onto the new baseline, or one insert goes to a given distance); a result outside the clear
span, too tall or in the way of another opening is refused and names the insert and the wall or opening
involved. Two openings of one wall conflict only where their heights overlap too (`MIN_GAP` along the baseline), so a
window or opening above a door may stand over the same stretch.
`archbuilder.insert.rooms` (read only) reports the rooms on both sides of doors and windows, found at the room
calculation points: the center of the opening, 0.15 m beyond each face of its wall. A door's `to` room is the one its leaf swings
toward and its `from` room the other, so flipping its facing swaps them; a window's `to` room is the interior one opposite
its facing. Nothing is stored; a wall that bounds no room gives none. Rooms have no phases yet, so the relation is of the model as it is.
The plan symbol (the opening across the wall, a door's open leaf with its swing arc, a window's frame and glass line, a sliding arrow, a folding zigzag, a pivot axis) is drawn as a viewport overlay at a cut 1 m above the wall's base, and an insert is picked from its opening in plan and in 3D ahead of its wall.
The symbol follows the detail level of the view: coarse has the outline and the swing of a hinged door, medium the
leaves and lines of every operation, fine adds the arrows, the sill line of a window and the inner frame outline
(`insert::symbol_at`). The elevation symbol (`insert::elevation_symbol`, in the plane of the exterior face) has the
outline, at medium detail the opening direction (a triangle with its apex at the hinge, at the top for an awning
and the bottom for a hopper, an arrow for sliding, one triangle for each leaf of a folding door, the axis of a
pivot) and at fine detail the inner frame and the sill line; elevation views themselves are not built yet.

#### The floor of the first slice

The first implemented `Floor` is a reduced record, `archbuilder.floor`, owned by its storey (a
storey that has floors cannot be deleted). Its type gives its layers; it has no slope or shape
points yet.

| Field | Meaning | Rule |
|---|---|---|
| `name` | Unique within the storey, `Slab <n>` by default | Not blank |
| `thickness` | The slab's thickness, the total of its type's layers; the slab hangs down from its top | 1 mm to 5 m; a copy of the type, written only with it |
| `top_offset` | The top's distance above the storey's level | -1000 m to 1000 m; 0 by default |
| `vertices` | The boundary: the outer loop, then the holes, each loop in order. Each vertex is a record of the loop number (0 outer), the authored point, and the optional association of the edge that starts there: `wall` (reference, cleared when the wall is deleted), `face` (`interior`, `exterior`, `center`, `core_interior` or `core_exterior`: the faces and the middle of the wall's core; the last two are on the right and on the left of the baseline) and `offset` | At most 1000 vertices and 64 loops |
| `floor_type` | The floor type (schema 1.1) | A reference to a floor type of the project; absent only in files from before types until they are upgraded |
| `pinned` | Whether the floor is pinned (schema 1.2) | Absent: unpinned |
| `arcs` | The arc edges (schema 1.3): records of a vertex number and a bulge, the tangent of a quarter of the edge's included angle (positive for an arc that bends counterclockwise, which is outward for a counterclockwise loop; 0.0 is straight and is not listed) | At most 1000; \|bulge\| at most 10; absent in older files, whose edges are all straight; an arc edge follows no wall |

An edge associated with a wall lies on the line of the chosen face of that wall (the center face is
the center line of the wall type's core), moved by the offset; a vertex that
touches an associated edge is the meeting point of the lines of its two edges, so the floor follows
a wall that moves or changes thickness. The interior and exterior faces are the ones that look into
and away from the enclosed area, whichever way the wall was drawn. A free edge lies on the line
through its two authored points. Deleting a wall (`archbuilder.wall.delete`,
`archbuilder.object.delete`) first freezes the edges that followed it: they keep their last derived
position, lose the association, and the command result and the window report how many (undo restores
both). Rules, checked on every commit that touches the floor or a wall of its storey: each loop is
simple (no crossing, touching or fold-back), no edge is shorter than 1 mm, the outer loop has an
area of at least 1 cm², holes lie inside the outer loop and apart from each other.

`archbuilder.floor.create` takes `points` (with optional `holes` and `arcs`, pairs of the number of
the vertex an edge starts at and its bulge), `walls` (a closed chain in order)
or `picks` (points: each on a wall picks it; a single point inside a closed loop of joined walls,
including walls that end on other walls, picks the smallest loop around it), with `face`,
`type`, `thickness` (a thickness other than the type's gives the floor a one-layer type of that
thickness) and `offset`. `archbuilder.floor.add_hole` cuts a hole from a sketched loop. The
property grid edits the type and `top_offset` through `archbuilder.property.set` and shows the
storey, the area, the volume and the associated walls; `inspect` lists each floor with the same
numbers. Derived, never stored: the boundary, the area (outer loop minus holes, arcs exact), the volume (area
times thickness) and the solid, a prism of the boundary from the top down by the thickness, built
on the exact arcs; the boundary is checked, drawn and written to IFC as chords within 2 mm of the
arcs.

A sketch can start with a shape instead of its first corner: `rectangle` (two opposite corners),
`polygon` (the number of sides, the center, a corner) and, for floors, ceilings, shafts and
vertical openings, whose edges may be arcs, `circle` (the center, a point). Holes in floors, roof
footprints and room separation lines take `rectangle` and `polygon`. The options strip has a button
for each shape and for lines, the one in use pressed; another one drops what was begun. The shape previews under the
pointer and makes the element at once; a side too short is refused (`ab.cmd.outline_shape`).

**Cleanup with walls.** Where a floor and a wall *of its own storey* overlap in plan and in height,
the wall's core runs through: the solid of the floor loses the footprint of the core and, when the floor lies on one
side only, of the wall's layers on the other side, so a floor whose edge is on the exterior face is
cut back to the core face it meets. The layers outside the core that the slab still covers stop at
the slab: they end at its underside when the wall reaches up through it and start at its top when the
wall stands on it. A wall of another storey (the walls below a slab) ends under the slab, core and layers
alike, where the slab covers it, and never splits the slab: the slab stays one solid with its openings. A wall
attached to a roof keeps its layers clipped under the roof, in the viewport and in the file. This changes the bodies only (the viewport, the plan and the IFC body agree); the
area, the quantities and the room areas are those of the authored boundary and are unchanged.

**Sketch editing.** `archbuilder.floor.edit_boundary` replaces the vertices (with their arcs and the
walls their edges follow) of a floor in one transaction, validated like every commit (closed loops
that do not cross, openings inside the outline, no edge under 1 mm), pin-aware and one undo step. The
window opens it as a sketch: double click on a floor, the context menu or the Structure menu, or the
typed word `editboundary` (`sinirduzenle`; the shortcut `EB`). The outline and the openings are
loops of vertices and edges: a press on a vertex or on the diamond at the middle of an edge drags it,
`add` puts a vertex on an edge, `arc` makes an edge the three-point arc through a clicked point,
`straight` makes it straight again, `wall` replaces the selected edge by one that follows the wall
clicked, and `delete` removes the selected vertex (a loop keeps at least three). An edge that follows
a wall stays linked until an edit moves or reshapes it; the window says how many edges an edit freed.
Enter or Finish applies everything as one command, Escape or Cancel drops the sketch and leaves the
floor as it was; a sketch that is not valid is refused with the reason and stays open. Offsetting a floor, or splitting a wall that a floor with arc edges follows, is refused with a message that names the
floor (the arcs cannot be kept). Roofs share the association of their edges with walls but have no sketch editing yet.

#### The room of the first slice

`archbuilder.room` is owned by its storey (a storey that has rooms cannot be deleted). A room is
its placement point; everything else is derived from the walls around it. Every wall bounds rooms
unless its type is not room-bounding; there are no separation lines, openings do not split a boundary, and linked documents
do not bound.

| Field | Meaning | Rule |
|---|---|---|
| `name` | `Room` (`Oda`) by default; not unique | Not blank |
| `number` | `101`, `102`, ... per storey by default | A duplicate on one storey is a warning, not refused |
| `x`, `y` | The placement point, authored | Within the coordinate range |
| `department`, `floor_finish`, `wall_finish`, `ceiling_finish`, `base_finish` | Text | Optional |
| `upper_level`, `upper_offset` | The top: the named level, else the level above the storey, else 3 m above the storey's level; plus the offset | The reference is cleared when the level is deleted |
| `base_offset` | The base's distance above the storey's level | -1000 m to 1000 m; 0 by default |
| `pinned` | Whether the room is pinned (schema 1.1) | Absent: unpinned |
| `label_x`, `label_y` | Where the label was put (schema 1.6; the two fields stand behind the parameter values, the phases and the design option, which a room had before them) | Absent: the automatic place. Within the coordinate range, inside the room or beside it: outside, `room_labels` gives the label a leader to the nearest point of the room's boundary. A document written before has neither field and opens unchanged |

The boundary is the smallest closed loop of walls around the point (the floor's loop finding: walls
are split where an end lies on another wall and where two walls cross; an end inside the body of another wall, as when the pointer snapped to its face, counts as lying on its baseline; so a wall that runs past
another still bounds on both sides, and a stub beyond a crossing is ignored), taken at the interior wall faces, each run to where it meets the next. Where that gives a
sound loop it is the boundary, so a plan of straight walls that closes this way is read in no
other. One step is made before that: where an arc ends on a wall whose face is out of line with
its own (another thickness) and the drawn walls do not join in a corner (it would reach more than
`join::MITER_LIMIT` thicknesses past the end, or more than `join::MAX_REACH` of a wall's length
into it), the boundary steps from one face to the other where the walls meet, as it does for
walls in one line. A chain that gives no sound loop is read again with that step between any two
walls that go on within 7.5 degrees, and without the walls shorter than they are thick whose edge
on their face would run against them (a rest of a few millimeters between two rounded corners);
the result is taken when it is a sound loop along the center lines, else the first reading stays.
A chain with a piece of an arc wall is held to more, in every reading: its loop must run the way
its center line does, a loop of inner faces must be no larger than the center line, and no vertex
may be farther from the center line than one and a half times the thickest wall; the reading
without a step is the last one tried, and is taken only when a loop of inner faces stays inside
its center line. A chain for which no reading does is refused and bounds no room: a loop that
runs out of its walls is worse than none. The regions of a storey name its arc walls
(`WallRegion::arcs`), so one piece of an arc in a loop is known as one (`floor::vertices_with`;
`floor::vertices_by` sees an arc by two of its pieces). A floor or a ceiling made by a point in a
region takes the region's walls piece by piece and its arcs, so it has the boundary of the room
there; an outline of faces that are not inner ones (a gross area) is kept as it comes where it
lies along its center line. The point must
also lie inside that boundary, not in a wall's thickness. Area, perimeter and volume (area times the
height from base to top) are derived and never stored. States: *enclosed*; *unenclosed* (no closed
loop around the point: warning, no area, perimeter or volume); *redundant* (another room's point is
in the same region: the room with the lowest number keeps the region and its area, each other one
gets a warning and no area until it is removed or moved). A duplicate
number is a third warning. The warnings come from `archbuilder_model::validate::room_findings`, are
shown in the command history after a command that causes them, are listed by `inspect --check`, and
never refuse a change. Moving a wall re-derives every room at once; a room whose point ends in
another region is bounded by that region.

`archbuilder.room.place` takes `points` (each inside a closed loop of walls that has no room yet,
else it is refused), optional `name`, `number` and `department`; `archbuilder.room.place_all` puts a
room at a point inside every enclosed region of the storey that has none. A region with a net area
below `MIN_ROOM_AREA` (0.5 m²) is a sliver between walls: `place_all` skips it and reports the
count (`slivers` in the result, a line in the history), and a click of the Room tool in one is
refused with a message. Walls that lie on top of each other (collinear, sharing a stretch longer
than 1 mm) bound regions as their union, each shared stretch counted once for the longest of them,
so the region around them survives (a wall drawn over part of an outer wall leaves the room whole), and they are a warning
(`ab.model.wall_overlap`) of the commit and of `inspect --check`. Each call is one undo step.
The Room tool chains clicks until Escape or Enter. The property grid edits the text fields, the upper
limit (a choice of the levels above), the offsets and the point, and shows area, perimeter, volume
and state read-only; Delete removes selected rooms; move, copy, rotate and mirror move the point (a
copy takes the next free number). `inspect` lists number, name, storey, state, area, perimeter and
volume.

In a view from above, a room is drawn as a tag at the point (name, number, area in m² with the
language's decimal separator, or the state), a translucent fill of its region (muted for an enclosed room, the warning tone for a redundant one) and, when selected, its
outline at the base and top with the corner edges (the wireframe volume, also in 3D). Rooms have no
mesh: unselected rooms are not drawn as solids in 3D. Only the active storey's rooms are drawn, and in
a view from above only those whose point is in the visible area. A tag is centered on its point and never moved or led away: it is shown only when it lies inside the image and inside its room's region, clear of the notice, the view cube and the level labels, and clear of the tag of a larger room. Every other tag is counted in a notice at the top left ("N room tags not shown, zoom in"), never dropped silently. The level labels stay inside the view and clear of the view cube. Known limits: label sizes are estimated from the text (a high-density display may place a tag a little off); no openings that join
rooms, no sloped tops, no separation lines.

Room labels of a plan (`archbuilder_model::room_labels`, a pure function of the snapshot and a plan
view; the one thing stored is the place a label was put): for each room of the view's storey, name and number on one line
(`Name  101`) and on the next the net area in the project's area unit with the language's decimal
separator, or the state (not enclosed, redundant) when there is no area. The label is centered on
the place it was put (`label_x`, `label_y`), else on the room's point. A place outside the room,
where the label was put or where a change of the walls left it, keeps the label there with a
thin leader from the edge of its text to the nearest point of the room's boundary; a label in
another room names its own room and counts for nothing of the one it stands in (the stored
place is never rewritten by a derivation). A label that was put somewhere is not moved to fit or
to clear a dimension; only its number goes below the name where both do not fit inside its
room. `archbuilder.room.move_label` puts the label of a room `to` a point, moves it by a
`displacement`, or back to the `automatic` place (one undo step; only a place farther from the
room than the storey's drawing is wide is refused; the room's point, boundary and area do not
change). The place goes with the room when it is moved, rotated, mirrored,
copied, pasted or generated by a group. The plan in the window, the sheet preview, the PDF and
the DXF read the same labels, so the place is the same in all of them.
In every case its height is the annotation text height on paper (2.5 mm) times the view's scale,
like annotation texts. The window draws it as an anchored label and the published sheet prints it
as a text block through the notes path (PDF glyphs, DXF `TEXT`/`MTEXT` on the room layer, the sheet
preview), black on paper, so the two agree; the plan window shows these labels instead of the
screen tags above, which stay for 3D views. In the window a label is not moved or hidden to avoid
overlaps, so it can touch a door tag or another label in a small room (the same holds on paper).
Rooms hidden by a temporary hide are left out in the window only.

Picking in a view from above uses one ordered list for the hover and the click: doors and windows,
walls, the lines of roofs, roofs by extrusion and floor edges, ceiling edges, stairs, ramps and
railings, shafts and vertical openings, rooms, floors, roofs, ceilings, levels, then grids and
reference planes; a repeated click at the same spot steps down it (within a few pixels and
about 1.5 s of the last click; Escape and moving the pointer start again), and the hover shows what
the click would pick. Other views leave the pick to the viewport, with the door or window first.

#### The stair of the first slice

`archbuilder.stair` is owned by its storey (a storey that has stairs cannot be deleted). Only the
authored inputs are stored; the riser count and height, run lengths, landing, solids, railings and
the shaft opening are derived each time (`archbuilder_model::stair`).

| Field | Meaning | Rule |
|---|---|---|
| `name` | `Stair <n>` (`Merdiven <n>`) per storey by default | Not blank, unique within the storey |
| `shape` | `straight`, `l_turn` (two runs at a right angle with a square landing) or `u_turn` (two runs side by side, 0.1 m apart, in opposite directions, with a landing across both) | |
| `turn` | `left` or `right`, seen walking up; a right stair is the mirror image of a left one | |
| `x`, `y` | The start: the middle of the first riser | Within the coordinate range |
| `direction` | The direction of the first run, an angle | |
| `width` | Of the runs and the landing | 0.5 m to 10 m; 1 m by default |
| `tread` | The tread depth | 0.1 m to 2 m; 0.28 m by default |
| `max_riser` | The highest riser allowed | 0.05 m to 0.5 m; 0.18 m by default |
| `waist` | The waist of the monolithic construction | 0.05 m to 1 m; 0.15 m by default |
| `railing_left`, `railing_right` | A railing on that side | On by default |
| `top_level` | The level it arrives at; else the level above the storey | Cleared when the level is deleted |
| `pinned` | Whether the stair is pinned (schema 1.1) | Absent: unpinned |

Derived: the height (top level minus the storey's level; refused without a level above,
`ab.model.stair_no_top`), the riser count `ceil(height / max_riser)` (at least 2, or 4 for a
turn; at most 200, else `ab.model.stair_risers`), the riser height `height / count` (3.00 m with
0.18 m gives 17 risers of 0.17647 m); an L stair's first run takes the larger half of the risers,
a U stair's the smaller half, so its upper run reaches past the foot and the opening covers the
whole lower run. A run of `n` risers is `(n - 1) x tread` long; its last riser is the edge of the landing or
of the floor above. The stride `2R + T` outside 0.60–0.66 m is a warning (`ab.model.stair_stride`),
never a refusal; two stairs of one storey that overlap in plan are a warning
(`ab.model.stair_overlap`). Stair warnings carry the stair's identifier (detail `object`, field
`object` in `inspect --check`) and appear in the command history when a stair is made or edited. Solids: each run is its stepped side profile with the waist below it (measured
square to the pitch line), extruded across the width; the landing is a slab of the waist (at least
a riser) thick with its top at the landing. Railings on the sides that are on: a top rail 0.9 m
above the line of the nosings (and above the landing) along the runs and the open landing edges,
5 cm in from the edge, and posts at the ends, corners and at most 1.2 m apart. The volume (runs and
landing, railings not counted) is in the property grid and `inspect`.

Shaft opening: every floor of the storey whose level is the stair's top level loses the stair's
footprint plus 5 cm on every side except the arrival edge (a U stair's opening is the rectangle over
both runs and the gap). The opening is derived, never stored; overlapping openings are cut as one. Inside the slab it is
a new hole; across the slab's edge it is subtracted as a notch; an opening that cannot be cut
leaves the slab whole with a warning (`ab.model.stair_opening_uncut`). The floor's area, volume,
solid, picking and IFC body follow; moving or deleting the stair moves or removes the opening.

#### Winders and spirals

Three shapes turn while they climb. `l_winder` and `u_winder` are the L and U turn with winders in
place of the landing: three treads in each quarter turn, their riser lines at equal angles around
the inner corner; the risers that are not between winders are shared between the two runs as with a
landing, and each run has two at least. A `spiral` has no run: its steps turn around a center
beside the start, on the side of `turn`, with the inner edge at `radius` (schema 1.3, optional;
0.1 m when absent) and the tread depth measured on the middle of the width. Up to an inner radius
of 0.3 m a column fills it, up to the top rail at the arrival, and takes the place of the inner
railing. A turning tread is a solid of one riser and the waist, straight down at its edges; there
is no smooth underside. Under a spiral's arrival the floor above stays closed over 60 degrees, so
that the last step is reached; the rest of the last turn is its shaft opening (up to an inner
radius of 0.6 m including the middle). In IFC the stair is a `QUARTER_WINDING_STAIR`, a
`HALF_WINDING_STAIR` or a `SPIRAL_STAIR`, and its turning treads (with the column) are one
`IfcStairFlight` `WINDER` or `SPIRAL` after the flights of the runs. Known limits: always three
winders in a quarter turn, no winders in a stair by sketch, no center other than from the radius.

#### Stairs by sketch and the headroom check

A stair of the shape `sketch` takes its runs from `runs` (schema 1.2, optional): one record per run
line, the start `x0`, `y0` (the middle of the first riser) and the end `x1`, `y1` (the direction;
the run's length comes from its risers). The rules are those of the component stairs: the riser
count is `ceil(height / max_riser)`, at least two per run, shared among the runs in proportion to the
lengths of the lines; each run keeps the stair's `width`, `tread` and `waist`; between two runs
the landing is the convex hull of the last riser of one and the first riser of the next (none when
they meet); solids, rails, plan symbol and the shaft opening (the convex hull of the footprint plus 5 cm on
every side) are derived the same way and the stair is copied, moved and mirrored with its run
lines. `archbuilder.stair.create_sketch` takes the lines in `runs`. Boundary lines and riser lines
that override the generated outline are not modeled yet.

The headroom check (`ab.model.stair_headroom`, a warning) samples the walking surface at the middle
and near both edges of every tread and at the middle and corners of every landing, and looks
up at the undersides of the floors (with the shaft openings already cut out of them) and roofs
of the document; what lies below the walking surface is ignored. It reports the least clear
height, where it is and the element in the way when that is below the stair's `headroom` (schema 1.2,
optional; 2 m when absent).

#### The elevator

`archbuilder.elevator` is owned by its base storey. Stored: `x`, `y` (the middle of the car),
`direction` (where the doors face), `car_width` (across the doors, 1.1 m by default),
`car_depth` (1.4 m), `clearance` (the shaft wall clearance on every side, 0.15 m), `door_width`
(0.9 m, at most the shaft's width), `pit` (1.2 m below the base level), `overrun` (1 m above the top level),
`top_level` (else the highest level of the building) and `stops` (the levels served; else every level
from the base to the top). Derived (`archbuilder_model::elevator`): the shaft (the car grown by the clearance), a
landing door on its front side at every stop, and the shaft span, from the base level to the top
level plus the overrun. The shaft is read like a shaft element: it cuts every floor, roof and
ceiling its span passes through (the floor it stands on is not cut), so areas, solids, picking and
the room boundaries follow. The plan symbol is the shaft, the car with its cross, and a mark across
each landing door. Shaft walls and per-level door types are not generated.
`archbuilder.elevator.create` makes it; it is moved, copied and deleted like other storey elements.

IFC: an elevator is an `IfcTransportElement` of the predefined type `ELEVATOR` contained in its base
storey, with an `IfcTransportElementType` of its own and the car (its outline extruded by the car height,
2.4 m) as its body; `Pset_TransportElementElevator` holds `ClearWidth` and `ClearDepth` of the car. The openings its
shaft cuts are written as `IfcOpeningElement`s voiding the floors.

#### Dormers

`archbuilder.dormer` is owned by its roof and goes with it. Stored: `x`, `y` (the middle of the opening in
the roof, in plan), `direction` (where the front faces; down the slope by default), `width` (1.5 m),
`depth` (2 m), `pitch` (30°), `style` (`gable` or `shed`), `wall_height` (the eave above the roof at the
front, 1.2 m) and `thickness` (0.15 m). Derived (`archbuilder_model::dormer`): the opening, which the host roof reads
like a vertical opening, and the front wall (a pentagon under a gable), two cheek walls that stand on the roof and the
dormer's own roof (two planes, or one for a shed). A dormer whose opening leaves the roof, or whose
eave lies below the roof at the back, is refused. The roof's dormers move and copy with it. The
assembly ends at the depth of the opening; where it meets the host further back is not modeled.

IFC: IFC4 has no dormer. The dormer is written as the `IfcOpeningElement` voiding its roof, an
`IfcWall` for the front wall and one for the cheek walls, and an `IfcRoof` (`GABLE_ROOF` or `SHED_ROOF`)
for its roof, each with its faceted body, with the loss report entry `ab.io.ifc.dormer_as_parts`.

#### Skylights

A skylight is a record of the same type with the `style` `skylight`, made by `archbuilder.skylight.create`:
placed by its middle on a roof, 0.8 m wide and 1.2 m long along the slope (`length`; the record holds the depth in
plan). A frame (`thickness`, 0.06 m) lines the opening from the underside of the roof up to `wall_height` (0.1 m)
above its top and holds one glass pane; both lie in the slope. The corners must lie on one plane of the roof,
otherwise the command refuses it; one that loses its plane later keeps its opening and has no body. `pitch` is not
read. IFC: an `IfcWindow` `SKYLIGHT` that fills the `IfcOpeningElement` in the roof. Known limits: no skylight
types, no sash that opens, none on a roof by extrusion.

#### Vaults and domes

Both are roofs by extrusion whose profile is an arch (`arc_profile`): a segment of a circle up to a half
circle, a half ellipse where it rises higher than its half width, in chords at most 10 mm off the curve.
`archbuilder.vault.create` takes the two ends of the arch and a point on the far end and extrudes the arch.
`archbuilder.dome.create` takes a middle and a radius and stores half of the arch with `revolved`: the profile
turns about the vertical line through the plane's origin, in 24 to 64 flat sectors, and `start` and `end` are
not read. `height` is that of the springing above the storey, `rise` that of the crown above the springing.
Volume, surface, rooms, plan, 3D, mesh and IFC (`IfcRoof`, `DOME_ROOF` for a dome, else `FREEFORM`) read the same
faceted shell. Known limits: no crossing vaults, no opening or skylight in either.

#### Leaning columns and bent beams

A column stores how far its top stands from its base in plan (`lean_x`, `lean_y`), set by
`archbuilder.column.lean`: at most twice its height. Its section is square to the axis and its foot and head
are level, so the length is that of the axis and the height that of the storey. A beam stores the rise of its
arc in plan (`bend`, positive to the left of its direction, at most half the distance of its ends), set by
`archbuilder.beam.bend`; the axis is a chain of chords at most 10 mm off the arc, mitered at the corners, with
the heights of the ends spread evenly along it. Cuts at columns and extensions are measured along the axis. Both
turn and mirror with the element, and `Body::path` holds the axis for readers that need more than its ends.
IFC gets the faces of the body with the section's type and profile; the analytical model gets one member for
each chord. Known limits: a leaning column takes no space from a wall, floor or roof and gives none; a bent beam
holds no reinforcement.

#### Roof edge elements

`archbuilder.roof_edge` is owned by its roof. Stored: `role` (`fascia` or `gutter`), `profile` (a
closed loop of `u`, `v`: `u` outward from the eave, `v` up from the underside at the eave) and `edges`
(numbers in the roof's edge list). Only an edge that defines a slope has an eave; another is an orphan
(`ab.model.roof_edge_orphan`, a warning), never rebound. The profile is swept along the roof's outline with its
overhangs by the machinery of floor edges (`floor_edge::sweep`), mitered at the corners, the height of
each eave read from the roof surface. Defaults: a 25 x 150 mm board for a fascia, a 120 x 100 mm box channel for a
gutter. Soffits and sweeps along gable edges are not modeled yet.

IFC: a fascia is an `IfcCovering` of the predefined type `MOLDING` with its swept body (IFC4 has no fascia; the
loss report records the approximation, `ab.io.ifc.fascia_as_covering`). A fascia carries `Pset_CoveringCommon.IsExternal`. A gutter is an `IfcPipeSegment`
of the predefined type `GUTTER` with its swept body.

A glazed roof (a curtain grid on the faces of a roof) is not modeled yet: the grid rules of curtain
walls work on a wall's baseline and height, not on the planes of a roof.
Stairs do not bound rooms.

`archbuilder.stair.create` takes `start`, `to` (a point the first run heads toward) or
`direction`, `shape`, `turn`, `width`, `tread`, `max_riser`, `waist`, `top_level` and `name`; one
call is one undo step. The Stair tool (Architecture tab Stair, Structure menu, the typed shortcut `ST`, the
words `stair` and `merdiven`, New stair in the context menu with nothing selected) asks for the start
and the direction point with the keywords straight, L turn and U turn (a turn asks for the side),
width and tread (another answer to the turn prompt asks the side again, naming the valid answers); every
prompt shows the riser count and height, a dashed preview follows the pointer, and the next stair
starts with the shape, turn, width and tread of the last one. The property grid edits the shape, turn, width, tread, highest riser, waist, railing sides,
point and the top level (a choice), and shows the storey, direction, risers, riser height, run
lengths, stride and volume read-only. Delete, move, copy, rotate, mirror (a mirror swaps the turn
and the railing sides), dragging, copy, cut and paste (the opening follows the pasted stair) and hide
and isolate work on stairs, all through one list of element kinds (`types::ELEMENTS`); its warnings
appear in the history after any change, an edit of the grid and a paste included; the outliner
lists them under their storey after the floors. In a view from above the active storey's stairs
show the outline, a line per riser, a break line where the plan cut 1.2 m above the base crosses
the stair, the risers above it lighter and dashed, and the walking line with an arrow and the up
text (`UP`, `YUKARI`) just outside the foot. On the storey of the top level the arriving stair shows
the risers above that cut normal and the rest lighter, the break line, the opening's outline and
the walking line from the arrival down to the foot, with the down text (`DN`, `AŞAĞI`) just outside
the arrival. Known limits: no nosings, no multistorey repeat. How the
stair is built (`carriage` and the sizes beside it) decides its bodies: a cast slab, or beams or
strings with treads and risers.

IFC mapping: an `IfcStair` (`STRAIGHT_RUN_STAIR`, `QUARTER_TURN_STAIR` for an L, `HALF_TURN_STAIR` for a U) with no body of
its own, contained in its storey, aggregating (`IfcRelAggregates`, parts not contained) an `IfcStairFlight` per run (`STRAIGHT`;
`NumberOfRisers`, `NumberOfTreads` (one less than the risers: the last riser meets the landing or the floor), `RiserHeight`,
`TreadLength`; `Qto_StairFlightBaseQuantities` with the walking-line `Length`, `GrossVolume`, `NetVolume`), an `IfcSlab` `LANDING` for
the landing (`Qto_SlabBaseQuantities`) and an `IfcRailing` `GUARDRAIL` for each side that has one (`Qto_RailingBaseQuantities.Length`).
Every part has a faceted B-rep in the storey's frame and a `GlobalId` derived from the stair's. Its shaft opening is
written as a hole (or notch) of the profile of the slab above, and that slab's net area and volume
have it taken out. The standard property sets carry typed values with the measure types of the IFC4 templates, only for
what the model knows: `Pset_StairCommon` (`NumberOfRiser`, `NumberOfTreads`, `RiserHeight`, `TreadLength`, `WaistThickness`,
`RequiredHeadroom`), `Pset_StairFlightCommon` (the counts, `RiserHeight`, `TreadLength`), `Pset_RampCommon`
(`RequiredSlope`, the type's largest slope as an angle), `Pset_RampFlightCommon` (`Slope`, `ClearWidth`) and
`Pset_RailingCommon` (`Height`); the flight's counts and dimensions are also attributes of the `IfcStairFlight`.
`Pset_DoorCommon` and `Pset_WindowCommon` hold `IsExternal` (the exposure of the host wall's type), `Pset_SlabCommon` the
`PitchAngle` of a floor, `Pset_SpaceCommon` the room number as `Reference` and `IsExternal`.
A ramp is an `IfcRamp` (`STRAIGHT_RUN_RAMP`) aggregating an `IfcRampFlight` (`STRAIGHT`, `Qto_RampFlightBaseQuantities`: sloped
`Length`, `Width` for a slab of constant thickness, areas, volumes), an `IfcSlab` `LANDING` for each landing and its hosted
railings. A railing record hosted on a stair or ramp is an `IfcRailing` `GUARDRAIL` that is a part of it; a railing by path is a
`BALUSTRADE` contained in its storey (`Qto_RailingBaseQuantities.Length`).

#### Railings and ramps

`archbuilder.railing` is a railing by path (points with a height above the level and the bulge of
the arc to the next point) or hosted on another element, with a type, the extension at each end of
the rail and the railing its top rail continues to. `archbuilder.ramp` is a straight run with a
landing at each end, a width, a thickness and a form. `archbuilder.railing_type` holds the height
of the top rail, the profiles, an optional handrail, the baluster spacing, the post size, the distance between posts and how
the rail turns at a corner (miter or fillet); `archbuilder.ramp_type` holds the largest slope and
the thickness. Only these inputs are stored; the walking surface, the posts, the balusters, the
rails and the solids are derived each time.

Types. The type editor lists railing types and ramp types next to the element types: it shows the
type of the selected railing or ramp, edits all its values (checked as typed, one
`archbuilder.railing_type.define` or `archbuilder.ramp_type.define` on Apply, so every railing or
ramp of the type changes in one undo step), duplicates it (`archbuilder.type.duplicate`) and
deletes it, asking for the type its railings or ramps get instead (`archbuilder.type.delete`).
Create similar starts the railing or ramp tool with the type of the selected one; match type
(`archbuilder.type.match`) gives the railings or ramps picked after the source its type, and
leaves objects of another kind alone.

Hosts. A railing is hosted on a stair, a ramp, a floor or a floor edge element (`host`, with
`side`). On a floor it stands on one edge of the boundary (`host_edge`, the number of the vertex
the edge starts at) or, without a number, on the whole outer boundary; on a floor edge element it
stands on one of its chains (`host_edge`, the first chain without it). The rail is on the top of
the slab, 0.05 m in from the edge, so it follows the floor whenever the boundary moves (edges that
follow walls included), and an edge the floor no longer has leaves the railing without a path,
reported as such and never moved to another edge. A railing goes with its host when the host is
deleted. Known limit: copying or pasting a floor does not copy the railings hosted on it.

Rails and joins. The top rail and the handrail are swept along the path in one solid for each
stretch, with a ring of the section at every point in the plane that bisects the two bars meeting
there: a true miter, so the joined bars neither overlap nor leave a gap and the solid has the
volume of the center line times the section. The type's corner setting (miter or fillet) decides
whether the path is rounded before it is swept. A path that turns back on itself by more than 120
degrees is cut square there, and a bar shorter than the miters at its ends is drawn as two bars
that overlap (the only place the overlap remains). A hosted rail has transitions at the joins of
its path: a landing where the slope changes and the heading does not, a turn where the heading
changes (`Derived::transitions`), each with a post and the corner of the type. When a railing
continues to another, its rail is mitered at the first point of the next one's rail and runs to
the middle of the next one's first bar, where the next one's own rail starts; the next one has no
extension at its start, as the first has none at its end.

Ramps of several runs and by sketch. After the first run a ramp can have more runs (`runs`, at
most 16), each with the turn at the middle of the landing before it (to the left when positive, at
most 135 degrees, and the landing must hold the miter of the turn), its length, its landing and,
optionally, its own slope. The slope that carries the rise over all the runs is shared by the runs
that have none of their own; setting the slope of one run (`archbuilder.ramp.set_run`) changes the
elevations of every run after it and none before it, and the top then differs from the level the
ramp was to reach, which is a warning (`ab.model.ramp_top`) along with a run steeper than the
largest slope of the type (`ab.model.ramp_slope`, for any run). `archbuilder.ramp.add_run` adds a
run, `set_run` changes or removes one. The body is a set of convex pieces over the band along the
center line (mitered where it turns), each with the plane its top follows; a slab has the
thickness below the top, a solid a level underside. A ramp by sketch has a `boundary` of straight
edges (a simple polygon) and the run line of its foot, direction and lengths: the slope rises
along the run line over the whole boundary, between the two landings. Its opening in the floor of
the level it arrives at is the boundary up to the arrival edge, and a railing hosted on it stands
on the extremes of the boundary across the run line. In the tool the keyword `sketch` at the first
prompt asks for the run line and then the points of the boundary, ended with Enter. The record
holds `slope`, `runs` and `boundary` only when used (schema 1.1; older files load).

Bounds and drawing. A railing gets at most 4 000 balusters ([`railing::MAX_BALUSTERS`]): one that
would need more has none, keeps its rails and posts and is reported (`ab.model.railing_balusters`),
and `archbuilder.railing.create` says so (`balusters_capped`); the count is computed before any
baluster is. In a plan view ramps and railings are drawn under their own categories (`ramp`,
`railing`, flags `show_ramps` and `show_railings`), not under stairs; components are drawn under
`component` (flag `show_components`, in plan and model views, absent in older files and then shown), and each run of a ramp has
its slope in percent written at its middle (with the decimal separator of the language, marked when
it passes the type's largest slope). While the railing or ramp tool asks for points, a dashed
preview follows the pointer: the path so far for a railing, the outline and walking line of the
ramp from its foot, the run line and the boundary so far for a ramp by sketch. Typing `railing`
(`korkuluk`) or `ramp` (`rampa`) at the command line starts the tool, and Repeat repeats it.

#### The roof of the first slice

`archbuilder.roof` (schema 1.0) is a roof by footprint, owned by its storey. Only the authored
inputs are stored; the outline, the surface, the ridges, hips and valleys and the slab are derived
each time (`archbuilder_model::roof`).

| Field | Meaning | Rule |
|---|---|---|
| `name` | `Roof <n>` (`Çatı <n>`) per storey by default | Not blank, unique within the storey |
| `thickness` | The slab's thickness: the total of its type's layers | A copy of the type, written only with it |
| `base_offset` | The underside along the footprint line (the wall line) above the storey's level | -1000 m to 1000 m; by default the top of the highest picked wall, else 0 |
| `edges` | The footprint, one loop in order, straight edges only. Each edge record: the authored start point `x`, `y`; the optional association `wall`, `face` and `offset` of a floor edge; `sloped` (whether the edge defines a slope); `slope` (an angle, kept while the edge is a gable); `overhang` (absent: the roof's) | 3 to 256 edges; slope 1° to 85°; overhang 0 to 10 m |
| `overhang` | The overhang of the edges without their own | 0 to 10 m; 0.5 m by default |
| `roof_type` | The roof type | Absent only in a file edited by hand |
| `pinned` | Whether the roof is pinned | Absent: unpinned |

Derived: the footprint, from the authored points and the wall faces the associated edges follow,
exactly as a floor's boundary (so moving or rethickening a picked wall moves the roof; deleting it
freezes the edge where it was); the outline, every footprint edge moved outward by its overhang;
the underside, in which each sloped edge's plane passes through its footprint edge at the base
height and rises inward at the edge's slope, an overhang dropping below the base by the overhang
times the slope, and a gable edge's plane is vertical through its outline edge. It is solved as
the weighted straight skeleton (`arc_geom::weighted_skeleton`) of the footprint with each sloped
edge moved out to where its plane is as low as the lowest eave, and clipped to the outline. The
slab lies between the underside and the top, whose planes are the underside's moved square to the
slope by the type's thickness (so the layers are across the slope) and solved the same way. The
lines of the skeleton inside the outline are the ridges (level), the hips (from convex corners)
and the valleys (from inward corners). The surface of a roof is derived once per document
revision and shared by the viewport, the plan, picking and the walls under it.

Rules, checked on every commit that touches the roof or a wall one of its edges follows: the
footprint is a simple loop of edges of at least 1 mm (`ab.model.roof_footprint`); the outline does
not cross or touch itself (`ab.model.roof_outline`); at least one edge slopes
(`ab.model.roof_no_slope`); neighboring collinear edges have one slope
(`ab.model.roof_collinear_slopes`); every part of the outline is reached by a sloped edge and no
gable edge meets an inward corner, whose vertical plane would run into the roof
(`ab.model.roof_unclosed`); the surface could be computed and its cells cover the outline
(`ab.model.roof_degenerate`). The last three name the point near the problem. A roof is never given
invented vertical faces or a surface that does not cover its outline.

`archbuilder.roof.create` takes `points`, `walls` or `picks` (as a floor; picked walls give edges
on their exterior faces), `face`, `edge_offset`, `slope` (15° by default), `gables` (the numbers of
the edges without slope), `overhang`, `base_offset`, `type` and `name`. `archbuilder.roof.set_edge`
sets `sloped`, `slope` and `overhang` (or the roof's again with `roof_overhang`) of the given edges
(all when none are given); a new slope reaches the sloped edges and is kept by the gables.
`archbuilder.roof.move_vertex` moves a footprint point (the two edges at it stop following walls,
fixed where they were); `archbuilder.roof.move_edge` moves an edge outward or inward (an edge that
follows a wall keeps following it at a new offset). Delete, move, copy, rotate, mirror, copy and
paste, hide and isolate take roofs through the shared kind list; the outliner lists them after the
stairs. Roof types are as floor types (layers from the top down); a new project starts with a
generic 300 mm roof type and timber rafters with insulation under tiles, and a document without
roof types gets the same two when its first roof is made.

The eave cut. A roof type decides how the eave end of the slab is cut on every sloped edge of
every roof of that type; the setting is the type's, so changing it re-derives all of those roofs
in one undo step, and a gable edge keeps its vertical plane. It is measured in the vertical section
square to the eave edge, from the slab's top corner on the outline (the line the overhang
reaches); no cut reaches outside the outline, and the overhang, the base height and the underside
that walls attach to do not change. `plumb` is a vertical end face from the underside up to the top
(the form of every roof before the setting existed). `square` is an end face square to the slope
through the top corner, which pulls the underside back from the outline by the thickness times the
sine of the slope. `two_cut_plumb` is a vertical face of the `fascia_depth`, measured down from the
top corner, and then a level soffit back to the underside; `two_cut_square` is a face square to the
slope whose length along it is the `fascia_depth`, and then a level soffit. A fascia depth at least
as long as the whole end face leaves no soffit and the cut equals the single form. All layers of
the type share the cut faces: the layer boundaries are parallel to the slope, so each layer ends at
the same cut plane and keeps its thickness square to the slope. Where two neighboring sloped edges
meet at a corner the cut planes meet in a miter, and the soffits of two-cut ends must end at one
height there (equal overhang, slope and fascia depth on both edges); otherwise the roof is refused
with `ab.model.roof_cut_conflict`, naming the point, rather than given a step. The viewport, the
volumes and the IFC body (`IfcFacetedBrep`) all follow the cut. Roofs by extrusion keep the
square end of their profile; the setting does not reach them.

The `.archb` addition is backward compatible: the record types `archbuilder.roof` and
`archbuilder.roof_type` (whose optional `rafter_cut` and `fascia_depth` are schema 1.1), the wall's optional `top_offset` and `top_attach` (schema 1.4) and the
project's optional `slope_unit` (schema 1.1) are new, so files from before roofs load unchanged.

In the application the Roof tool (Architecture tab, Structure menu, `RF`, the words `roof`, `çatı`, `cati`,
New roof in the context menu) is the floor tool's picks and sketch with the keywords `slope` (`s`;
`k` switches to the sketch), `overhang` and `base`; a prompt's own shortcut letter wins over the
English letters of other keywords. The slope is typed as in the grid below and refused outside 1°
to 85° with the range named. The property grid edits the type, base offset, overhang and one slope for
every sloped edge (a note when they differ), then per edge whether it defines a slope, its slope (typed in the project's
slope unit, `slope_unit` of the project: degrees, percent or rise to run, degrees for a file from
before it; an angle with `°`, a percentage with `%` or a rise over a run such as `1:2` is read
whatever the unit, and a value outside the range is refused naming it) and its overhang; it shows the
storey, the plan area, the top elevation, the attached walls and the walls the edges follow. A
selected roof has a square handle at each footprint point and a diamond at the middle of each
edge. In a view from above the slabs of the roofs of the active storey are left out of the viewport, so
the walls the plan cuts stay in view and are picked first; the roofs show a faint tint, the
outline with the overhangs, the ridges and hips as lighter lines and the valleys dashed, and on
each sloped edge an arrow down the slope with the slope as text, moved along the edge where it
would cover a room tag or another text (none where nothing is free). The drawing follows the
camera of each frame.

Wall tops: `archbuilder.wall.attach_top` attaches the tops of the given or selected walls to a
`target` roof or floor, else to the roof over each wall's middle with the lowest underside above
its base, else to the floor of the next storey up (in the application Attach top asks for walls
when none are selected, then for a click on the roof or floor; Enter takes the one above, and the
history says how many walls follow and how many cannot); `archbuilder.wall.detach_top` detaches them,
and each wall has the top it had before (its level, offset or height were kept). A wall attached
to a roof is made from its joined footprint cut by the cells of the roof's underside: each piece
rises to its cell's plane, so a wall at a gable end gets its triangle, a wall under hips or valleys
its sloping top and an eaves wall a top sloping across its thickness; a part of the wall outside
the roof's outline keeps its own top, with a vertical step where they meet. A wall attached to a
floor stops level at the floor's underside. Nothing derived is stored, so a roof edit (slope, footprint,
type, base offset) moves the tops in the same transaction; a wall that cannot follow (no part under
the roof, an underside down to its base) keeps its own top with the warning
`ab.model.wall_attach_failed`. Deleting a roof or floor detaches its walls in the same step and says
how many. Typed shortcuts `AT` and `DT`; the context menu of a selection with walls has Attach top and
Detach top. Known limits: no base attachment, no courtyards or holes, no roof joins or cuts with other
roofs, no rafter cuts, fascias or dormers, and a wall top clipped to a roof keeps the openings of its
doors and windows only where they stay below the underside.

IFC mapping: a roof is an `IfcRoof` contained in its storey, with its slab as an `IfcFacetedBrep`
in the storey's coordinates, `PredefinedType` `HIP_ROOF` when every edge slopes, `GABLE_ROOF` for
four edges of which two are gables, `SHED_ROOF` for one sloped edge, else `FREEFORM`,
`Qto_RoofBaseQuantities` (`GrossArea`, the sloped area; `ProjectedArea`) and `Pset_RoofCommon`
(`IsExternal`). Its type is an `IfcRoofType` with the type's `IfcMaterialLayerSet`. A wall attached
to a roof writes its clipped solid as an `IfcFacetedBrep` (its openings stay `IfcOpeningElement`s),
with the gross volume and height of that solid.

IFC mapping: an enclosed room is an `IfcSpace` aggregated by its `IfcBuildingStorey` with
`IfcRelAggregates` (not contained), `PredefinedType` `INTERNAL`, with a body of an extruded area
solid of its boundary, with the courtyards as voids, from the base up by the height, or, when its top is not level
or lower than its upper limit, the room's solid: an extrusion up to the level top, else a faceted B-rep. `Name` is the room number and `LongName` the
room name (a room without a number takes its name as `Name` and has no `LongName`).
`Qto_SpaceBaseQuantities` holds `NetFloorArea` (at the wall faces), `GrossFloorArea` (to the wall
center lines), `NetPerimeter` (the outer loop plus every courtyard loop), `Height` (the mean height of the solid) and
`NetVolume` (the volume of the solid); the number is the `Name`. An unenclosed room has no
region and a redundant room shares its region with another room; neither is written, and the loss
report names each one (`ab.io.ifc.room_unenclosed`, `ab.io.ifc.room_redundant`).

IFC mapping of ceilings and openings: a ceiling is an `IfcCovering` with `PredefinedType` `CEILING`, contained in
its storey, with an extruded area solid of its boundary (holes included) from its underside up by the thickness, or an
`IfcFacetedBrep` when it slopes, `Qto_CoveringBaseQuantities` (`Width`, `GrossArea`, `NetArea`) and
`Pset_CoveringCommon` (`IsExternal`); its type is an `IfcCoveringType` with the type's `IfcMaterialLayerSet`. A wall
opening is an `IfcOpeningElement` with `IfcRelVoidsElement` on its wall, its profile in the wall's plane
(an arch as chords) extruded across the wall. A shaft is one `IfcOpeningElement` for each floor, roof and ceiling it
cuts, each voiding that host; a vertical opening is one on its host. The bodies of the hosts are written with the cuts
taken out as well (a roof cut that cannot be made is reported as `ab.io.ifc.cut_not_applied`). Arc edges and
arches are written as chords (`ab.io.ifc.arc_faceted`).

Backward-compatible `.archb` additions: the record kinds `archbuilder.ceiling`, `archbuilder.ceiling_type`,
`archbuilder.wall_opening`, `archbuilder.shaft` and `archbuilder.vertical_opening`, each at schema 1.0. A file from before
them has none and loads as it was; a document gets the two default ceiling types when it makes its first ceiling.

#### The ceiling, the openings and the room solid of the first slice

`archbuilder.ceiling` (schema 1.0) is a ceiling owned by its storey. Its first seven fields have the
positions and meaning of a floor's (`name`, `thickness`, the underside's height, `vertices`,
`ceiling_type`, `pinned`, `arcs`), so a ceiling's boundary is read, associated with wall faces and
edited with the floor's sketch (`archbuilder.floor.edit_boundary` takes a ceiling too). The
boundary, the underside, the grid lines and the body are derived and kept per ceiling while the
objects they read are the same objects ([`archbuilder_model::ceiling::derived`]): the ceiling, its
walls, type, storey and level, its vertical openings and the shafts. A room renamed, a floor edited
or a ceiling of another storey recomputes nothing.

| Field | Meaning | Rule |
|---|---|---|
| `name` | `Ceiling <n>` (`Tavan <n>`) per storey by default | Not blank, unique within the storey |
| `thickness` | The body above the underside: the total of its type's layers | A copy of the type, written only with it |
| `height_offset` | The underside's height above the storey's level, at the slope arrow's start line when there is one | -1000 m to 1000 m; the type's, 2.6 m by default |
| `vertices`, `arcs` | The boundary as in a floor: loops of vertices with an optional wall face association, arc edges as bulges | As a floor's; a click inside a room takes the room's region, the loop of walls that bound rooms at their interior faces |
| `ceiling_type` | The ceiling type | Absent only in a file edited by hand |
| `grid_x`, `grid_y`, `grid_rotation` | The origin and the rotation of the type's grid pattern, absolute: they stay when the boundary changes | 0 by default |
| `slope_x`, `slope_y`, `slope_direction`, `slope_length` | A slope arrow: a point of the start line, the direction the underside rises in and the arrow's length | Absent point: a flat ceiling |
| `slope`, `end_height` | The arrow's rise: an angle (at most 85°), or the underside's height above the level at the arrow's end | `slope` wins when both are set |
| `pinned` | Whether the ceiling is pinned | Absent: unpinned |

`archbuilder.ceiling_type` has the layers and core of a floor type and, after them, `height_offset`
(the height a new ceiling gets, 2.6 m), `grid_x` and `grid_y` (the tile size, 0 for a plain
ceiling) and `grid_angle`. A new project has two: a generic 20 mm board and a suspended grid of 600
by 600 mm tiles (named in the interface language). In plan the ceiling is above the cut: its outline
is dashed, its grid lines are clipped to its boundary (a ceiling that would need more than 2000 lines
of one direction draws none), and a slope arrow shows its start line, direction and slope; nothing is
filled and the plan picks a ceiling only where nothing else is.

A ceiling stays between its storey's level and what is over its own footprint: the slab or roof
above, else the level above. A command that makes or changes a ceiling so that it leaves that range
(create, paste, copy, move and the other modify tools, a drag, a property) is refused with a message
that names the ceiling and the element. A change of what is above (a slab, a roof, the walls they
follow, a level, a storey) that leaves a ceiling out of its range is carried out: the command line
says so once and the warnings panel lists it until it is fixed. Such a finding never refuses an
unrelated edit.

`archbuilder.wall_opening` (schema 1.0) is a bare opening hosted by a wall (the header owner), placed like a
door by its distance along the baseline. `distance`, `width`, `height` (the arch's rise
included), `sill` have the meaning of a door's; `rise` is the sagitta of a circular arch on top (0:
a rectangle), `pinned`. It is an insert of the wall (`archbuilder_model::insert::Kind::Opening`):
the wall's body, its plan lines and its quantities are cut by it, it moves, mirrors and copies with the wall
and is refused where a door would be. `profile` (schema 1.1, optional) is a sketched outline instead of a
rectangle or an arch: three to 32 points in meters from the opening's lower left corner, x along the baseline and y
up, kept inside `width` and `height`, never crossing themselves (`ab.model.insert_profile`). `archbuilder.opening.place`
takes the outline as `profile` in the wall's elevation (x from the baseline's start, y above the wall's base) and
derives the distance, width, height and sill from its bounds; the wall is cut normal to its face through its whole
thickness and the opening is exported as an `IfcOpeningElement` with that profile.

`archbuilder.shaft` (schema 1.0) is a footprint (`vertices`, `arcs`) with a base and a top: `base_level`
(absent: the level of its storey) and `base_offset`, `top_level` (absent: the level above its
storey) and `top_offset`, and `pinned`. It cuts every floor, roof and ceiling whose body its span
overlaps by more than a tolerance (touching a face cuts nothing), now and when the element is added
later. `archbuilder.vertical_opening` is a footprint cut in one floor, roof or ceiling, which hosts it
(the header owner); it goes where its host goes when the host is moved or copied. A floor's area and
volume, a ceiling's, and a roof's body have the openings taken out; a cut that crosses a ridge, hip or
valley of a roof is not cut in its body (the opening is still written as a void, and the loss report
says so). The plan marks a shaft with its outline and a cross on every storey whose level is within
its span. `archbuilder.dormer_opening.create` cuts a roof where the selected walls of a dormer meet it: it is a
vertical opening of the roof whose edges follow the faces of the walls (`face`, `edge_offset`), so it moves with
them. Three or more walls that meet around make a closed outline; two or more in a chain give an open one that the
roof closes along the line where the dormer meets it. The walls and the roof default to the selection. A dormer roof
as an element of its own is not tied to the cut.

In the application the tools are in the Architecture tab, the Selection tab and the Structure menu and have the typed shortcuts
`CL` (ceiling: a click inside a room makes it, `sketch` sketches it), `OP` (wall opening, placed like a door; the
keyword `rise` makes it an arch), `SH` (shaft, a sketch) and `VO` (vertical opening in the selected floor, roof
or ceiling, a sketch); `SO` sets a ceiling's slope arrow (`archbuilder.ceiling.set_slope` with `from`, `to` and
`slope` or `end_height`). The property grid types a ceiling's slope (a new arrow runs along x across its boundary), grid
origin and rotation, a shaft's base and top levels and offsets, and shows a room's height and volume. A double click on a
ceiling opens its boundary sketch.

A room's solid (`archbuilder_model::room::shape`) is its footprint under a top that follows, piece by
piece, the lowest of the ceilings of its storey, the roofs and the floors of the storeys above that
lie above the room's base (openings taken out), else its upper limit; a surface above the limit does not bound the room.
Surfaces are ordered by their lowest elevation over the room: the lowest governs where it covers, the
next governs the rest. The volume is exact for planar pieces; the height is the mean height, the
unbounded height is the limit's. The area is the footprint's and unchanged. The IFC space has this
body (an extrusion when the top is level). The result is kept per room while the room, the walls
of its storey with their types, the ceilings of the storey, the roofs, the floors above, the levels,
the storeys, the stairs and the openings are the same objects.

#### The plan view of the first slice

`archbuilder.plan_view` is the plan view of a storey, owned by it (deleting the storey
deletes its views). Its record holds authored settings only: the cut height above the storey's level
(1.2 m by default), an optional top above the level (else the next level, else 3 m), whether the
overhead range between the cut and the top is drawn, the scale denominator (100), the detail level
(`coarse`, `medium`, `fine`), whether the storey below shows faint underneath, one flag per category
(walls, floors, roofs, ceilings, doors, windows, stairs, rooms, openings and shafts, and, in schema
1.1, railings and ramps, which a file from before it shows; ceilings are off in a new view, since
they belong to ceiling plans), the elements hidden in this view (one optional
reference each; deleting an element drops its entry), the bottom of the range relative to the level
(0 by default) and the view depth below it (1 cm under the level by default, so a slab whose top is
the level is beyond the cut). Everything below the cut down to the view depth draws beyond the cut.
Names are unique within a storey; the view depth must not lie above the bottom, the bottom must lie
below the cut and the cut below the top.

Plan and model views also carry named settings (a list of key and value, `view_settings`, written
with `archbuilder.view.set_setting`), a view template reference, category overrides and filters with
their overrides. `archbuilder.view_filter` (name, category keys, rule formula),
`archbuilder.view_template` (name and, each optional, scale, detail, hidden categories, overrides,
filters and named settings: what is present is set by the template) and `archbuilder.object_style` (category, color,
line weight) are records of the project. What a view draws is resolved at read time: the view's
hiding, then its filters in order, then its category overrides, then the object styles.

A saved 3D view keeps how it is displayed as named settings, and only what differs from the default:
`display.edges` and `display.smooth` (`on`, `off`), `display.transparency` (percent),
`display.silhouettes` (line weight in millimeters), `display.shadows` and `display.corners` (`on`,
`off`), `display.fade` (`off`, or start, end and strength in percent, separated by commas; the depth
runs from the nearest to the farthest point), `display.sunlight` (`on`, `off`), `display.strengths`
(sun, sky and cast shadows in percent) and `display.sun` (latitude, longitude, date, time and hours
ahead of universal time, written as the `sun` setting of plan views). A template that sets the display stores all of
them with `display.style`; a value that cannot be read takes its default. A file written before
these settings opens with the defaults, which look as before.

`display.white` (`on`, `off`), `display.hand` (percent) and `display.explode` (the gap between storeys
and the gap over roofs and ceilings, in meters) belong to the presentation of the same view.
`display.moved.<n>` moves elements in the view alone: the offset, a semicolon and the identifiers. The
model never moves; a plan or a section never reads these.

The color scheme of a plan is `color_scheme` (what colors the rooms) with `color_scheme.bands` (the
numbers between the ranges, in meters and square meters), `color_scheme.colors` (own colors by entry)
and `color_scheme.legend` (the place of the legend on the sheet in millimeters).

Every storey has one default view named after it, made with the storey (`archbuilder.project.new`,
`archbuilder.storey.add`). `archbuilder.view.duplicate` copies a view under a new name,
`archbuilder.view.rename` renames it, `archbuilder.view.delete` deletes it (the last view of a storey
stays), `archbuilder.view.hide_elements` and `archbuilder.view.show_elements` change the elements
hidden in it, and the property grid edits the other settings through `archbuilder.property.set`; each
is one undo step. A document saved before views existed has none and opens unmodified: the outliner
lists its storeys among the views, and opening one shows the storey's default view (the settings of a
new view), which exists only while it is shown and is never written, so opening it is no edit and no
undo step. The property grid shows its settings with a note that it is the storey's default view.
The first change of a setting (`archbuilder.view.set`), a rename, a duplicate (which keeps the default
as a view beside its copy) or a hide in view makes the view and applies the change in one undo step;
undoing it shows the default view again and, back at the saved state, the document is unmodified.
It cannot be deleted. The record type is a backward-compatible addition to the `.archb`
format: an older application reading a newer file sees the views as records it does not know.

The drawing a view is built from carries the document revision it was resolved against
(`plan::Built::source_revision`). The application shows an open plan view as updating until the
drawing of the current revision is extracted, and never presents a result of an older revision as
current.

#### Selection sets and model statistics

`archbuilder.selection_set` (schema 1.0) is a named, saved list of elements, owned by the project.
The record holds a name (unique among the sets, case folded) and its members as one optional
reference each; element identifiers never change, so a set stays valid across edits, and deleting an
element removes it from every set (the delete is one undo step that also restores the entry). Only
building elements are members (not levels, storeys or types). `archbuilder.set.create` (the given
elements, else the selected ones), `archbuilder.set.update` (add and remove members),
`archbuilder.set.rename` and `archbuilder.set.delete` are each one undo step;
`archbuilder.set.select` makes the members the selection (or adds them) and changes no document.
Rule-based sets (category and parameter conditions) and a report of the members dropped by a delete
are not built yet. In the window, the Save set button asks for a name and saves the selection; the
Select set button asks for the name of a set (the first by default) and selects its members.

`archbuilder.model.statistics` returns a report derived from the document and never stored: element
counts by kind, by type (instances without a type under an empty name) and by storey, and the number
of plan views, selection sets and element types. `archbuilder-cli inspect` prints it as `statistics`
beside the `selection_sets` list; the window's Statistics button says it in one line above the
command line.

`archbuilder.model.performance` is the performance adviser of a model
([`archbuilder_model::health::performance`]): the encoded size of every table of the document by type
key, the element types that take the most bytes, the number of plan views, and the measured cost of
the derivation of each element kind — the walls' cleaned pieces, the floors' solids, the ceilings and
the rooms — slowest first. A table longer than 2048 objects is scaled from the objects it encoded, a
kind is measured over at most 128 elements and the measurements stop after 200 ms, so the report
answers on a large model too; each row says how many objects it measured. The cost is measured, not
estimated: it says which kinds an edit makes expensive, not how fast a machine is.

#### Quantity rules and the schedule

The base quantities of the elements are derived by one rule set, `archbuilder_model::quantity`
(AB-SCHED-012): the length of a wall's baseline, a stair's runs, a ramp's run and landings and a
railing's path; the width of a wall, floor, ceiling, stair, ramp and opening; the height of a wall,
room and opening and a ramp's rise; a floor's boundary and a room's outer loop and holes as
perimeters; net areas (a floor's holes, a room's shafts and a ceiling's openings out) and gross
areas (a floor's outer loop, a room to the wall center lines, a ceiling's raw boundary, a roof's
sloped surface); a wall's side face; a roof's plan projection; net volumes (a wall's layers with
its openings cut, a room under the surface that bounds it) and gross volumes (the wall's layers
with the openings in). Schedules, material takeoffs and IFC quantity sets read these rules and
none of them recomputes a measure; the kinds that carry no material of their own (shafts and
vertical openings are voids their hosts count net) have no rule. The IFC quantity sets of walls,
slabs, spaces, ceilings, roofs, doors and windows read the rules; the flights, landings and rails
of stairs and ramps, the parts of curtain walls and family instances are measured per part by
their exporters and are not yet routed through the rules, and a curtain wall, a component, a
dormer, a fascia and a foreign element have no schedule row yet. `archbuilder.model.schedule`
returns the rows — one per element, the kinds in a fixed order — and `archbuilder-cli inspect`
prints them as `schedule`.

A `Schedule` is a saved record (`archbuilder.schedule`, owned by the project): a category (doors,
windows, rooms, walls), the columns (a built-in field of the category or a calculated field: a
key, a formula of the bounded expression language and a number, text or truth-value result), a
filter formula, sort keys, an optional grouping field and whether rows are itemized or aggregated.
Fields: `name`, `category`, `fields` (records of `key`, optional `formula`, optional `data`),
`filter`, `sort`, `group`, `itemized`. `archbuilder_model::schedule::table` derives the table
(rows with their elements, cells, group totals and totals) from a snapshot, never stored; formulas
read the fields by key as plain numbers in base units. `archbuilder.schedule.set_cell` writes a
cell to the element, or to its type when the type decides the value, and returns how many elements
changed; calculated and measured cells refuse edits. `archbuilder.schedule.select` selects a
row's elements and `archbuilder.schedule.export_csv` (also `archbuilder-cli schedule`) writes CSV.
Percentages of totals, library and shared fields, several categories in one schedule and the
placement of a schedule on a sheet are not built yet.

The drawing is derived ([`archbuilder_model::plan`]) and never stored: an implementation of the
`arc-view` source interface for one view. A wall gives one part per layer of its cleaned solids, with
the layer's material as the join key, so the layers of one material join across walls and a seam shows
only where materials differ (coarse detail joins all layers of all walls); a floor gives a part per
layer of its type; roofs, ceilings, stairs, doors and windows (at fine detail) give bodies. Symbols,
which are curves, come with their objects: the door swing and leaf line, the glass lines of a window,
the walking line, arrow and break line of a stair, the outlines and crosses of shafts and openings, and
the outline of a room. Text (room tags in 3D, stair texts) and the room fill stay with the application,
which draws them over the drawing. What lies below the cut draws beyond (thin), what is cut draws
thick, what lies above up to the top draws dashed, and nothing is drawn as hidden. An element the cut
crosses draws none of its own parts above the cut (the wall over a door head, the head of a door
frame are not repeated as overhead lines). Besides its storey's elements a view draws the walls (with
their doors and windows) and roofs of the storeys below that rise past its level, classified against
its range like its own; a stair arriving from the storey below draws its treads as lines beyond the
cut with its walking line and arrow. Line weights scale with the view scale. A floor of the storey
that lies below the cut and inside the view depth is also filled lightly, in a pass of its own drawn
under the others (a thin slab across the cut plane, so that the cut yields its outline as a region;
it has no lines). A section or elevation uses a crease angle of 12 degrees, so that the hips of a
roof of 15 degrees are drawn. The drawing is built in three passes, the floor fills, the geometry
and the rooms, each kept while the objects it reads are the same objects:
the geometry reads the walls, doors, windows, wall openings, floors, roofs, ceilings, stairs, shafts,
vertical openings, every element type, the levels and storeys; the rooms read the rooms, the walls
and the wall types (which walls bound rooms). Renaming a room builds only the rooms again. A build that
fails gives an empty pass whose diagnostic the warnings panel lists while the view is open. A
drawing's primitives link back to their objects; a click in a plan view picks among the objects whose
drawing lies under the pointer, in the order of the picking list, and a selected element is outlined
by its own lines and fills, not by a fill it shares with other elements.

The application draws only the views a tab shows: a view builds when it opens and after a commit that
changes what it reads, on the shell's extraction workers, never on the interface thread. The rooms of
every storey and their solids are derived there too after a commit; the room tags and the property
grid's derived values (room areas and volumes, wall volumes) show what is derived already and wait
for the rest rather than derive it on the interface thread. In a plan view a click, a hover and a
drag take what the view's drawing has under the pointer, never an element of another storey above
it. When an undo removes the view being shown, the 3D view and its camera come back. Opening a
plan view sets a camera looking straight down, framed on the storey's elements, with rotation locked;
going back to the 3D view restores the 3D camera. Temporary hide, isolate and hide by kind work in a
plan view as in the 3D view: they are the tab's state, never saved or undone, and filter the drawing
through object overrides of its definition. Hide in view is the view's own list, a document edit;
Unhide all ends only the temporary state, and Show hidden in view empties the view's list.

#### Document variables and project parameters

`archbuilder.variable` (schema 1.0) is a named value of the whole document, owned by the project
([ADR 0009](../adr/0009-parameters-expressions-and-family-documents.md)). The record holds a display
name (unique among the variables, case folded), a formula identifier (ASCII letters, digits and `_`,
not a function, unit, `true` or `false`, unique among the variables and project parameters), a data
type (length, area, volume, angle, slope, number, integer, boolean, text, enumeration, material,
family type) and a stored value. A stored value is a record of which one field is set: a literal
number in SI base units (`number`), a truth value (`flag`), a text (`text`), or a formula (`formula`,
its canonical text with `.` as the decimal separator, with `unit`, the symbol of the unit its bare
numbers take, so a change of the project's display units never changes what it means). The parsed
formula, the names it reads and every result are derived and never stored; the record's canonical
encoding is that of `arc-doc` for these fields. A formula of a variable reads other variables only,
with the version 1 function set and limits of
[families.md](families.md#bounded-expression-language) (`archbuilder_model::expr`). Variables
evaluate in dependency order, ties broken by identifier; a formula that closes a cycle is refused
with the cycle named by display name. `archbuilder.variable.create`, `set`, `rename` and `delete`
are each one undo step and evaluate every formula of the document before they commit: a change that
leaves a formula failing (an unknown name, a dimension error, a deleted variable still read) is
refused with the parameter, the span and the reason. A new formula identifier is written into every
formula that reads the old one, token by token from the parsed spans, in the same step. Formulas typed
in a language with a decimal comma are stored with `.`. `archbuilder.variable.list` and
`archbuilder-cli inspect` (`variables`) list each variable with its formula and derived value.

`archbuilder.parameter` (schema 1.0) is a project parameter: a display name, a formula identifier
and a data type as for variables, a scope (`instance`, the default, or `type`), the categories it is
bound to (the type keys of physical elements: every element but grids and reference planes), a
group and an order (how the property grid shows it), an optional default (a stored value) and an
optional rule (minimum, maximum, allowed texts, required; `reject` refuses a change that breaks
it, otherwise it warns). Values live in the `parameters` field that every physical element and
every element type record gained as a minor schema version (optional, so files from before load
unchanged): a list of (parameter, stored value) kept in parameter identifier order, holding only
values set on that object; deleting a parameter clears its entries. In instance scope values are
set on the elements of the bound categories, in type scope on their element types. An element reads
its own value, else its type's, else the default; a type formula reads type parameters and
variables, an instance formula also the element's other parameters. Each scope evaluates in
dependency order with cycles refused by name; nothing evaluated is stored. Built-in values of the
element (a wall's thickness) are not readable by formulas yet.

`archbuilder.parameter.create` (categories given, or those of the selected elements), `update`
(scope, categories, group, order, default, rule), `rename`, `delete` (its values go with it) and
`set` (a value or formula on elements or types, or clearing their own value) are each one undo step
and, like the variable commands, evaluate every variable and parameter value of the document and
check the rules before they commit: a failing formula or broken reject rule refuses the change and
names up to 20 objects that fail; warnings come back in the result. A scope change keeps every
stored value: going to type scope, a type without a value takes that of its first instance (by
identifier) that has one, and the elements whose own value differs are reported (`diverging`);
going to instance scope, an instance without a value takes its type's; the values left behind stay
stored and apply again when the scope changes back.
`archbuilder.parameter.list` and `inspect` (`parameters`) report the definitions and each object's
value with its source (`own`, `type`, `default`, `unset`) and formula. The property grid shows the
parameters of the selected objects in their groups (the common group is Parameters): a value, or a
formula after `=` with a read-only row of what it gives; an edit goes through
`archbuilder.property.set` with the field `parameter:<identifier>` (text after `=` is a formula, an
empty text clears the own value); a type-scope value is read-only on an element. The Manage tab's
Parameters group adds a variable (name, data type, value or formula) or a project parameter bound
to the categories of the selection.

## Loaded families and components

`archbuilder.family` (schema 1.0) is a family loaded into the project: the identifier, version,
checksum, name, category, hosting, IFC assignment, source and license of a published definition, and
its canonical text ([families.md](families.md#canonical-text-and-packages)); the project owns it and
never refers to the library file. `archbuilder.family_type` is a named set of values (a keyed list
of parameter identifier and literal or formula) of one family, unique by name within the family and
the fifth kind of the type commands (`archbuilder.type.set` takes `values`; duplicate, delete,
assign and match work as for the other kinds). `archbuilder.component` is a freestanding instance on
a storey: a family type, a distance above the level, an insertion point, a rotation, a mirror flag
and the instance's own values. A component copies nothing from its type: evaluation reads the
definition, the type and the instance together, so its solids and plan symbols are derived and never
stored, and a change that would leave a component unable to evaluate is refused with the form,
parameter or reason named.

`archbuilder.family.load` copies definitions and types from a `.archbfam` package or another
document in one undo step; a type name the family has already is kept, replaced or renamed;
another checksum at a loaded identifier and version is a conflict (it may be loaded as a new family
that records the original as its source), another version is an update.
`archbuilder.family.update` moves a family to a newer version: values follow by parameter
identifier (a rename follows too), parameters that were removed or retyped need an entry in
`mapping`, and the update is refused with the instances that would fail. `load_preview` and
`update_preview` report without changing anything. `archbuilder.component.place` places an instance
(the Component button of the Architecture tab); the Manage tab's Load family button opens a file
dialog for `load`. A plan view draws a component's solids as cut parts and the symbolic geometry its
definition shows at the view's detail level; the viewport draws the solids shown in 3D. The
IFC export writes each family instance with the entity its family declares; a generic model or
specialty equipment that declares none is listed in the loss report.

## Site

Terrains, pads and property lines (`archbuilder.terrain`, `pad`, `property_line`) are owned by
the site. A terrain holds surveyed points, the depth of its base, a contour interval and a
material; its surface is the constrained Delaunay triangulation inside their convex hull. A pad
holds a boundary and an elevation and is laid into every terrain it covers (where pads overlap the
earlier one counts); cut and fill are exact integrals over the triangles. A pad can have working
space and banks around its boundary; when it is filled up again, only the boundary itself changes
the surface and the rest counts as backfill. A site region with a road width is a road: its
boundary holds the axis, and its height along the axis is the ground limited to its slope. A property line holds
its corners; it bounds an area when its end returns to its start. Plans of the lowest storey draw
contours, pad outlines and property lines; sections cut the terrain solid; IFC export writes the
graded terrains as the body of `IfcSite`.

## Phases

A `Phase` record (`archbuilder.phase`, owned by the project) holds a name, its place in the order
of work and the current flag. Every physical element carries two optional references,
`phase_created` and `phase_demolished`; an unset creation means the first phase, and an element
hosted by another never outlives its host. New elements take the current phase. A plan, section or
elevation view holds its phase (`phase`, default the last) and filter (`phase.filter`: all,
complete, existing, demolition, new) in its named view settings: existing work is drawn halftone,
demolished work dashed without fill, and neither merges with new work. Rooms are bounded by the
walls of the finished work. IFC export writes `Status` (`PEnum_ElementStatus`) for the last phase.

## Selection and modify commands

Selection is the tab's transient state, never an undo step. A click selects, Shift adds, Ctrl toggles
(removes an object already selected); a window dragged left to right takes the objects that lie
fully inside, a crossing dragged right to left those it touches, with the same modifiers; Escape
clears. A band that takes a wall also takes the doors and windows in it. The property grid shows the
fields the selected objects share and "(mixed)" where their values differ; one edit applies to all
of them as one undo step.

### Editing tools

`archbuilder-commands/src/edit.rs` adds editing commands to move, copy, rotate and mirror. Each is
one transaction and one undo step, starts from the Modify menu, the Modify tab, the context menu where
it applies, or a typed name, and runs in the modify tool (pick first or pick later, Enter and
Escape as for move). Commands that pick take points: a point picks the nearest wall face, wall
center line or floor edge, or the wall whose body is nearest, within about ten pixels.

- **Align** (`archbuilder.modify.align`, `AL`): pick a reference line, then lines of other walls or
  floors; each element turns about the picked point by the smallest angle that makes its line
  parallel, then moves across onto the reference. The reference stays for the next pick until
  Escape. Walls keep their joins and their doors and windows follow, as a move does. There are no
  grid lines yet.
- **Offset** (`archbuilder.modify.offset`, `OF`): the selected walls and floors are copied (the
  default) or, with the Move option, moved across by a typed distance or by the distance of a picked point, toward
  the side of the point. Selected walls joined end to end offset as a chain whose corners meet
  again; a floor's boundary grows when the point is outside it and shrinks inside (its edges become
  free edges). A dashed outline shows the result while the side is chosen; the tool repeats until
  Escape, keeping the Copy or Move choice and offering the last distance (Enter takes it); after
  a copy the next offset starts from the copies.
- **Trim and extend**: to corner (`archbuilder.modify.trim`, `TR`: two walls meet at the corner of
  their baselines; repeats until Escape), to a boundary one wall at a time (`trim_to`, `TB`, the boundary stays until
  Escape) or several at once (`trim_many`, `TM`, Enter ends the picks). The picked part of each
  wall stays. Doors and windows keep their place in plan; one the wall no longer reaches refuses
  the command, naming it. Rooms follow, being derived.
- **Split** (`archbuilder.wall.split`, `SL`): at a picked point (snaps apply) or at a typed distance
  from the end nearest a second pick, with an optional gap. The wall keeps its identifier as the
  first piece; the second is a new wall with the same values. Doors and windows go to the piece
  that holds them and keep their identifiers; one across the cut (with the side clearance the fit
  rule asks for) refuses the split. A floor edge that followed the wall follows the piece it lies
  along; one across the cut gets a vertex there (two with a gap, the edge across the gap following
  no wall), so the floor keeps its outline and no edge runs past its wall. A merge joins such
  edges again. The outer ends keep their join styles. **Merge** (`archbuilder.wall.merge`, `MG`): two walls that are collinear,
  touch end to end and have the same type, thickness, height, base, top and location line become
  the first; the second's doors and windows (and floor edges that followed it) move to it.
- **Arrays** (`archbuilder.modify.array`, `AR`; `array_radial`, `RA`): independent copies of the
  selection, no group. Linear: a count, a base point and the second item, or with Last the last
  item. Radial: a count, a center and the angle covered (a full turn spaces the items evenly). A
  door or window alone arrays along its wall: the step is projected onto the wall, and a step
  across the wall is refused with a message.

### Pin

`archbuilder.element.pin` (`PN`) and `unpin` (`UP`) set the optional `pinned` field that every
element kind carries (schema versions above; older files load unpinned and need no upgrade). A command that would move, reshape or delete a
pinned element is refused with `ab.model.pinned`, which names it and points to Unpin: the rule is
checked on every transaction against the state before it (`validate::pin_refusal`), so it covers
the modify and editing commands, Delete, dragging and handles, and property edits. A pinned element
may still be renamed, selected, copied and retyped by editing its type; a room keeps its number and
finishes editable. A pinned element shows a small pin mark in plan; the property grid shows the flag,
and the context menu offers Pin or Unpin.

### Warnings register

`validate::register` lists the model's warnings over the whole document with the rules the commands
already apply: stairs (no layout, stride, overlap, uncut opening), rooms (not enclosed, redundant,
duplicate number), walls on top of each other and open corners, floor edges whose wall no longer
bounds them, doors and windows that open into another wall, and instances whose copies of their
type's values differ. Each entry has a kind, a severity and the elements involved. It is derived:
the Warnings panel recomputes it whenever the document changes, so a fixed problem disappears; the
panel filters by kind, shows the count in its heading (the shown and the total count while
filtered), and a double click selects the elements and frames them.

A session that keeps the register between revisions (`archbuilder_model::health::Register`) reads the
revision in which each condition first appeared: an entry that still holds keeps its revision, a new
one takes the revision of the observation, and a condition that no longer holds leaves the register
and is counted (`cleared`). The register identifies a condition by its code and the elements
involved, so a renamed element or an overlapping pair reported in the other order is the same
condition. It remembers the first revision of a condition that stopped holding (up to 1024 of the
oldest forgotten), so undoing a fix lists the warning with the revision it had before the fix rather
than the revision of the undo, and no condition shows a revision above the one it is observed on.
Reading those revisions into the panel is open. A warning never refuses an
unrelated command: a command is refused for a door or window that opens into a wall only when it
placed or changed that door or window, or drew that wall. Reshaping an existing wall (a modify
command, a handle, a property) warns instead: the history names the door, and it stays listed here. A refused pick of the modify tools is said in the command line right after
the picked point.

### Integrity audit

`archbuilder_model::health::audit` reads a document without changing it (AB-DATUM-033):
`archbuilder.model.audit` reports every reference, and the owner of every object, that names an
object the document does not hold (`ab.health.reference_dangling`), and every object written with a
type or a schema version this application does not know (`ab.health.type_unknown`,
`ab.health.schema_unknown`, `ab.health.schema_ahead`) — a file from a newer application keeps those
records unread rather than losing them. Findings are grouped by kind (`reference`, `schema`) with a
count each. A finding whose reference sits in an optional field of the object carries the repair that
clears it; a reference the schema requires, a reference inside a record or a list, and the owner of an
object are reported without one.

`archbuilder.model.audit.repair` applies those repairs as one transaction: it reports the fields it
cleared and the findings that remain, and the file on disk is untouched until the document is saved. A
repair that would leave an object invalid is refused by the model's own rules and changes nothing. A
document that holds a dangling reference commits nothing — every commit checks the references — so
the repair is the way out of one rather than an edit; undoing a repair would restore that state and
is refused. The journal of a document is not audited yet: a command context holds no journal handle.

### Direct manipulation

With no tool running, the pointer edits the selection directly (`apps/archbuilder/src/direct.rs`);
each gesture ends in one command and so one undo step, and Escape during a gesture changes nothing.
A press on a door or window, a wall or a selected floor claims the gesture; a press elsewhere (or with
Shift) still starts the selection band. A drag shorter than 4 pixels is a click.

- **Move.** Dragging a selected object moves the whole selection; dragging an unselected one selects
  it first. Snapping and tracking are those of the move tool (end points, wall bodies, directions
  from the press point, a 10 mm grid); the dragged walls' own ends do not attract. A preview shows
  the walls as they would stand, neighbors that keep their join included. Releasing with Ctrl held
  copies (`archbuilder.modify.copy`) instead of moving (`archbuilder.modify.move`). A door or window
  dragged alone slides along its wall, in whole centimeters, and stops at the clear span and the
  neighboring openings instead of being refused.
- **Handles** of a single selected wall: both baseline ends (`archbuilder.wall.move_end`) and, in
  views not from above, the top (`archbuilder.property.set` of `height`, which disconnects the top
  from its level; steps of 50 mm; the wall shows as a ghost box at the new height with its height
  as a label). The end keeps the other end and the openings' distance from it, and changes this
  wall only: the walls whose ends met it stay and the corner opens, unless the corner is taken
  along (`take_corner`), and a stem whose end stands on the wall follows along its own line as far
  as the wall still reaches (see "Walls that meet" below). The move is refused, naming the opening
  or the wall, when an opening would be cut or the wall would run into the wall that continued its
  line. The label while dragging shows the length and the angle measured from the end that stays. A selection with walls or floors has a rotation
  handle about the center of its bounds, in steps of 15 degrees (free with Shift)
  (`archbuilder.modify.rotate`). A selected door or window has two flip handles that flip its hand
  and its facing on a click.
- **Handles** of a single selected ramp: a square at the foot (`archbuilder.ramp.move_end`, the
  end of the first run stays, so the run turns and changes length), a square at the end of the
  first sloped run (the foot and the landing in front of the slope stay) and a diamond at the
  middle of the left edge of that run, in steps of 50 mm (`archbuilder.property.set` of `width`; a
  ramp by sketch has none). A single selected railing by path has a square at each point of its
  path (`archbuilder.railing.move_point`, the height stays; a point dropped on its neighbor makes
  nothing); a railing on a stair, ramp or floor follows its host and has none. A selected ramp or
  railing by path is dragged and turned like a stair.
- **Alt** held during a drag turns snapping off (the pointer's own point, whole millimeters of
  height, free rotation). Escape ends a drag and leaves the keyboard focus in the viewport.
- **Temporary dimensions.** A single selected wall shows the distance between its center line and
  the center lines of the nearest parallel walls on either side. A single selected door or window
  shows the gaps between its edges and the ends of the wall's clear span. A wall's value is written
  a quarter of the way from the other wall, clear of a room's tag. A click on a value opens an input
  with the value selected (in the project's unit, or with a unit typed; Escape closes it; an entry that is not a
  length is reported and the input stays open); Enter moves the object
  (`archbuilder.modify.move`) so that the dimension has the typed value.
- While a wall is drawn, a label at the cursor shows the live length and angle.
- Handles and dimensions are overlays, hit-tested within 7 pixels and highlighted on hover; over a
  handle the mouse pointer changes.

### Everyday habits of the viewport

These are interface behavior in `apps/archbuilder` (`interaction/habits.rs`, `menu.rs`, `shortcuts.rs`,
`selection.rs`, `visibility.rs`); everything that changes the document is still a command and one undo step.

- **Tab** with the pointer over a view from above and no command running steps the hover to the next
  candidate under the pointer (the list of the picker: doors and windows, walls, rooms, floors, levels)
  and back to the first after the last; a click then selects the candidate the hover shows. A move of
  more than 4 pixels starts again at the top. A second click within 0.4 s of a click picks the same
  object (it is the second click of a double click); a repeated click after that still steps down.
- **Secondary click** opens a context menu; nothing happens silently on the secondary button any more.
  While a command runs the entries are Enter (the old secondary-click action, now the first entry),
  Cancel and, when an answer can be taken back, Undo last point. Idle with nothing selected: Repeat last
  command, Paste (when the clipboard holds something), Select all, Zoom extents, Unhide all. With a
  selection: Delete, Move, Copy, Rotate, Mirror; Copy to clipboard; Hide, Isolate, Hide this kind,
  Isolate this kind, Unhide all; Select all of this kind and, when the selection holds several kinds,
  one Keep only entry per kind (the selection filter); Properties. A secondary click on an unselected
  object selects it first.
- **Double click** (primary, view from above, no command running): on a wall it selects the walls joined
  to it end to end; on a floor it starts the add-hole flow for that floor (there is no sketch edit mode
  yet); on a room it opens an inline rename of the room (Enter renames, Escape cancels).
- **Clipboard.** Ctrl+C copies the selected elements of every kind `archbuilder.modify.copy`
  copies (walls with their doors and windows, curtain walls with their grid edits, panel overrides
  and type, floors with their edges and openings, rooms, stairs and ramps with their hosted
  railings, railings by path, roofs, roofs by extrusion, ceilings, shafts, grids and reference
  planes) as content, a snapshot of their field values (`archbuilder.clipboard` content, JSON),
  with the lower left corner of their plan extent as the base point, and puts a short text on
  the system clipboard (the platform reports the paste shortcut only while that clipboard holds
  something). A wall's level-constrained top is stored as its effective height. Ctrl+X copies and
  deletes in one undo step. Ctrl+V asks for an insertion point with the base at the pointer and a
  ghost of the copy; Enter or Space pastes in place (`archbuilder.clipboard.paste` with `content`,
  a copy translated by the displacement from the base to the point) into the storey the selection is
  in, else the lowest. `archbuilder.clipboard.paste_to_storey` pastes into the selected storey at
  the same plan position. Grids and reference planes go to the building of that storey, a grid with
  the label after its original's; a type, level or host the document does not have is dropped (the
  default type, the storey's own levels). The clipboard is one for the whole application and its
  content does not depend on the originals, so a paste works after they are deleted and in another
  open document (another tab). Each paste is one undo step and the joins re-derive. A
  paste in place over identical walls says once that the pasted objects lie on top of their
  originals instead of listing each collision. Copying with nothing selected, or pasting before
  anything was copied, says so.
- **Undo inside a command.** Ctrl+Z, the Undo button and the menu entry Undo last point step back one
  answer inside a running command. In a wall chain they take back the last wall (its transaction is
  undone) and go on from that wall's start; a floor sketch drops its last point. At the first prompt
  they cancel the command; they undo the document only when no command runs.
- **Enter and Space.** Space does what Enter does while a command runs, and repeats the last command
  otherwise; the menu entry Repeat last command does the same.
- **Typed shortcuts.** Letters typed while the viewport has the focus or the pointer is over it go to
  the command line, where the text shows as it accumulates. With no command running, a complete
  shortcut starts its command at once, unless a longer command name begins with it (`wa` waits
  because `wall` is a name; `mv` starts at once). An empty Enter that is the very next input after a shortcut
  started a command confirms the shortcut and is dropped, so it does not end that command; after a
  command that finishes at once (`PN`, `ZE`) it is dropped too instead of repeating the last
  command (a later Enter repeats). It is taken as usual when anything came between (a click, a key,
  a change of view), when the command has moved past its first prompt, and when Enter
  answers that prompt (a default, a selection to take, paste in place). The names are read from the registered commands
  (identifier parts, aliases, labels in both languages), so a new command, such as `save`, never
  has a shortcut fire early. Anything else waits for Enter or Space: Enter
  starts the shortcut the text is, else the command name or alias it names (`wall`, `m`, `duvar`,
  `snap`). The same resolution applies to text typed in the command line itself. Escape on an empty
  command line returns the keyboard to the viewport. The setting
  `archbuilder.shortcuts` holds overrides as `XX=command` pairs separated by `;` (an empty command
  removes a default); the settings panel edits it, and File > Export > Shortcuts and File > Import >
  Shortcuts write and read the effective table as a small JSON file
  (`archbuilder.shortcuts.export`, `archbuilder.shortcuts.import`; typed `exportkeys <file>`,
  `importkeys <file>`; a relative name is taken in the document's folder, else Documents, else the
  home folder, for both).

  | Keys | Command | Keys | Command |
  |---|---|---|---|
  | WA | wall | HD | hide the selection |
  | DR | door | IS | isolate the selection |
  | WN | window | HK | hide this kind |
  | FL | floor | IK | isolate this kind |
  | RM | room | RV | unhide all |
  | MV | move | SA | select all |
  | CP | copy | SK | select all of this kind |
  | RT | rotate | SP | previous selection |
  | MR | mirror | CB | copy to the clipboard |
  | DL | delete | PS | paste |
  | RR | repeat last command | PT | paste to storey |
  | ZE | zoom extents | SN | switch snapping |
  | UD | undo | CU | cut |

  Typed in the command line: `selectid <id> ...` selects objects by identifier, and `selectall`,
  `paste`, `pastestorey`, `hide`, `isolate`, `unhide` do what their shortcuts do. `plan` opens the
  plan view of the active storey (the open view's storey, else the selection's, else the lowest) and
  `3d` (`3b`) returns to the 3D view; the View tab's Plan and 3D buttons submit these words.
- **Selection.** Select all, select all of this kind (the kinds in the selection: wall, door, window,
  floor, room), keep one kind of the selection, previous selection (restores the selection before the
  last change; an empty selection never replaces it) and select by identifier. They skip hidden objects.
- **Temporary hide and isolate** are state of one tab's view, not of the document: they are not saved
  and not undone, and end with Unhide all or when the tab closes. Hiding or isolating a wall takes its
  doors and windows with it; a kind can be hidden or isolated as a whole. A framed banner at the top of
  the viewport says what is hidden or isolated. Hidden objects are not drawn, hovered, picked or
  selected, in plan and in 3D, and a hidden room draws no tag.
- **Snaps** add the midpoint of a wall's baseline, the center of a room (the centroid of its
  footprint) and the foot of the perpendicular from the segment's start to a baseline, each exact, with
  the markers of the viewport; an end point still wins, then the nearest of these three. The status bar
  toggle Snap (F3; the setting `archbuilder.snap.enabled`) switches them, the guide lines and the
  nearest point off, leaving the 15 degree directions and the grid. The setting
  `archbuilder.snap.grid_mm` (1 to 1000, default 10) is the step of the fine grid.

Not done: a band never selects rooms (a room has no scene geometry; a click, Tab and Select all of
this kind do, also while isolated); Tab does not step the snap candidates of a point prompt; there is no sketch edit mode for a
floor; a copied selection is not written to the system clipboard as data.

A length parameter or length field (`archbuilder.property.set`, wall, floor, stair and the other
creating commands) reads a bare number as meters on every surface: a JSON number, and the text a
command line delivers (`value=0.3`, `value="0.35"`). A text with a unit (`"400 mm"`) says its own.
Text that is no length is refused as before.

Over objects whose numbers differ, a relative entry in the property grid sends `change` in place of
`value` to `archbuilder.property.set`: the amount is added to what each object holds, in one step
(annotations take it one call per note).

`archbuilder.modify.move`, `copy`, `rotate` and `mirror` (rotate's `angle`: a JSON number is radians, a text with a unit such as `"90 deg"` says its own, a bare text number is degrees; typed `m`, `co`, `ro`, `mi`, or the
Turkish `taşı`, `kopyala`, `döndür`, `aynala`) work on the selection, or ask for objects first and
take the selection on Enter. Each run is one transaction. Walls move by their baselines and their
joins re-derive. A wall outside the selection whose end met a moved wall (at its end or on its
baseline) stretches or shrinks along its own line to the moved wall's new line in the same
transaction, and the moved wall's own end goes to the same corner point, and its doors and windows keep their place; a moved wall whose end stood on another
wall slides along it. A corner that cannot be kept (parallel lines, a corner more than 100 lengths
away, a pinned or curved wall) is left open and named in the command line; `leave_neighbors`
leaves every neighbor as it is.

**Walls that meet.** End drags, whole moves and typed lengths of walls are planned by one
function, `archbuilder_commands::meet::plan`, of a snapshot, the held elements, the gesture and
the attachment toggle. It returns the new geometry of every wall that changes, the corners that
open or close and the doors and windows whose place is rewritten, or the reason why the result is
impossible (a pinned wall, a wall left without a length, a wall run into the wall that continued
its line, a door that would be cut, an arc past its sweep, another rule of the model). The plan
writes its result to a transaction that is thrown away and runs the rules and the commit stages a
command runs, so the preview on the canvas and the command agree; a test compares a thousand
random gestures. The rules per neighbor are the table of section 3.1 of
[editing behavior](../product/editing-behavior.md):

- A wall that is not held never turns; it only gets longer or shorter along its own line, to keep
  a corner that existed before. A pinned or a curved wall that is not held never changes: its
  corner opens and the plan says why. Ends with a disallowed join, walls of other storeys and
  walls created or demolished in other phases are never neighbors.
- An end drag (`archbuilder.wall.move_end`) changes the held wall; with `take_corner` the walls
  that met the end shift parallel to themselves to the new corner and their far corners, their
  riders and the wall their far end rests on are kept by length, one level deep. `with` names the
  other held walls, whose ends at the same corner go to the same point (the corner handle of two
  selected walls). The end of a
  curved wall slides along its circle: center, radius and the other end stay, and the sweep stays
  between 1 degree and the sweep of the largest stored bulge (a little over 337 degrees).
- A whole move (`archbuilder.modify.move`, `rotate`, `mirror`) lets the neighbors follow by length
  and the held end slide along a wall it rests on, as far as that wall reaches. Where several
  walls meet the held end, the end goes to the corner farthest out along the held wall and the
  others stand on its body, whatever order the walls were made in. A wall that the corners it
  keeps would turn end for end makes the result impossible. A translation of one straight wall that has a
  neighbor is locked to the normal of the wall, and the result reports the displacement really
  made (`locked`); a wall embedded along another slides freely. Several held elements move freely.
- A typed length (`archbuilder.wall.set_length`) is an end drag along the line, or along the
  circle of a curved wall. The end that stays is given, else it is the joined end when only one is
  joined, else the end farther from the click that selected the wall, else the start
  (`meet::fixed_end`).
- `archbuilder.wall.set_arc` also takes a `radius` (both ends stay; the walls standing on the arc
  follow along their own lines or their corner opens and is named; a door keeps its place, the
  nearest point of the new arc; a radius so large that the wall would be stored straight is
  refused), or an `angle` or arc `length` (the center, the radius and one end stay). The
  properties of a curved wall show these three as rows that can be typed.
- A wall that does not move is not rewritten: a foot that would move less than a nanometer
  stays to the last digit. A pinned door or window whose wall's start moves has its distance
  rewritten and stands where it stood, which the pin allows.
- A corner counts as opened when an end meets none of the walls it met, and as closed when an
  end meets a wall and met none of those it meets now; an end that leaves one wall for another
  opens the one corner and closes the other, and a corner is named once, by its held wall.
- Both ends of a held wall are settled, and an end on a carrier has slid, before any neighbor
  follows: a neighbor whose line would meet the held wall only past its end keeps its end, and
  its corner opens. A wall that follows is tested for being turned end for end only when both
  its ends have followed; then it stays as it was and its corners open, and the plan is made
  again without it as a follower, so that no held wall is stretched or shortened to a corner
  with a wall that did not come (repeated while a round names a wall that is new). Where two carriers
  cross at a held end, the end takes the one it slides least along. None of this depends on the
  order in which the walls were made (tests plan every order of four walls).
- With other held walls (`with`), a curved one says where the corner goes: the point of its
  circle nearest to the pointer; two curved ones cannot share it (`ab.cmd.corner_apart`). Two
  held walls never come to lie on each other. An end dragged to where it is changes nothing.
- The rules of the doors and windows also look at where a touched wall was before the change
  (`validate::check_from`): a wall that leaves a corner, or is deleted, changes the ends of the
  walls it met. The open corners of a change are searched among the pairs with a touched wall
  (`join::open_corners_with`), not among every pair of the storey.
- A plan costs what the walls near the change cost, not what the storey costs. The rules of doors
  and windows look only at those of the changed walls and of the walls whose box in plan comes
  within the widest opening and a meter of one; a wall asked for its joined footprint in a new
  snapshot is joined with the walls at its ends and at their far ends only, which gives the
  footprint of the pass over the storey (a test compares the two for every wall), and after 48
  such walls the storey is joined in one pass. On a storey of 1984 walls and 284 doors a plan
  takes 4 to 8 ms and the end drag as a command 10 ms in a release build (`the_cost_of_a_plan_on_a_storey_of_2000_walls_and_280_doors`).
- `meet::split_plan` tells, before a split is made, the two lengths or that the cut lies in a
  door, window or opening or too close to an end. Doors and windows follow their host wall; one
that would now open into another wall is allowed with a warning. `inspect --check` and the
validator warn of an open corner (two wall ends within 0.5 m, not joined) and of a floor edge that
runs past the wall it follows. A copy makes new walls (with their doors and windows), floors and inserts
with new identifiers and the next free names, and selects them; copy repeats from one base point
until Enter. A reflection stores a mirrored wall with its baseline reversed, so its exterior face
stays exterior, and swaps the hand of its doors and windows. A floor keeps an edge associated with a
wall only when that wall moves or is copied with it; every other edge is dissociated and stays
where the motion puts it (the result and a notice say how many). A door or window moved alone slides
along its wall by the displacement projected onto the baseline and is refused outside the clear span
or on another opening; rotating or mirroring one alone is refused. A roof by extrusion moves with
its plane (a reflection turns the extrusion to the other side of it); a copied stair or ramp takes
its hosted railings. Storeys and levels are skipped.

Walls and floors in this slice: a floor by interior faces sits between the walls; a floor by exterior
faces overlaps the wall bottoms by the slab thickness. Wall volumes are not reduced and the floor
volume is the full prism. A wall whose base is on the storey's level is not cut by the floor, and
join cleanup between floors and walls is not done yet. Known limits: no arcs, layers, slope or shape
editing; consecutive walls that are parallel but not collinear do not make a boundary; a dead-end
wall inside a room is skipped when picking a loop by click. Collinear neighbors (a wall split in
two) make one straight edge, each part following its wall; their vertex stays at its authored
position along the line. `archbuilder.wall.flip` keeps every floor edge where it is: the following
associations swap face and offset in the same transaction. A refused finish keeps the sketch or the
picks in the tool. Escape steps out one level at a time: the first cancels only the segment that
follows the pointer and keeps the placed points (`undo` still removes the last), the second discards
the sketch or the picks and asks again, the third ends the tool.

IFC mapping as implemented: a floor maps to `IfcSlab` with `PredefinedType` `FLOOR`, contained in the
`IfcBuildingStorey` of its storey. Its body is an extruded area solid of the boundary cut back to the
cores of the walls it meets (the holes as inner curves, arcs as chords within 2 mm) hanging from the
top: the profile lies at the storey's level plus `top_offset` and the extrusion runs down by the
thickness; a slab cut into several parts is a faceted B-rep. The slab takes its type (below) and a layer set usage of its type's layers from the top down.
`Qto_SlabBaseQuantities` holds `Width` (the thickness),
`GrossArea` and `GrossVolume` (the outer loop alone), `NetArea` and `NetVolume` (holes taken out,
the rule of `inspect`), all of the authored boundary, not of the cut body.

Mesh export: `archbuilder.file.export_mesh` (Exchange tab, Mesh group, and File > Export) writes the
elements as STEP (AP214, planar faces), OpenUSD text, OBJ with an MTL library beside it, binary STL or glTF 2.0 (`.gltf` with the buffer
embedded, or `.glb`), through the writers of `arc-io-mesh`; `archbuilder-cli export-mesh <file.archb>
<out> [--format F] [--unit m|cm|mm|ft|in] [--element ID]... [--merge] [--no-materials]` does the same
headless and prints the loss report. The format is the `format` parameter or else the file
extension; without a path the application asks in a save dialog whose extension picks the format.
Every body the viewport draws is written (walls by layer, curtain walls by panel and mullion, doors
and windows by part, floors, floor edges, both kinds of roof with their eave cut, fascias and
gutters, dormers, ceilings, stairs, ramps, railings and elevator cars, family components with
their shared nested children), each solid derived from the records as the viewport derives it, and
the stored mesh of each foreign element. Family instances hosted by walls are not derived for a mesh
yet: the loss report counts them (`ab.io.mesh.hosted_family_not_exported`). An element is one object (OBJ), one node (glTF) or part of the
single solid (STL); its name is `<name> [<identifier>]`, with `#` and `\` written as `_`, and a
glTF node also carries `{"archbuilder": {"id", "kind", "name"}}` as `extras`. A glTF file has a
root node, named after the project, that turns the model's Z axis up into glTF's Y axis up; the
positions stay the model's own. Options: `selection` (only the selected elements) or `elements` (a
list), `hidden` (elements to leave out: the application passes what its view hides or isolates away,
since that state is not in the document), `merge` (one object for the model, split by material),
`materials` (on by default) and `unit` (meters by default; centimeters, millimeters, feet and inches
for OBJ and STL, which record no unit; glTF is always in meters and refuses another). Materials are
named by role (`wall.core`, `wall.finish`, `door.leaf`, `window.glass`, `roof`, ...) with the
viewport's colors, glass being translucent; the MTL colors are sRGB-encoded and the glTF base
colors linear. Coordinates are single precision in STL and glTF, so a model far from the origin
loses precision there; recenter the project (`archbuilder.coordinates.recenter`) first. The loss report
lists what a mesh cannot carry: parameters, types, layers and quantities (one item with the element
count), hosting, joins, attachments and room relations, objects without a body (rooms, grids,
reference and work planes, selection sets, by kind), curved surfaces written as triangles, the
missing unit of OBJ and STL, and any element whose solid could not be derived (named). The command
changes nothing in the document and is not undoable.

Export: `archbuilder-io` writes the first building of the document with `arc-io-ifc`; `export_ifc`
takes a snapshot and the caller's file name and time stamp (no clock in the crate) and returns the
bytes, the number of walls, floors, doors and windows, and a loss report (`archbuilder-cli
export-ifc <file.archb> <out.ifc> [--timestamp ISO8601]` prints it). Objects that cannot be read, a
body that cannot be made, a left-out quantity and the casement window operation are report items;
other buildings are reported as not exported. The command `archbuilder.file.export_ifc path=<file>`
is File > Export > IFC. Started without a path (the menu entry, or the typed command), it opens a
save dialog for IFC files that starts with the document's name, then runs with the chosen file. A
relative path resolves against the folder of the saved document, else the documents or home folder.
When no file dialog opens or the user cancels, the history says that no file was chosen and the
typed form with a path still works.

Self-validation (AB-IO-019): after writing, `export_ifc` reads the bytes back with the reader of
`arc-io-ifc` and checks that the file reads, that the project, site, building, storeys, elements and
element types are each in the file under their `GlobalId`, that no two rooted entities share a
`GlobalId`, and that the file holds as many products and openings as elements were written. Each
problem is a loss item with the outcome `failed` (`ab.io.ifc.validation_unreadable`,
`validation_missing`, `validation_duplicate_id`, `validation_count`) and `Export::valid` is false;
When the build has the schema tables of the file's schema (`SchemaTables`; the IFC4X3 tables are in
`arc-core`, the IFC4 ones are not, so an IFC4 export is not checked this way), the conformance check of
`arc-io-ifc` (levels 1 to 3) also runs and each failed rule is an item `ab.io.ifc.validation_conformance`;
`Export::conformance` names the schema it ran against and is `None` when it did not run, which is not a pass.
`archbuilder.file.export_ifc` and `export-ifc` return it as `valid`. The file is still written, so
`valid: false` is what marks it incomplete; it is not renamed or removed. Property sets, geometry
and relationships are not re-checked yet.

#### The element types of the first slice

Wall, floor, door and window types are records the project owns (`archbuilder.wall_type`,
`archbuilder.floor_type`, `archbuilder.door_type`, `archbuilder.window_type`, schema 1.0), addressed by
identifier and edited only through commands. Names are unique per kind, compared as all names are.
Each wall, floor, door and window refers to one type of its kind. The values the type decides are
also stored on the instance (a wall's thickness and core offsets, a floor's thickness, an insert's
size, frame and operation) so that its geometry reads from the instance alone; only the commands
that assign or change a type write them, and every commit refuses an instance whose copies differ
from its type (`ab.model.type_mismatch`). Editing them on the instance is refused
(`ab.cmd.field_from_type`); height, offsets, location line, joins, hand, facing and sill stay the
instance's own.

| Type | Fields | Rules |
|---|---|---|
| Wall type | `name`; `layers` from the exterior face to the interior face, each a record of `function` (`structure`, `substrate`, `thermal` for insulation and air gaps, `membrane`, `finish`), `material` (text) and `thickness`; `core_start`, `core_end` (the index range of the core layers); `exposure` (`exterior` or `interior`), `load_bearing`, `room_bounding`; `wrap_ends`, `wrap_inserts` (`none`, `exterior`, `interior` or `both`: the wrapping of finish layers at free ends and at the openings of doors and windows; schema 1.1, absent in older files, read as `none`) | 1 to 32 layers; every layer thicker than 0 and at most 5 m except a membrane, which has no thickness; at least one core layer inside the list; a total of 1 mm to 5 m. Each broken rule is refused with a message that names the layer and what to change |
| Floor type | `name`, `layers` from the top down, `core_start`, `core_end` | As a wall type |
| Roof type | The fields of a floor type, then the optional `rafter_cut` (`plumb`, `square`, `two_cut_plumb` or `two_cut_square`) and `fascia_depth` (schema 1.1; absent in older files and in types that never set them: a plumb cut) | As a wall type; `fascia_depth` 10 mm to 2 m, used by the two-cut forms; see the eave cut below |
| Door type, window type | `name`, `width`, `height`, `frame_width`, `frame_depth`, `operation`, `sill` (the default sill height of new instances) | The ranges of an insert; the frame leaves an opening; the operation suits the kind |

A new project starts with three wall types (a generic 200 mm type, an exterior masonry cavity type
and a 100 mm interior partition), two floor types (generic 200 mm, a concrete slab with screed and
finish), three door types (single 900 × 2100 mm, double 1500 × 2100 mm, sliding 1800 × 2100 mm) and three
window types (1200 × 1500 mm on a 900 mm sill, 600 × 600 mm on a 1500 mm sill, sliding 1800 × 1200 mm
on a 900 mm sill). Their names and material names are
formatted in the interface language from the commands' message catalog when the project is made
and are user data afterwards.

Commands, one transaction and one undo step each: `archbuilder.type.set` changes a type's name,
layers, core, flags, size, operation, default sill or, for a roof type, `rafter_cut` and `fascia_depth`, and in the same transaction writes the new
copies on every instance, so walls rethicken around their location lines, joins re-derive, floors
that follow wall faces move, openings are checked against the new walls (a change that would break
one is refused, naming it) and rooms re-derive; `archbuilder.type.duplicate` copies a type under the
next free `<name> (n)`; `archbuilder.type.delete` refuses the last type of a kind and a type in use
without a `replacement`, which its instances get first; `archbuilder.type.assign` retypes the given
or selected objects of the type's kind (a door or window also takes the type's sill);
`archbuilder.type.match` gives them the type of a `source` object; `archbuilder.type.upgrade` gives
a document without types the default set, takes the type's values again for instances whose
copies differ from their type (a file edited by hand), and gives every instance without a type a
matching one. `archbuilder.wall.create`, `archbuilder.floor.create`
and the insert place commands take a `type` (name or identifier); without one they take the
document's generic type of the kind. A `thickness`, `width` or `height` other than the type's gives
the new object a type of that size: an existing one that matches, else a new `Generic <mm>`, `Door
<w> × <h>` or `Window <w> × <h>` type. Pasted copies keep their type when it exists in the document
and matches, else get a matching one in the same way. `archbuilder.property.set` of `type` takes a
name, an identifier or the number of the type in the list of its kind.

The `.archb` addition is backward compatible: the new type records and the appended instance fields
(wall 1.2, floor 1.1, door and window 1.1) are optional, so files from before types load unchanged.
When the application opens a file whose instances lack a type or disagree with it, it runs
`archbuilder.type.upgrade` once as the document's starting content, no undo step: the default set,
then one type per distinct wall or floor thickness (one structure layer) and per distinct door or
window size not matched by an existing type; saving writes them. The history says how many objects got types and, separately, how many took their type's values
again.
The headless CLI reads such a file without changing it; its instances then have no type.

In the application the command tabs' type selector lists the types of the running wall, floor, door or
window tool and sets the type it places next (the prompt in progress takes it at once), and without
a tool lists the types of the selection's kind and retypes all selected objects of that kind. The
property grid shows the type as a choice after the name and the values the type decides read-only;
the outliner shows the type's name after the object's. The Types panel shows the type of the
selected object (or a kind and type chosen in it) with its name, flags, a table of its layers
(function, material, thickness in millimeters, core marks; add, remove, move up and down), the total
thickness and a section strip drawn to scale with the core boundary in red; or a door's or window's
size, frame, operation and sill. Edits are checked as they are typed and applied in one step;
duplicate, rename and delete (with the replacement type for a type in use) are buttons. Create
similar (`createsimilar`, typed `CS`, the context menu) starts the tool of the selected object with
its type; match type (`matchtype`, `MT`, the context menu) takes the selected object as the source,
else asks for one, and gives each object clicked next its type until Escape; edit type
(`edittype`, the context menu) brings the Types panel to the front; select all of this type
(`selecttype`, the context menu) selects every shown object whose type is the type of a selected
one. After Duplicate the panel shows the copy. In a view from above each wall
shows the boundaries between its type's layers at the plan cut (1 m above its base) as thin
dashed lines and the core boundaries solid, interrupted at the openings the cut passes.

IFC mapping: every type is written (`IfcWallType`, `IfcSlabType` `FLOOR`, `IfcDoorType` `DOOR`,
`IfcWindowType` `WINDOW`, `IfcRoofType`, `IfcCoveringType` `CEILING`) and assigned to its occurrences with `IfcRelDefinesByType`. A wall type is
`PARTITIONING` when it is interior and not load-bearing, else `STANDARD`. Wall and floor types carry
an `IfcMaterialLayerSet` of their layers (the material, the thickness, the category `LoadBearing`,
`Insulation` or `Finish` by function, ventilation unknown); each wall gets an
`IfcMaterialLayerSetUsage` along its placement's y axis, negative sense, starting at its exterior
face, and each floor one along z, negative sense, from its top. A door type's operation is
`DOUBLE_DOOR_SINGLE_SWING`, or the user-defined `SINGLE_SWING` or `SLIDING` (the hand is the
occurrence's); a window type is `SINGLE_PANEL` or `DOUBLE_PANEL_VERTICAL`.

### Types and families

| Type | Key properties | Relationships |
|---|---|---|
| `WallType`, `FloorType`, `RoofType`, `CeilingType` | Layers (function, material, thickness, variable, wrap), core boundary, bands | Referenced by elements |
| `CurtainWallType` | Grid rules, panel and mullion types, join priority | Referenced by curtain walls and glazed roofs |
| `StairType`, `RampType`, `RailingType` | Rules and component types | Referenced by circulation elements |
| `FamilyDefinition` | Stable family ID, version, category, hosting, parameters, recipes, nested uses | Pinned definition; see [families.md](families.md) |
| `FamilyType` | Family ID, name, parameter values | Referenced by inserts, components, annotation |
| `Material` | Graphics, appearance, physical, thermal, carbon, identity | Referenced by layers and slots |

### Spaces, data and organization

| Type | Key properties | Relationships |
|---|---|---|
| `Room` | Seed or profile, level, limits, data | Derived boundary from bounding elements |
| `SeparationLine` | Curve, level, kind (room or area) | Room or area boundary input |
| `AreaScheme`, `Area`, `AreaBoundary` | Scheme rules, area types with counting flag or factor | Area plans; counted areas feed development ratios |
| `Zone` | Kind, member rooms | Rooms |
| `ClearanceZone` | Source (family declaration, insert operation, user), shape, height | Diagnostic; never in quantities or exports |
| `RoomRuleTable`, `RequirementTable`, `DevelopmentLimits` | Rows by use and basis, limits, source and edition | Compared with rooms, area schemes and provided counts |
| `WorkItemCatalog`, `WorkItemMapping` | Item code, unit, measurement rule, rate; mapping from types, layers and materials | Feed bills of quantities through the quantity rules |
| `UnitLibraryEntry` | Identity, version, group content, placement rules, derived descriptors | Stored in library packages and immutable per version; a group definition placed from it records its identity and version |
| `ParameterDefinition`, `ParameterBinding` | Stable ID, data type, scope, categories (`archbuilder.parameter`, see [Document variables and project parameters](#document-variables-and-project-parameters)) | Values on elements and types (`parameters` field) |
| `Family`, `FamilyType`, `Component` | Published text with version and checksum; named value set; family type, placement and values (`archbuilder.family`, `archbuilder.family_type`, `archbuilder.component`, see [Loaded families and components](#loaded-families-and-components)) | Evaluated to solids and plan symbols; listed in the IFC loss report until unit 8 |
| `DocumentVariable` | Name, formula identifier, data type, literal or formula (`archbuilder.variable`, see [Document variables and project parameters](#document-variables-and-project-parameters)) | Read by formulas of parameters and other variables |
| `Constraint` | Kind, references (persistent references), value | Solved in transactions |
| `Phase`, `PhaseDisplayRule` | Order, status display | Elements, views |
| `OptionSet`, `DesignOption` | Primary flag | Elements |
| `GroupDefinition`, `GroupInstance` | Members, frame, level mapping, exceptions, identity map | Members are ordinary records flagged with `group_member_of` |
| `BodyJoin`, `BodyCut` | Two bodies; for a join its state and which body runs through; for a cut the body that loses space and its cutter (`archbuilder.body_join`, `archbuilder.body_cut`, see [Bodies that meet](#bodies-that-meet)) | Walls, columns, beams, floors, roofs; deleted with either body |
| `FaceRegion` | Host, face, outline in the coordinates of the face, material, order (`archbuilder.face_region`, see [Face regions](#face-regions)) | A wall or floor; deleted with it |
| `Assembly`, `Part` | Members, source layer, divisions | Derived from elements |
| `Link`, `LinkInstance`, `MonitoredElement`, `CoordinationItem` | Source, hash, position, state | External references through `arc-doc` |
| `Issue` | BCF topic, viewpoints, references | Hub synchronized |
| `Warning` | Rule, severity, element IDs | Derived; persisted for history |

### Views and documentation

| Type | Key properties | Relationships |
|---|---|---|
| `PlanView` | Cut height, top, overhead flag, scale, detail level, underlay flag, category flags, hidden elements, bottom, view depth | Owned by its storey; first slice of `ModelView` |
| `ModelView` | Kind, definition (range, plane, camera), scale, detail level, style, phase, template, parent | Owns one `DetailLayer`; see [views-and-documentation.md](views-and-documentation.md). Stored today as `archbuilder.model_view` for saved 3D views (camera, visual style, section box, category flags, hidden elements; owned by the project) and for sections and elevations (line in plan, far clip, crop, vertical range; owned by their building; a callout of one names it in the view setting `callout.of`) |
| `ModelView`, stepped | View setting `section.steps`: `length:offset` pairs joined by `;`, at most 32 | A section whose cut moves sideways by `offset` at `length` along its line; one drawing per stretch, side by side |
| `Stair`, `Ramp`, `Column`, `Beam`, `Foundation`, `Component`, material | `material` (name of the one material of the element; absent: that of the section, else the color of the kind) | A late field; renaming a material renames it here |
| `Material`, look in 3D | `texture` (enum), `texture_size` (width of a repeat in meters, 0 = usual), `texture_angle` (radians), `picture` (the bytes of a PNG or JPEG file, encoding `archbuilder.picture` 1) | The patterns are made from `color` when they are drawn and are not stored |
| `ModelView`, walk | View setting `walk`: the seconds and the cameras (eye and target), at most 60 | The camera glides through them in order; times between cameras follow the length of the way |
| `Annotation`, kind `detail_component` | `text` (key of the shape), `offset` (its height), `rotation`, `wrap` (spacing of a repeat), one free anchor or the path | The lines of the shape are made when it is drawn and are not stored |
| `ViewTemplate`, `ViewFilter` | Controlled properties, rule tree | Bound by views |
| `DetailLayer` | Drafting entities, annotations | Owned by one model view |
| `Annotation` | Kind, anchors, style, overrides, state (record `archbuilder.annotation`, schema 1.0, owned by a plan view; fields in `types::annotation`: kind, anchors with role, object, other, point; style, rotation, offset, text, wrap, x, y, leader; refs clear on delete, state is derived) | Owned by a detail layer, drafting view or sheet |
| `Annotation`, plan region and matchline | Kind 11: outline in the anchors, `offset` = cut height above the level, `wrap` = depth below the cut (absent = the range of the view). Kind 12: line in the anchors, `text` beside its middle | A plan region cuts the plan at its own height inside the outline; its outline is not printed. Views that share the annotations of a plan share its regions |
| `Annotation`, walking path | Kind 14: the two ends in the anchors, `offset` = the clear width, `leader` set when the escape route command drew it | The way between the ends is found when the view is drawn and is not stored |
| `WorkItem` | Record `archbuilder.work_item`: `name` (its number), description, unit, price, chapter, source (a schedule category), measure (a column), filter, factor, typed quantity | Owned by the project; the quantity is measured when the bill is shown and is not stored |
| `NodeGraph` | Record `archbuilder.node_graph`: `name`, `text` (version, nodes and wires as JSON), `made` (the elements of the last run) | Owned by the project; the results of the nodes are derived and not stored; not part of an IFC exchange |
| `Foundation`, retaining wall | Kind 5: path, `width` and `thickness` of the base, `length` = height of the stem, `stem_top`, `stem_bottom`, `toe` | The front is on the left of the path |
| `Column`, `Beam`, widened and pierced | Column: `capital_size`, `capital_depth`, `drop_size`, `drop_depth`. Beam: `holes` (distance from the start, height above the middle, width, height, round), at most 100 | A hole that no longer lies in the beam is left out of its body |
| `DraftingView`, `DetachedDrawing` | Drafting document; for detached: source view and revision, copied detail IDs | Independent of the model |
| `Schedule` | Query, fields, formatting | Placed on sheets |
| `Sheet`, `Viewport`, `Revision`, `SheetSet` | Paper geometry, sources, numbering | Publishing |
| `ExchangeLink` | Package location, mapping table, last exchanged state with per-entry hashes, exchange identifiers | Persistent per document; drives change detection in [30-application-connectors.md](../product/capabilities/30-application-connectors.md) |

```mermaid
erDiagram
  BUILDING ||--o{ STOREY : contains
  STOREY ||--o{ ELEMENT : contains
  LEVEL ||--o{ ELEMENT : constrains
  ELEMENT }o--|| TYPE : "instance of"
  TYPE }o--|| FAMILY_DEFINITION : "defined by"
  ELEMENT ||--o{ INSERT : hosts
  INSERT }o--|| FAMILY_TYPE : "instance of"
  ROOM }o--o{ ELEMENT : "bounded by"
  MODEL_VIEW ||--|| DETAIL_LAYER : owns
  DETAIL_LAYER ||--o{ ANNOTATION : holds
  ANNOTATION }o--o| ELEMENT : "anchored to"
  DETACHED_DRAWING }o--|| MODEL_VIEW : "records source"
  SHEET ||--o{ VIEWPORT : places
  VIEWPORT }o--|| MODEL_VIEW : shows
  GROUP_INSTANCE }o--|| GROUP_DEFINITION : places
```

## Identity rules

1. Every record has a 128-bit identifier assigned at creation and never changed. Editing, moving
   between storeys, changing type and undo do not change it.
2. Copy, array, group placement and paste allocate new identifiers; group instances keep an
   identity map from definition member to instance member.
3. Generated children (curtain panels, mullions, dormer walls, repeated stairs, elevator parts,
   beam system members) have identifiers derived deterministically from the parent identifier and a
   stable child key (cell key, level ID, member index), so regeneration preserves them.
4. The IFC GlobalId of an element is derived from its identifier and stored in the identity map;
   repeated exports produce the same GlobalId.
5. Persistent references to faces and edges name the element, the generator's stable face role
   (for example `wall.exterior-finish`, `roof.cell[edge-id].top`) and, for split results, the source
   edge identifier. They are resolved after each regeneration; an unresolved reference is reported,
   never rebound by proximity.
6. Detached drawings copy geometry with new drafting identifiers and record the source view
   identifier and revision.
7. Imported elements record their source identifiers in the identity map so re-import updates in
   place.
8. Elements exchanged with another application through a connector also carry an exchange
   identifier, assigned once, never reused and never derived from the other application's
   identifiers ([ADR 0007](../adr/0007-exchange-identifiers.md)).

## Invariants

A transaction that would violate an invariant is rejected; the document is unchanged.

| Invariant | Applies to |
|---|---|
| Every element is contained in exactly one storey or the site, of the building whose levels it references | Physical elements |
| A top constraint is above its base, or the element uses an unconnected height greater than zero | Level-bound elements |
| Profiles are closed, non-self-intersecting, with holes inside the outer ring and no edge shorter than the model tolerance | Floors, ceilings, roofs, openings, rooms with profiles |
| A hosted insert lies within its host's solid and does not overlap another insert of the same host at the same height | Inserts |
| A demolished phase is not earlier than the created phase | Elements |
| An element belongs to the main model or to exactly one option; it cannot reference elements of another option in the same set | Design options |
| Group member records are edited only through their group definition | Group members |
| Generated children are edited only through their parent's commands | Curtain walls, dormers, repeated stairs, elevators, beam systems |
| A family instance's parameter values satisfy the family's validation rules and its pinned definition evaluates to valid solids | Family instances |
| Constraint sets are solvable | Constraints |
| Names are unique within their scope (level names per building, view names per document, sheet numbers per document) | Named records |
| Every viewport shows a view that exists; a model view appears on at most one sheet | Sheets |

## Name comparison

Names are stored exactly as entered. Comparing and searching names, including the uniqueness checks
above, uses Unicode case folding in which the four letters i, ı, İ and I form one equivalence class.
The comparison is independent of the interface language and of the machine's locale, so a document
behaves the same on every machine.

## Bodies that meet

Two records relate the bodies of walls, columns, beams, floors and roofs
(`archbuilder_model::bodies`; [editing behavior](../product/editing-behavior.md), section 7).
Nothing is joined unless a command made a record; wall corners are no joins.

`archbuilder.body_join`, owned by no element (a group definition owns the records between its
members, which are no part of the building, and each instance generates its own from them):

| Field | Meaning | Rules |
|---|---|---|
| `first`, `second` | The two bodies | A wall, column, beam, floor or roof. The record is deleted with either of them |
| `state` | `joined`: the two read and count as one. `leave`: left apart on purpose, by a separation or by leaving an overlap; the pair is not asked about again | `joined` when absent |
| `through` | Which body runs through the other: `auto`, `first` or `second` | `auto` when absent |

`archbuilder.body_cut`, owned by no element:

| Field | Meaning | Rules |
|---|---|---|
| `target` | The body that loses space | As above |
| `cutter` | The body whose space is removed from the target | As above; without the cutter the record goes and the target is whole |

Both types are new in the format: a document written before them has no such records and opens
unchanged (`a_document_from_before_joins_and_cuts_opens_unchanged_and_takes_them`). An earlier
version of the program that opens a document with these records keeps them as they are and
refuses to delete an element that one of them names.

One relation counts for a pair of bodies. A record that names one element twice counts for
nothing; of several joins of a pair, and of several cuts of a pair in either direction, the first
in the order of the records counts; a cut of a pair replaces its join. The commands keep it so: a
cut removes the join and the opposite cut of its pair, and a join removes the cuts.

Derived, never stored:

- **Active or sleeping.** A join has an effect while its bodies touch (share space, or a face of
  one lies on a face of the other within 1 mm), the body that runs through has a body to take
  space with and the other can give way. Apart, it sleeps: no effect, no message, listed as
  inactive, and active again when they touch. A join whose wall was made to lean or given a
  profile since sleeps too, and the overlap of the pair is listed again. So does a join or a cut
  whose bodies do not stand in the model together: one is in a design option that is not
  shown, or there is no phase in which both stand (one is demolished before the other is built).
- **Who runs through.** Per layer, the function of the layer decides first (structure before
  insulation before finish; a column, a beam, a floor and a roof are structure, and a wall takes
  part layer by layer). Between equal functions the pair decides: the
  record's `through`, else the table (a column through a wall and a beam, a beam through a wall, a
  floor through a wall, beam or column, a roof through a wall, a column or beam through a roof,
  the deeper of two beams, the thicker of two walls), else the body the record names first (the
  age of an element is not stored).
- **Resolved bodies.** `bodies::takers` lists the space other bodies take from an element, by
  their exact bodies before joins and cuts (`bodies::spaces`): a wall by its layers in bands of
  heights as its corners, its openings and the slabs leave them, a column and a beam by their
  outline, a floor by its boundary with its holes. Of two layers that share space exactly one
  gives way, so the bodies of a join count the volume of their union whichever is named first;
  where the corners of a storey already divide two walls, their join changes nothing. A door is
  no part of its wall and a hole no part of its slab. The
  layers of a wall (`cleanup::wall_pieces`) and the body of a column (`structural::body`) are made
  without that space; under a roof a wall attached to it gives way from the base of its top band
  up to the top of the taker. A wall of which nothing is left has no pieces and counts nothing. The plan, the sections, the 3D view, the quantities (`quantity::of`), the mesh
  export and the IFC bodies read these two functions, so shared volume is counted once
  everywhere. In a plan the cut region of a joined column unites with regions of the same
  material, and it draws no outline of its own over the cut.
- **Order of derivation** of an element: parameters, profile, openings, corners, joins, cuts,
  face regions.
- **Overlaps.** `bodies::unjoined` lists pairs of a column or beam with another body that share
  more than 1 mm of depth (in height and in plan) and 0.0001 m3, stand in the model together
  (not one demolished before the other is built, nor in a design option that is not shown) and
  have no join or cut with an effect; a beam and a column it runs through are such a pair, a
  beam and the column it ends at are not (its body is cut back there), each with the
  shared volume of the exact bodies, the outlines of the shared space in plan and its heights;
  `bodies::overlaps` is that list without the pairs left apart on purpose, which are not asked
  about again. Their quantities are not reduced: `quantity::of` gives every body the volume it
  shares with bodies it is not joined to (`shared_volume`, never more than the body has, where
  three bodies stand in one place), and the schedules of walls,
  structural members and slabs have it as the column `shared`. `archbuilder.body.list` gives
  each overlap its point in plan (`at`) and takes `of`, the elements whose overlaps are wanted:
  what an element that was placed or dropped into another shares, for an offer at the spot.
- **Not joined, in a plan.** The body the view cuts is in front of what lies below the cut, as
  for any two bodies. When the view cuts both, the higher of column, beam, wall, floor stands
  in front: the drawing of a wall gives way to a column or a beam it shares space with
  (`bodies::in_front`, applied in the plan only, and only for a body that this view draws: one
  hidden by its filter, its phase or its category takes nothing), so the column's outline is
  complete and the lines of the wall stop at it. The model does not change by this: the wall keeps its volume
  and its 3D body, and the pair stays listed. A pair left apart is drawn the same way.
- **On screen.** The viewport hatches the shared space of each overlap that is still to be
  answered (`apps/archbuilder/src/overlap_view.rs`): its outline and thin lines across it, as
  overlays, so a sheet, a PDF and a DXF never have them. A view has the hatch of a pair only
  when it shows both bodies: in a plan those its drawing has, and none hidden for the moment.
  It is looked at in every frame, so it follows an undo, a new column and a hidden element
  without a move of the pointer. The hatch is found by the prisms around the bodies
  (`bodies::marks`), which costs no layer of a wall on the interface thread; a body that
  stands wholly in a door, a window or an opening of a wall is left out there.
- **Rings.** Bodies that take space from each other in a ring (a cutter from its target, the
  body of a join that runs through from the other) would each lose the space all share; the
  commands refuse to close one (`ab.cmd.body_ring`).
- **Exchange.** The IFC file holds the resolved bodies; the relation is named in the loss report
  (`ab.io.ifc.body_relation_not_written`), because the writer has no relation between two
  elements yet. Wall corners are written as before.

Commands, each one undo step, on two named bodies or the two selected elements:
`archbuilder.body.join` (refused when the bodies do not touch), `archbuilder.body.separate` and
`archbuilder.body.leave` (the pair is remembered as left), `archbuilder.body.swap_priority`,
`archbuilder.body.cut`, `archbuilder.body.remove_cut`, and the read-only `archbuilder.body.list`
(joins with their state, cuts, overlaps with their shared volume). A join, a swap or a cut that
would take space from a body that cannot give any is refused with the reason
(`ab.cmd.body_fixed`). The records follow their bodies: copying or pasting both bodies of a
record copies it (the clipboard content names them under `bonds`), a wall that is split gives its
records to both pieces, two walls that are merged keep the records of both, and an instance of a
group has the joins and cuts of the group's members: an edit of the group takes the records
between the elements of the edited instance for the definition and every instance (those an
instance had are replaced), and an instance that is separated leaves them between its
elements.

Limits: bodies are vertical prisms over regions of plan, so a sloped floor and a beam that is not
rectangular take the prism around them. What gives way (`bodies::gives_way`, and for a pair
`bodies::gives_way_to`): an upright wall without a profile and a column, to every body; a beam
whose body is a level prism (a rectangular section, not turned, not sloped), to every body, in
pieces of its plan and its heights like a column; a level floor and a roof, only to a column or a
beam that passes through them: through the whole thickness of a floor, and through the real slab
of a roof where the member stands (from below its underside to above its upper surface there; a
member that ends under the slab, or a cut whose member no longer reaches, has no effect). The
member cuts the slab in plan (`bodies::passing`), so the area, the volume, the views and the
exchange file of the slab have the hole. The plans of the members are taken out of a floor one by
one (`floor::Boundary::without`), without a limit of their number, and the space a ring of
members encloses stays slab; a floor stays one piece, so a member that would divide it is
refused (`ab.cmd.body_fixed` for one member alone, `ab.cmd.body_divides` for the one that would
close a ring), and one that comes to divide it by a later change is named in
`floor::Derived::unpassed` and not taken out: its record has no effect, is listed as inactive,
the pair is an overlap again, and it stands in the way of no other member. The members are
taken out in the order of their records, so a command is refused with `ab.cmd.body_divides`
when any member is left out after it that was not before, whichever member that is. A floor is judged
valid by the boundary its record makes (`floor::Derived::plain`); the holes of passing members
are derived and may be more, and nearer to an edge or to each other, than a drawn boundary may
have. Under a roof a member is asked along the sides of its plan, every 0.1 m, and where the
roof's ridges, hips and valleys end inside its plan or cross its sides, where the roof is
highest; what sticks out past the edge of the roof does not count. A leaning wall, a wall with a profile, a sloped floor and any other beam take
space but keep their own body, and a roof takes none: a join or a cut that would ask otherwise is
refused (`ab.cmd.body_fixed`). Under a roof, the part of a wall above the top of a taker
is left out where the roof comes down to that top. Whether a join touches is found with the
prisms around the bodies (a wall by the footprints of its facets).

## Face regions

A region gives part of a face of an element a material of its own without changing the element
or its type (`archbuilder_model::face_region`; [editing behavior](../product/editing-behavior.md),
section 7.2; capability AB-VIEW-023).

`archbuilder.face_region`, owned by no element (a group definition owns the regions of its
members, and each instance generates its own from them):

| Field | Meaning | Rules |
|---|---|---|
| `host` | The element the face belongs to | A wall or a floor. The record is deleted with it |
| `face` | `exterior`, `interior`, `top`, `start` or `end` | `exterior` when absent |
| `outline` | The closed outline as points `u`, `v` in the coordinates of the face: on a side of a wall the distance along the baseline from its start and the height above its base | At most 256 points, at least three, no crossing. Absent: the whole face |
| `material` | The material by name | Absent: the region divides the face and paints nothing |
| `order` | The place in the order the regions of the element were made | Where two overlap, the higher number wins |

The type is new in the format: a document written before it has no such records and opens
unchanged. An earlier version of the program that opens a document with regions keeps them as
they are and refuses to delete an element that one of them names.

Derived, never stored: what is visible of a region is its outline clipped to the face, less the
openings of doors and windows, less what a joined body or a cutter takes of the face of a
straight wall (where a column runs through the outer layer there is no face), less the regions
with a material made after it. A region without a material only divides the face: it takes
nothing from a painted one. Clipping never deletes: a region
the face no longer reaches is listed as hidden and comes back when the wall grows again
(`face_region::painted`). The net face is the face with its openings and what other bodies take
out (`face_region::net_face`); the painted areas and what remains of the finish add up to it.
For 3D views, sections and elevations the same shapes are solids that stand 2 mm proud of the
face (`face_region::slabs`, one for each facet of a curved wall): a 3D view draws them in the
color of their material, and a section or an elevation has their outlines as parts of the wall
from the sub-key `plan::FACE_KEY`. Nothing of them is stored, and they count for no quantity.
The face of a wall whose top is attached to a roof ends under the roof, and its paint with it. The
material takeoff (`schedule::takeoff`) gives the painted area to the material of the region and
takes it from the finish of that side of a wall (its outermost layer), as far as the wall gave
that row area: a row has the face of a wall once, so a wall of one layer painted on both sides
leaves nothing of its row and never less.

The regions follow the element: their coordinates are those of the face, so a move or a rotation
of the whole wall changes nothing; when the start of a wall moves along its line or its arc (an
end drag, a typed length, a trim, a corner) the outlines shift by what the doors and windows
shift, so that they keep their place; a wall stored end for end (a flip, a reflection) has its
outlines measured from the new start, on the same sides; a split wall has the regions on both
pieces, each in its own coordinates; walls that are merged keep the regions of both, each limited
to the stretch its wall had (a region of a whole face becomes the band over it, a band over the
full width is cut to it), and those of a wall drawn the other way going to the other side; a
copy, an offset copy, a paste (the clipboard content names them under `regions`; one that is
none is left out and the rest is pasted) and an instance of a group have the regions of their
walls; an edit of a group takes the regions of the edited instance for the definition and every
instance, turned back from a mirrored one, and a separated instance keeps them; a change of type
keeps them.

Commands, each one undo step: `archbuilder.face.region` (an outline or the whole face, with or
without a material), `archbuilder.face.split` (two regions divided at a `height` over the full
width, or at a `distance` over the full height; the bands reach past the face, so they follow a
wall that grows), `archbuilder.face.paint` (a region, or a whole face), `archbuilder.face.clear`,
`archbuilder.face.set_outline`, `archbuilder.face.remove`, and the read-only
`archbuilder.face.takeoff` (per face: net area, each region with its area and whether it is
hidden, painted area, remaining finish).

Limits: areas are derived for the two side faces of a wall, as length by height less openings
and less what other bodies take of a straight wall; a wall with a profile has the face its
profile leaves (the outline less its holes). The cut of a corner is not taken out. A region on another face or on a floor is stored and listed without an area. In
IFC a region of a wall's side with a material, of which something shows, is an `IfcCovering`
(`CLADDING`) with the thin solid that 3D views show as its body, related to its wall and
its material, with the painted area as `NetArea` (see the mapping in
[interoperability](interoperability.md)); the wall's own finish area is not reduced there
(`ab.io.ifc.face_region_finish_not_reduced`), and a region of another element, of a wall
that is left out or written as a curtain wall, of a leaning wall, or of the top or an end of a
wall is named in the loss report (`ab.io.ifc.face_region_not_written`). A covering has the phase
status of its wall.

## Regeneration and dependency rules

The dependency graph is maintained by `arc-doc`. Nodes are element records and derived products;
edges are listed below. A change marks its dependents dirty; validity-relevant products recompute
inside the transaction, display products recompute on workers after commit.

| Change | Recomputes |
|---|---|
| Level elevation | Every element constrained to the level; their hosted inserts; rooms on affected storeys; views of affected storeys |
| Grid or reference plane | Elements constrained to it; constraint solve |
| Wall type layers | All walls of the type; their joins, hosted inserts' cuts, rooms bounded by them, material takeoffs |
| Wall location, constraint or profile | The wall, joined walls, attached floors and roofs edges associated with it, hosted inserts, rooms, area boundaries generated from it |
| Roof footprint, pitch or type | Roof face cells, attached and roof-bound walls, dormers, edge elements, hosted inserts |
| Insert parameters or position | The insert, its host cut, door room relations |
| Family definition update | All instances of its types; hosts they cut; tags reading changed parameters |
| Parameter value | Dependent expressions, document variables, constraints, tags, schedules, filters, color schemes |
| Room-bounding flag or room separation line | Rooms and areas on the level; volumes; finishes |
| Phase or option assignment | View visibility, rooms per phase, schedules |
| Join or cut record; a body named by one | The layers of the walls and the bodies of the columns named by the records; their views, quantities and exchange bodies |
| Group definition | Every instance's member records (as one transaction) |
| Underlay placement, layers or reload | The underlay lines of the plans it is shown in; no element, room or quantity reads an underlay |
| Link reload | Link display, monitored element coordination items, room boundaries from the link, linked annotations' anchors |
| Any element visible in a view | That view's drawing (projection, cut regions, hidden lines) on workers |
| View template | Every bound view's settings and drawing |
| Model change referenced by a sheet | Viewport contents; publication marks the sheet stale |

Rules:

1. A derived result carries the revision it was computed from and is discarded if the revision is no
   longer current.
2. Regeneration order follows the graph; cycles are rejected at commit (for example, a wall attached
   to a roof whose footprint is associated with that wall's exterior face is allowed because the
   footprint uses the wall's location, not its derived top).
3. Detached drawings and drafting views have no dependency edges into the model.
4. Annotation anchors in detail layers depend on their anchor element's derived geometry; an
   unresolved anchor sets the annotation state to orphaned without failing the transaction.

## Datums: grids, reference planes and work planes

Three element kinds belong to a building and have no storey: `archbuilder.grid`, `archbuilder.reference_plane` and
`archbuilder.work_plane`. Records hold authored data only; polylines, extents and planes are derived.

| Kind | Authored fields | Rules |
|---|---|---|
| Grid | label (`name`), start, end, `bulge` (0 straight, else an arc as a floor edge has), `head_start`, `head_end`, `bottom_level`, `top_level`, `pinned`, `path` (the vertices between start and end of a multi-segment grid, each with the `bulge` of the segment that arrives at it; `bulge` is that of the last segment) | Shows on every storey whose level lies in its extent (absent levels mean the lowest and highest of the building, at least one storey tall). Labels increment in numeric, alphabetic and sub-grid (`A.1`) sequences; a label used twice is a warning (Warnings panel, kind Grids), never a refusal. |
| Reference plane | name, two points, `strength` (strong, weak, none), `bounded`, `pinned` | A vertical plane. Strong and weak planes are found by snapping; an unbounded plane runs 200 m past its points in plan. Names are unique per building. |
| Work plane | name, `source` (level, grid, reference plane, points, face), `target`, three points, `active`, `shown`, `face_element` and `face` (`exterior`, `interior`, `top`, `bottom`) | At most one is active. A plane that follows a datum or an element face is derived from it on every read, so moving the datum or the element moves the plane, and deleting it deletes the plane. A wall's faces are vertical planes standing on its base (the exterior is the baseline's left), a floor's or ceiling's top and underside follow its slope; normals point away from the body. Three points on a line make no plane and are refused. |

Commands: `archbuilder.grid.create` (two points, `points` with per-segment `bulges` for a multi-segment line, `from_wall`, or `from_walls` for a chain of walls that meet end to start; `bulge` for an arc; `after` or `label`),
`archbuilder.reference_plane.create`, `archbuilder.work_plane.set` and `show`, and `archbuilder.datum.set_extent` (extent levels
and heads), and `archbuilder.datum.set_view_extent` (per-view extent and head overrides, below). Move, copy, rotate, mirror, pin and delete work through the existing commands; a copied grid takes the label after its
original. Snapping finds grid ends, crossings of datum lines and the nearest point of a line. IFC4 export writes the grids of a building as one `IfcGrid` in the lowest storey: each line an `IfcGridAxis` tagged with its label (a line as a polyline, an arc as a trimmed circle, a line of several straight segments as a polyline and one with arcs as a composite curve), the first straight line and the lines within 45 degrees of it the U axes, the others, the arcs and the multi-segment lines the V axes (`RECTANGULAR` when the families are straight and square, else `IRREGULAR`). Lines of one direction only have no valid `IfcGrid` and are reported (`ab.io.ifc.grid_one_direction`). Reference planes and work planes are drawing aids: each is in the loss report (kind `IFCANNOTATION`). A selection set is an `IfcGroup` (`ObjectType` "Selection set") assigned its elements by one `IfcRelAssignsToGroup`; members that are not in the file are counted in `ab.io.ifc.selection_set_member_not_written`.
A plan view stores its own overrides of grids in the optional `datum_views` list (records of a grid, `start_inset`, `end_inset`,
`head_start`, `head_end`, each optional): an inset pulls that end of the drawn line in along the line (positive) or pushes it out
along the end segment (negative), and a head flag overrides the grid's own. The grid and every other view keep the model extent, a view
that pulls a line in past its other end draws nothing, and an override of a deleted grid is dropped. One
`archbuilder.datum.set_view_extent` call changes the chosen grids in a list of views (an adjusted view and the parallel views it is
propagated to are all plan views) in one transaction, copies the overrides from a view (`from_view`), or drops them (`reset`). Levels
have no extent of their own in a plan view; their extent belongs to the elevation views, which do not exist yet.
Work planes on faces: `archbuilder.work_plane.set` takes an `element` (or a selected wall, floor or ceiling) and a `face`. Floors,
ceilings, roofs, roofs by extrusion, railings, shafts and vertical openings take an optional `work_plane` when created and store it
(`work_plane`, cleared when the plane is deleted; the plane must belong to the element's building). A roof by extrusion made on a
vertical work plane takes the plane's line and follows it: moving the datum moves the roof, moving the roof by hand (or giving it a
plane of its own) detaches it, and when the plane is deleted it returns to the plane stored at creation. The other sketch-based kinds
store the plane without following it. In a 3D view the active work plane is where the tools' points land (the wall, floor, railing
and datum tools draw along it); a plan view keeps the storey's plane.

## Display units

Stored values are SI whatever the display units are. The project record sets, per kind, how values are shown and read: `length_unit`
(meter, millimeter, centimeter, foot, inch), `area_unit` (square meter, square centimeter, square millimeter, square foot),
`volume_unit` (cubic meter, liter, cubic foot, cubic yard), `angle_unit` (degree, radian, gradian) and `slope_unit` (degrees, percent,
rise to run); then `<kind>_precision` (0 to 8 decimals) and `<kind>_rounding` (a step in the display unit) for each of the five kinds.
Every field is optional and appended in schema 1.3, so a file from before loads unchanged with the defaults (meters, square meters,
cubic meters, degrees; the decimals the unit usually needs; no rounding). `archbuilder.project.set_units` sets any of them in one
undo step (`reset` clears every precision and rounding; without values it selects the project, whose properties list the same fields).

`UnitSettings` (`archbuilder_model::units`) writes and reads the text. The property grid, the temporary dimensions and live labels
of the viewport, the level labels, the slope labels and the statistics report write in these units. A typed value takes a unit symbol
(`350 mm`, `100 ft²`, `500 L`, `100 gon`; `m2`, `m3` and `deg` are accepted spellings). A bare number in a command parameter keeps the
rule above: meters, square meters, cubic meters; a bare angle or slope is read in the project's angle or slope unit (degrees by
default). The command line of the shell reads a bare typed number in the project's length, area, volume or angle unit.

## Project information

The project record carries, besides the name, `number`, `client` and `address`, the optional text fields `status`, `issue_date`
(a calendar date `YYYY-MM-DD`, refused otherwise), `author`, `organization`, `description`, `long_name`, and for the building
`occupancy_type`, `year_of_construction` (four digits) and `construction_method`; all are appended in schema 1.4, so a file from
before loads with every one absent. `archbuilder.project.set_info` sets any of them in one undo step (an empty text clears a field;
without values it selects the project, whose properties list and edit the same fields, as `archbuilder.property.set` does).

The IFC export writes them. The writer of the foundation (checked at the pinned revision: `Spatial` is an identifier and a name, and property sets belong to elements) still gives the project, site and building only a name, so `archbuilder-io`
completes its output before the read-back check: `Name`, `Description` (the description), `LongName` and `Phase` (the status) of the
`IfcProject`; the address as an `IfcPostalAddress` on the `IfcSite` and the `IfcBuilding` (the building's own address when it has
one); the client as an `IfcOrganization` with the role `CLIENT` and the author, with the issuing organization, as an
`IfcPersonAndOrganization`, each in an `IfcActor` assigned to the project by an `IfcRelAssignsToActor`; and `Pset_BuildingCommon` on the
building with `Reference` (the project number), `OccupancyType`, `YearOfConstruction` and `ConstructionMethod`, the names and data
types of the IFC4 template. IFC4 has no `Pset_ProjectCommon` and no attribute for an issue date: the date is named in the loss
report. The file validates against the IFC4 schema with the EXPRESS rules.

The optional text field `targets` holds what the project is held against, as JSON: `plot` (square meters; zero reads the closed
property lines), `coverage`, `ratio`, `storeys` (zero: no limit), `scheme` with `factors` by use, `below`, and `program`, lines of
`room`, `department`, `count`, `area` and `beside`. It is at most 32768 bytes; a text that does not parse or is out of range counts
as no targets. The figures worked out of it are never stored.

The optional text field `key_tables` holds the key tables, as JSON: a list of `name`, `category` (of a schedule), `by` (the text
column the keys are looked up in), `columns` (the ones that are set) and `rows` of `key` and `values`, one for each column: a text, a
number in meters or null. It is at most 262144 bytes. Which elements differ from a table is worked out and never stored.

The optional text field `electric` holds what the electrical figures are made with, as JSON: the shares of the load drawn at the
same time (`lighting`, `sockets`, `machines`, `other`), `reserve`, `upkeep` of the lamps, `desk` height, `rooms` (the light wanted
in lux by room identifier) and `single` (the panels on one phase). Light, demand and phases are derived and never stored.

The optional text field `publishing` holds the publish setups, as JSON: a list of `name`, `sheets` (a sheet set; every sheet
without one), `pdf` (`none`, `one` or `each`), `dwg`, `dxf`, `ifc`, `model`, `schedules` and `pattern`, the name of the files for
single sheets. It is at most 65536 bytes, and no two setups share a name. A password is never part of it.

The optional text field `keynotes` holds the keynotes, as JSON: a list of `key`, `text` and `parent` (the key of the group), sorted by
key, at most 5000 and 1048576 bytes. The text of a note shows only the key of a place `{key:…}`. A sheet item of the kind `keynotes`
names any viewport of its sheet, like a legend; which keys it lists is derived from the views on the sheet.

The view setting `source` marks a drafting view as a detached drawing: the identifier of the view it was made from, a space, and a
number over what that view drew then (FNV-1a in hexadecimal). A detail line can carry its weight in millimeters as `offset` and the
text `dashed`. Details of the library are files of the application, not part of a project.

The optional text field `followed` of a link holds one line for each element that follows the linked model: the identifier here,
a space, and the key there (the identifier of the element, its `GlobalId` in an IFC file, or `grid:` and the label of a grid
line). It names at most 3000 pairs; a line whose element is gone or that does not parse is skipped. The optional text field
`source` of an issue names the check that made it (`clash` with its tolerance and clearance, or `link` with the link and the key),
so that the check can close and reopen it; its status is `open`, `closed` or `accepted`.

## Templates, standards transfer and purge

A template is an ordinary `.archb` document; the project's `template` flag marks it as one (`archbuilder.property.set` edits it).
`archbuilder.file.new_from_template` (File > New From Template; a path or the open dialog) starts the open document's project from
one. It is for a document without elements: the document's structure is replaced by copies of the template's project (with its
units and information, `template` cleared and the file name kept as `template_source`, schema 1.4), site, building, storeys,
levels, element types and plan views, under new identifiers, so the `GlobalId`s of two projects never coincide. The hidden elements and
grid overrides of the template's views are not carried over. Elements, datums and selection sets of the template are not copied and
are listed in the result. The template file is only read, and the command is one undo step.

`archbuilder.file.transfer_standards` copies element types (wall, floor, door, window, roof, ceiling, railing and ramp types) and the
display unit settings from another document file, which it reads without changing (an open document is reached through its saved
file). A type whose name the document already has is `keep` (default), `overwrite` (only when nothing refers to it) or `rename`
(copied as `Name (2)`), set for all types and over by name; a type that refers to other objects is skipped. The result lists each type
with what happened and why a type was left out. It is one undo step.

`archbuilder.project.purge` lists (`preview`) or removes the element types that nothing refers to, in one undo step, each with its
reason: `unused`, or `used_only_by_unused` for a type that only other removed types use, which go together. A type that anything in
use refers to is never offered and is refused when asked for, and the last type of a kind stays. Materials are layer names of the
types, so they are removed with a type; there are no other families, styles, filters or view templates yet.

## Location: origins, north and the geodetic reference

The internal origin is fixed: every stored coordinate is measured from it. The project record holds, as optional fields (a file
from before loads with every one absent), the **project base point** (`base_x`, `base_y`, `base_z`) and the **survey point**
(`survey_x`, `survey_y`, `survey_z`), both positions in internal coordinates, the angle `true_north` from project north (the internal
y axis) to true north, counterclockwise, and the geodetic reference: `crs` (an EPSG code or a WKT text), `eastings`, `northings`
and `survey_height` of the survey point in that system, `map_scale`, and the `precision_distance`. Absent points are the origin,
absent north is 0 and absent scale is 1; a project is georeferenced when `crs` and the eastings and northings are all set. Moving a
point or turning north changes the coordinates reported for a point and never moves an element.

A point reads in four systems: internal, project (minus the base point), survey (minus the survey point) and map. The map position is
the survey point's eastings and northings plus the offset from the survey point turned by true north and scaled, the height likewise
(the conversion an IFC map conversion carries). The IFC export writes a georeferenced project as an `IfcMapConversion` of the internal origin (its map
eastings, northings and height, the model x axis in the map turned by true north, the scale) to an `IfcProjectedCRS` named by the
reference system text (a text over 255 characters is the description of a system named `User-defined`); true north is also the
`TrueNorth` of the model context, whether or not the project is georeferenced. The base point and the survey point's own position are not written. `archbuilder.coordinates.set` changes the fields (without values it
selects the project, whose properties list them), `archbuilder.coordinates.query` reports a picked point (the Coordinates button of
the Manage tab; the history shows the readout in the project's length unit) and `archbuilder.coordinates.recenter` translates the
whole model, with both points, so that the survey point lies on the internal origin: every element keeps its map coordinates, and a
pinned element refuses the move.

A plan view has an optional `north` (`project_north`, the default, or `true_north`) stored with its settings;
`Coordinates::view_rotation` derives the turn of the drawing that points true north up. The viewport of the shell does not turn a
plan yet, so the choice is stored and the property grid edits it, but the drawing stays in project north.

Geometry beyond the precision distance (20 km when the project sets none) from the internal origin, measured in plan at the authored
points of each element, is one warning of the register (kind Location) that names how many elements and how far the farthest lies;
it clears when the model is recentered or the distance raised. Imports do not exist yet, so the check runs on whatever the document
holds.

## Sheets, viewports and publications

Four records, all additive (documents saved before them open unchanged):

| Record | Fields | Owner |
|---|---|---|
| `archbuilder.sheet` | `number` (unique, folded), `name`, `paper`, `width`, `height` (millimeters), `date` | project |
| `archbuilder.sheet_viewport` | `view` (plan view or model view; deleting the view deletes the viewport), `x`, `y` (millimeters: center of the drawn extent on the sheet), `title`, `order` | sheet |
| `archbuilder.sheet_item` | `kind` (`schedule`, `north_arrow`, `scale_bar`), `x`, `y` (millimeters: the top left of a schedule, the center of a symbol), `schedule` (reference; deleting the schedule deletes the item), `viewport` (reference to a viewport of the same sheet; deleting it deletes the item), `size`, `order` | sheet |
| `archbuilder.publication` | `file`, `revision`, `date`, `sheets`, `checksum` (BLAKE3) | project |

A model view has at most one viewport and a 3D view has none (the commit validator refuses both). The detail number is the rank of a viewport's `order` on its sheet and is derived. A viewport draws `archbuilder_model::drawing::view_drawing` at the view's scale: 1 m of the view is `1000 / scale` mm on paper. A sheet item is authored placement only. A schedule item draws `schedule::table` of the snapshot being published as a table with a total row; `size` is the tallest column in millimeters (200 by default) and rows beyond it continue in a column to the right with the header repeated. A north arrow points to the project's true north (`size` is its height in millimeters, 25 by default; a plan is drawn with project north up). A scale bar measures `size` meters of the model at the scale of its viewport, drawn in four equal parts (`size` 0: a round 1-2-5 length of 30 to 150 mm on paper). The `detail/sheet` reference beside a section or elevation marker is derived from the viewport that shows its view (detail number on its sheet, sheet number) and is drawn only while the view is placed, so it follows the viewport when it is removed and placed on another sheet. Publication draws every sheet from one snapshot; the record stores that snapshot's revision (the record itself is the next revision).
