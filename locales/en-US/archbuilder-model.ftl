# Messages of the error codes of archbuilder-model (crates/archbuilder-model/src/error.rs).

ab-model-name-empty = The name cannot be empty.
ab-model-name-taken = The name "{ $name }" is already used here. Names are unique within their building, site or project, whatever the case of the letters.
ab-model-parent-invalid = "{ $name }" is not in a container of the right kind. A site belongs to the project, a building to a site, a storey or level to a building, a wall to a storey, and a door or window to a wall.
ab-model-project-not-unique = A document holds exactly one project.
ab-model-level-invalid = The storey "{ $name }" needs a level of its own that belongs to the same building and is marked as a storey level.
ab-model-wall-too-short = The wall "{ $name }" has no length. Its baseline needs two different points, at least a millimeter apart.
ab-model-level-below-walls = The level cannot go there: the top of { $count } element(s), such as "{ $name }", would not be above its base. Move or reconnect those elements first.
ab-model-wall-top-invalid = The top of the wall "{ $name }" is not above its base. Constrain it to a higher level or give it a height.
ab-model-insert-outside = "{ $name }" does not fit in the wall "{ $wall }": the opening must lie between { $from } m and { $to } m along the wall, clear of the corners.
ab-model-insert-too-tall = "{ $name }" reaches too high in the wall "{ $wall }": the top of the opening must stay below { $top } m.
ab-model-insert-overlap = "{ $name }" overlaps "{ $other }" in the same wall. Move it or make it narrower.
ab-model-insert-operation = "{ $name }" cannot operate as { $operation }: a door swings with one or two leaves, slides, folds or pivots, and a window is fixed, casement, awning, hopper, sliding, folding or pivoting.
ab-model-insert-profile = The outline of "{ $name }" crosses itself, has no area or leaves the opening's width and height.
ab-model-insert-frame = The frame of "{ $name }" leaves no clear opening. Make the opening larger or the frame bars narrower.
ab-model-sashes = The panes of "{ $name }" do not fit in its frame. Give them less room, or make the type larger.
ab-model-insert-meets-wall = "{ $name }" would open into the wall "{ $other }", which meets or crosses its wall there. Move it clear of that wall.
ab-model-floor-malformed = The floor "{ $name }" has no usable boundary: each loop needs at least three points inside the allowed range, and its edges must be readable.
ab-model-floor-edge-short = The floor "{ $name }" has an edge shorter than a millimeter. Move the points apart or remove one.
ab-model-floor-self-intersecting = The boundary of the floor "{ $name }" crosses or touches itself. Redraw it so that no edges cross.
ab-model-floor-area = The floor "{ $name }" has no usable area. Its outer boundary must enclose at least 1 cm² and at most 1 000 km².
ab-model-floor-hole-outside = A hole of the floor "{ $name }" is not inside its outer boundary, or touches it. Keep the hole clear of the edges.
ab-model-floor-holes-overlap = Two holes of the floor "{ $name }" overlap or lie inside each other. Keep the holes apart.
ab-model-wall-corner-open = The ends of "{ $name }" and "{ $other }" are close together but not joined: the corner is open.
ab-model-floor-edge-unsupported = An edge of the floor "{ $name }" follows the wall "{ $wall }" but runs past its ends: the wall no longer bounds the floor there.

ab-model-room-unenclosed = The room "{ $name }" ({ $number }) is not inside a closed loop of walls: it has no area until its walls close.
ab-model-room-redundant = The room "{ $name }" ({ $number }) shares its region with a room that has a lower number, which keeps the region: this one has no area until the other is removed or this one is moved.
ab-model-room-number-duplicate = The number { $number } of the room "{ $name }" is used by another room on the same storey.
ab-model-wall-overlap = "{ $name }" and "{ $other }" lie on top of each other. Rooms and floors treat them as one wall; delete one of them.
ab-model-stair-no-top = The stair "{ $name }" has no level above its base to arrive at. Add a storey above or choose a top level.
ab-model-stair-risers = The stair "{ $name }" would have { $count } risers; it needs at least { $least } and at most { $most }. Change the highest riser or the levels.
ab-model-stair-malformed = The stair "{ $name }" has a record that cannot be read.
ab-model-stair-stride = The stair "{ $name }" has a stride (twice the riser plus the tread) of { $stride } m, outside { $low }–{ $high } m: it will be uncomfortable to walk.
ab-model-stair-opening-uncut = The shaft opening of the stair "{ $name }" reaches the floor "{ $floor }" but cannot be cut out of it.
ab-model-stair-overlap = The stairs "{ $name }" and "{ $other }" overlap in plan. Move one of them.

ab-model-type-layer-count = A type has between 1 and { $most } layers; this one has { $count }. Add a layer or remove some.
ab-model-type-layer-thickness = Layer { $layer } needs a thickness above 0 and at most { $most } m. Only a membrane has no thickness.
ab-model-type-membrane-thickness = Layer { $layer } is a membrane, which has no thickness. Set its thickness to 0 or give it another function.
ab-model-type-core = The core needs at least one layer: tick the Core column of one or more layers that follow one another.
ab-model-type-total = The layers add up to { $total } mm; the total must be between { $least } mm and { $most } mm.
ab-model-type-mismatch = "{ $name }" does not match its type in { $field }. That value comes from the type: edit the type or choose another one.
ab-model-type-operation = The type "{ $name }" cannot operate as { $operation }: a door swings with one or two leaves, slides, folds or pivots, and a window is fixed, casement, awning, hopper, sliding, folding or pivoting.
ab-model-pinned = "{ $name }" is pinned. Unpin it (UP) to change it.
ab-model-roof-malformed = The roof "{ $name }" cannot be read: it needs 3 to 256 readable edges.
ab-model-roof-footprint = The footprint of the roof "{ $name }" is not a simple loop: it crosses or touches itself, or has an edge shorter than a millimeter. Redraw it or move the walls it follows.
ab-model-roof-outline = With its overhangs, the outline of the roof "{ $name }" crosses or touches itself. Make the overhangs smaller there.
ab-model-roof-no-slope = No edge of the roof "{ $name }" defines a slope. Give at least one edge a slope.
ab-model-roof-collinear-slopes = Two neighboring edges of the roof "{ $name }" lie on one line near ({ $x }, { $y }) with different slopes. Give them the same slope or remove the point between them.
ab-model-roof-unclosed = No continuous surface covers the roof "{ $name }" near ({ $x }, { $y }): that part is enclosed only by edges without slope, or an edge without slope meets an inward corner. Give that edge a slope.
ab-model-roof-degenerate = The surface of the roof "{ $name }" could not be computed reliably near ({ $x }, { $y }). Remove very short or nearly parallel edges there.
ab-model-roof-cut-conflict = The eave cut of the roof "{ $name }" leaves a step near ({ $x }, { $y }): neighboring eaves with a two-cut end must end at the same height. Give them the same overhang and slope, or use a plumb or square cut.
ab-model-wall-attach-failed = The wall "{ $name }" cannot follow the underside of "{ $target }": part of it is outside it, or the underside comes down to the wall's base. It keeps its own top until that changes.
ab-model-wall-attach-target = The wall "{ $name }" can attach its top only to a roof or a floor of its building.
ab-model-wall-shape-invalid = The wall "{ $name }" has a shape that makes no solid: the inner face of an arc wall needs a radius of at least 5 cm, a leaning wall must keep a thickness at its top, and an arc wall cannot lean.
ab-model-wall-profile-invalid = The profile of the wall "{ $name }" is not usable: every loop needs three points or more and no crossing edges, the outline must lie inside the wall's rectangle, and the openings inside the outline.
ab-model-wall-profile-inserts = The profile would leave { $count } door or window openings of the wall "{ $name }" outside the wall: { $inserts }.
ab-model-wall-shape-combination = The wall "{ $name }" cannot combine { $first } with { $second }.
ab-model-wall-band-invalid = A band of the wall "{ $name }" does not fit it: its range must lie within the wall and its width and depth must be positive numbers.
ab-model-wall-stack-invalid = The stacked wall type "{ $name }" cannot be made: { $reason ->
    [count] it needs from two to sixteen segments.
    [variable] exactly one segment must have a variable height.
    [kind] a segment must be a basic wall type that is not itself stacked.
    [thickness] every segment must have the same total thickness.
    *[other] a segment is not usable.
}
ab-model-ceiling-malformed = The ceiling "{ $name }" has no usable boundary: each loop needs at least three points inside the allowed range, and its edges must be readable.
ab-model-ceiling-boundary = The boundary of the ceiling "{ $name }" is not usable: a loop crosses or touches itself, an edge is shorter than a millimeter, or the area is out of range. Redraw it.
ab-model-ceiling-edge-unsupported = An edge of the ceiling "{ $name }" follows the wall "{ $wall }" but runs past its ends: the wall no longer bounds the ceiling there.
ab-model-opening-footprint = The footprint of "{ $name }" is not usable: it needs at least three points, must not cross itself and must have an area.
ab-model-opening-outside-host = The opening "{ $name }" reaches outside "{ $host }", which hosts it: the part outside cuts nothing.
ab-model-opening-roof-uncut = The shafts and openings of "{ $name }" could not be cut out of it: move or reshape them so that they leave the roof in one piece.
ab-model-sheet-viewport-outside = The drawing of "{ $name }" reaches over the frame of sheet { $sheet }: move it, crop the view or choose a smaller scale.
ab-model-floor-slope = The slope of the floor "{ $name }" is steeper than 85°. Give it a lower slope, a longer arrow or a smaller end height.
ab-model-ceiling-slope = The slope of the ceiling "{ $name }" is steeper than 85°. Give it a lower slope, a longer arrow or a smaller end height.
ab-model-ceiling-range = The underside of the ceiling "{ $name }" leaves the height of its storey: it would lie below the level or above the level over it. Move the slope arrow or lower the slope.
ab-model-ceiling-range-element = The underside of the ceiling "{ $name }" would pass through "{ $over }" above it. Lower the ceiling or the slope.

ab-model-view-range = The range of the plan view "{ $name }" is out of order: the view depth must not be above the bottom, the bottom must be below the cut height and the top above it.
ab-model-graphics-invalid = "{ $name }" is not valid: a view filter names at least one category and has a rule that can be read, an object style names a category, and a color is written #rrggbb.
ab-model-floor-edge-profile = The edge element "{ $name }" needs at least one floor edge and a profile that is a simple loop of at least three points.
ab-model-floor-edge-orphan = The edge element "{ $name }" names { $count } edge(s) that its floor no longer has. Select the edges again or delete the element.
ab-model-roof-extrusion-profile = The profile of the roof "{ $name }" needs at least two points, no segment of no length and every point within range.
ab-model-roof-extrusion-section = The thickness of the roof "{ $name }" is too large for the bends of its profile: its section would cross itself. Give it a smaller thickness or a gentler profile.
ab-model-roof-extrusion-span = The extrusion of the roof "{ $name }" must run between 10 mm and 500 m.

ab-model-ramp-no-top = The ramp "{ $name }" has no level above its base to arrive at and no rise. Add a storey above, choose a top level or give a rise.
ab-model-ramp-malformed = The ramp "{ $name }" cannot be built: a width, length, landing, thickness, turn or slope is not valid, a turn does not fit its landing, or the sketch crosses itself.
ab-model-ramp-slope = The ramp "{ $name }" has a slope of { $slope } %, over the largest of its type, { $max } %. Lengthen the run or change the type.
ab-model-ramp-top = The ramp "{ $name }" ends { $off } mm off the elevation it was to reach: a run has a slope of its own. Change that slope, or the rise.
ab-model-railing-malformed = The railing "{ $name }" cannot be built: its path needs two different points, and a host must still exist.
ab-model-railing-gap = The railing "{ $name }" has an opening of { $gap } mm between balusters, over { $max } mm. Use a smaller baluster spacing.
ab-model-location-distant = { $count } elements lie up to { $distance } m from the internal origin, beyond the precision distance of { $limit } m, where drawing and picking lose precision. Place the model relative to the survey point (Recenter Model) or raise the precision distance.
ab-model-railing-balusters = The railing "{ $name }" would need more than { $max } balusters, so it has none: they are left out. Widen the baluster spacing of its type or shorten the railing.
ab-model-datum-degenerate = The datum "{ $name }" has no usable line or plane: a grid or reference plane must be at least a millimeter long and a work plane needs its datum or three points that are not on one line.
ab-model-datum-label-duplicate = The label "{ $name }" is used by { $count } grids of the building. Rename one of them.
ab-model-location-setback = On the parcel "{ $name }", { $count } walls reach over the setback.
ab-model-curtain-rule = A curtain wall type has a grid rule that cannot lay out lines: the value must be a positive number, a fixed number at most 150, an angle at most 60 degrees either way, and the two directions must not end up nearly parallel.
ab-model-curtain-panel = The system panel of a curtain wall type is glazed, solid or empty. Give a cell a door or a window as a panel of that cell.
ab-model-curtain-mullion = A curtain wall type has a mullion or panel without a usable size: the width and depth must be positive and within bounds.
ab-model-curtain-limit = The curtain wall "{ $name }" holds more grid edits or panel overrides than a wall can.
ab-model-curtain-insert = The curtain wall "{ $name }" hosts a door, window or opening. Give a cell of the wall a door or window panel instead.
ab-model-curtain-cell-shape = The removed grid segments of the curtain wall "{ $name }" leave a cell that is not a rectangle. Remove the whole segment between two cells.
ab-model-curtain-not-curtain = "{ $name }" is not a curtain wall.
ab-model-curtain-unknown = "{ $name }" is not a grid line, cell or type of this curtain wall.
ab-model-elevator-invalid = The elevator "{ $name }" has a size out of range, or its door is wider than its shaft.
ab-model-dormer-invalid = The dormer "{ $name }" has a size out of range, or its walls cannot stand on the roof: check the width, the depth and the wall height.
ab-model-skylight-invalid = The skylight "{ $name }" must lie on one plane of the roof: move it away from the ridge, the hips and the eaves, or make it smaller.
ab-model-roof-edge-profile = The roof edge element "{ $name }" needs at least one sloped roof edge and a profile that is a simple loop of at least three points.
ab-model-roof-edge-orphan = The roof edge element "{ $name }" names { $count } edge(s) that its roof no longer has or that define no slope. Select the edges again or delete the element.
ab-model-stair-headroom = The stair "{ $name }" has { $clear } m of clear height at ({ $x }, { $y }) m, below the { $least } m it needs; "{ $by }" is in the way.
ab-model-project-info-invalid = The project information "{ $field }" is not valid. Write an issue date as YYYY-MM-DD and a year of construction with four digits.
ab-model-param-identifier-invalid = "{ $identifier }" cannot name a value in formulas: use ASCII letters, digits and "_", starting with a letter or "_", and not a function, unit, "true" or "false".
ab-model-param-identifier-taken = Another parameter or variable already uses the formula identifier "{ $identifier }".
ab-model-param-value-invalid = The value of "{ $parameter }" does not fit its data type.
ab-model-param-cycle = These formulas read each other in a cycle: { $cycle }. Change one of them.
ab-model-param-rule = The value of "{ $parameter }" on "{ $object }" breaks its rule ({ $rule }).
ab-model-param-too-many = A document holds at most { $limit } variables and { $limit } project parameters.
ab-model-param-category = "{ $parameter }" does not apply to this object or category.
ab-family-invalid = The family definition is invalid ({ $part }: { $reason }).
ab-family-limit-exceeded = The family passes a limit ({ $limit }).
ab-family-text-invalid = The family text is malformed at line { $line } ({ $reason }).
ab-family-form-failed = { $form ->
        [none] It
       *[other] The form "{ $form }"
    } cannot be built ({ $reason ->
        [outline] an outline is not closed, crosses itself or is empty
        [open] an outline is not closed
        [path] the path is missing, turns back on itself or bends more sharply than its section allows
        [crosses] the shape would cross itself
        [section] the section is not a closed outline
        [axis] the line it is turned about goes through the outline or has no direction
        [no_material] nothing is left of it
        [taper] the end is too small or too large
        [twist] the twist is too large
        [rise] a closed path cannot climb
        [value] a number is out of its range
        [count] there are too many copies
        [too_large] it has too many faces
        [face] there is no flat face at that place
        [plane] the work plane is seen from its edge here
        [joined] select two or more solids
        [spares] select a void and click a solid
        [part] select one form that has it
        [frame] the points say no motion
       *[other] { $reason }
    }).
ab-family-plane-invalid = The reference plane "{ $plane }" does not evaluate to a position.
ab-family-type-unknown = The family has no type named "{ $type }".
ab-family-test-failed = The test case "{ $test }" failed ({ $reason }).
ab-family-functions-newer = The family needs function set { $version }, which is newer than this version of the product has.
ab-family-checksum-mismatch = The checksum of the family "{ $family }" does not match its text.
ab-family-dependency-missing = The package needs "{ $name }", which is not available.
ab-family-package-invalid = The family package is malformed or incomplete ({ $reason }).
ab-family-family-conflict = The family "{ $family }" is loaded already at this version with another checksum.
ab-family-mapping-required = The update removes or retypes parameters ({ $parameters }); map them to continue.
ab-family-version-invalid = The version { $version } is not allowed here ({ $reason }).
ab-family-evaluation-failed = The family instance "{ $instance }" would not evaluate ({ $reason }).
ab-model-group-definition-missing = The group instance has no group definition.
ab-model-group-levels-unmapped = Each level of the group must be mapped to a storey of the same building.
ab-model-group-member-unknown = The group instance excludes an element the group does not have.
ab-model-group-member-direct = An element of the group definition "{ $name }" cannot be changed directly. Edit an instance of the group and use "Edit group", or separate the instance.
ab-health-reference-dangling = The "{ $field }" reference of "{ $name }" names { $target }, which this document does not hold. Clear the reference to repair the document.
ab-health-type-unknown = "{ $name }" is of the type "{ $type }", which this application does not know. Its content is kept unread.
ab-health-schema-unknown = "{ $name }" was written with version { $version } of "{ $type }", which this application does not know. Its content is kept unread.
ab-health-schema-ahead = "{ $name }" was written with a newer version of "{ $type }" (version { $version }). This application reads the fields it knows and keeps the rest.
ab-model-annotation-orphaned = A { $kind } in the view "{ $view }" is orphaned: the element it was anchored to is gone. Reattach it or delete it.
ab-model-sheet-item-invalid = A sheet item needs what it shows: a schedule item a schedule, a scale bar a viewport of the same sheet.
ab-model-viewport-view-kind = A viewport shows a plan view, a section, an elevation or a 3D view.
ab-model-view-on-two-sheets = This view is already placed on a sheet. A view appears in one viewport only.
ab-model-schedule-field-unknown = The schedule has no field "{ $field }". Choose a field of its category, or give a calculated field a new key made of letters, digits and underscores.
ab-model-schedule-field-duplicate = The schedule shows the field "{ $field }" twice.
ab-model-schedule-formula-invalid = The calculated field "{ $field }" must give a number, a text or a truth value.
ab-model-schedule-too-large = The schedule has more fields or sort keys than a schedule can hold.
ab-model-structure-invalid = "{ $name }" has a size out of range, no section, or a top that is not above its base.
ab-model-run-invalid = The run is not valid: it needs at least two different points, sizes within range, and a system that carries what the run carries.
ab-model-separation-short = A room separation line must be at least 5 cm long.
ab-model-terrain-invalid = The terrain points do not make a surface: at least three are needed, not on one line.
ab-model-boundary-invalid = The boundary crosses itself or encloses nothing.
ab-model-piles-outside-cap = The piles of "{ $name }" reach past the pile cap. Make the cap larger, or use fewer or closer piles.
ab-model-element-overlap = "{ $name }" and "{ $other }" lie on top of each other. Delete one of them.
ab-model-column-exists = "{ $name }" already stands at this point.
ab-model-graph-unreadable = The text is not a node graph that this version reads.
ab-model-graph-loop = These nodes would need each other's result.
ab-model-graph-input = The input “{ $name }” needs another value.
ab-model-graph-waits = Waits for the node before it.
ab-model-graph-too-many = The graph makes too many values; at most { $max }.
ab-model-graph-kind = This version does not have this kind of node.
ab-model-dimension-not-kept = A locked or equal dimension in the view "{ $view }" no longer has its lengths. Select it and choose Restore in the properties.
