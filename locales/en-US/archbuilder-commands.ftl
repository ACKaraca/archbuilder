# Messages of archbuilder-commands: its error codes and the labels of its commands
# (crates/archbuilder-commands/src/error.rs and structure.rs).

ab-cmd-export-over-project = “{ $file }” is an ArchBuilder project. An export does not replace a project; choose another file name.
ab-cmd-document-not-empty = A project cannot be created in a document that already has one.
ab-cmd-kind-mismatch = The object is not the kind of object this command works on.
ab-cmd-no-building = The document has no building to put a storey in.
ab-cmd-set-no-body = The set "{ $set }" holds nothing that can be drawn. Add walls, beams or other parts to it.
ab-cmd-no-runs = There is no duct, pipe or cable tray to draw. Draw one first, or select some.
ab-cmd-nothing-to-number = There is nothing of this kind to number here.
ab-cmd-element-renumber-label = Renumber
ab-cmd-element-renumber-description = Numbers rooms, doors, columns and other elements in the order they lie in the plan or along a line, after a pattern.
ab-cmd-project-set-targets-label = Limits and Program
ab-cmd-project-set-targets-description = Sets the plot, the limits of coverage, floor area and storeys, what counts, and the room program.
ab-cmd-model-ratios-label = Site Coverage and Floor Area Ratio
ab-cmd-model-ratios-description = Reports the footprint and the counted floor area over the plot, with the areas of storeys and departments.
ab-cmd-model-program-label = Room Program Check
ab-cmd-model-program-description = Compares the rooms of the model with the room program: number, size and what they are beside.
ab-cmd-run-draw-parts-label = Fabrication Drawings
ab-cmd-run-draw-parts-description = Draws the selected ducts, pipes and trays, or all of them, for the shop: a sheet with their parts, marks and parts list, sheets with the flat patterns of the ducts, and the cut list of pipes and trays.
ab-cmd-set-draw-label = Draw Assembly
ab-cmd-set-draw-description = Makes a plan, an elevation, a section, a 3D view and a parts list of the selected elements or of a selection set, on a sheet of their own.
ab-cmd-accessory-no-room = The straight part of "{ $run }" is too short for this accessory. Place it on a longer part.
ab-cmd-delete-unfits = "{ $deleted }" cannot be deleted: "{ $name }" would no longer fit in the wall "{ $wall }", whose end changes without it (the opening must then lie between { $from } m and { $to } m along the wall). Move or delete "{ $name }" first.
ab-cmd-nothing-selected = Select objects first.
ab-cmd-field-unknown = The field "{ $field }" cannot be edited.
ab-cmd-value-invalid = The value does not fit the field.
ab-cmd-last-storey = The last storey of a building cannot be deleted. A building keeps at least one storey.
ab-cmd-storey-elevation-taken = The storey "{ $name }" is already at this elevation. Give this storey another elevation.
ab-cmd-element-identical = "{ $name }" is already there with the same outline, type and height. Nothing was added.

ab-cmd-project-new-label = New Project
ab-cmd-project-new-description = Creates a project with a site, a building and three storeys with their levels.
ab-cmd-storey-add-label = Add Storey
ab-cmd-storey-add-description = Adds a storey and its level to a building, above the highest level unless an elevation is given.
ab-cmd-storey-rename-label = Rename Storey
ab-cmd-storey-rename-description = Renames a storey and its level.
ab-cmd-storey-delete-label = Delete Storey
ab-cmd-storey-delete-description = Deletes a storey and its level.
ab-cmd-building-add-label = Add Building
ab-cmd-building-add-description = Adds a building to the site, with one storey at its base elevation.
ab-cmd-building-rename-label = Rename Building
ab-cmd-building-rename-description = Renames a building.
ab-cmd-level-set-elevation-label = Set Level Elevation
ab-cmd-level-set-elevation-description = Sets the elevation of a level, or of the level of a storey.
ab-cmd-object-rename-label = Rename
ab-cmd-object-rename-description = Renames a project, site, building, storey or level.
ab-cmd-object-select-label = Select
ab-cmd-object-select-description = Selects objects; the outline of a level selects its storey.
ab-cmd-property-set-label = Set Property
ab-cmd-property-set-description = Sets a field of objects of the spatial structure; the command of the property grid.

ab-cmd-storey-has-stair = The storey cannot be deleted because the stair "{ $name }" rises to it. Delete the stair or change its top level first.
ab-cmd-storey-has-walls = The storey cannot be deleted because walls or floors stand on it (count: { $count }). Delete them first.
ab-cmd-wall-end-same = The end point is the same as the start point. A wall needs a length.
ab-cmd-wall-create-label = Wall
ab-cmd-wall-create-description = Places a wall on a storey from a baseline of two points, with a thickness, a height above the storey's level and a location line.
ab-cmd-wall-create-arc-label = Curved Wall
ab-cmd-wall-create-arc-description = Draws walls as arcs: the start point, the end point and a point on the arc. The keyword Arc switches to straight walls.
ab-cmd-wall-delete-label = Delete Wall
ab-cmd-wall-delete-description = Deletes walls, the selected ones unless walls are named.
ab-cmd-wall-flip-label = Flip Wall
ab-cmd-wall-flip-description = Flips walls: the baseline is reversed, so the exterior side swaps; the location line stays.
ab-cmd-wall-set-arc-label = Curved Wall
ab-cmd-wall-set-arc-description = Makes walls arcs by a bulge or by a point on the arc, or straight again, and sets the radius, the angle or the arc length of a curved wall: the radius keeps both ends, the angle and the arc length keep the center and one end. The doors and windows keep their place along the wall.
ab-cmd-wall-set-lean-label = Slant and Taper
ab-cmd-wall-set-lean-description = Leans the faces of walls from the vertical: one angle for a slanted wall, two for a tapered one.
ab-cmd-wall-set-profile-label = Edit Wall Profile
ab-cmd-wall-set-profile-description = Replaces the rectangle of a wall's elevation with a sketched profile, with openings in it, or restores the rectangle.
ab-cmd-wall-set-bands-label = Wall Bands
ab-cmd-wall-set-bands-description = Sets the horizontal and vertical bands, projecting or recessed, on the faces of walls.
ab-cmd-wall-add-band-label = Wall Band
ab-cmd-wall-add-band-description = Adds a plinth, a cornice, a string course or a groove along a face of walls, or takes the bands off it.
ab-prompt-wall-band-kind = Wall band: what runs along the selected walls?
ab-prompt-wall-band-face = On which face?
ab-prompt-wall-band-position = Height of its lower edge above the base of the wall
ab-prompt-wall-band-height = Its height
ab-prompt-wall-band-depth = Its depth from the face
ab-keyword-wall-band-plinth = Plinth
ab-keyword-wall-band-cornice = Cornice
ab-keyword-wall-band-course = String course
ab-keyword-wall-band-groove = Groove
ab-keyword-wall-band-remove = Remove
ab-keyword-wall-band-exterior = Exterior
ab-keyword-wall-band-interior = Interior
ab-cmd-wall-stack-type-label = Stacked Wall Type
ab-cmd-wall-stack-type-description = Makes a wall type of basic wall types stacked from the base up at fixed heights with one variable segment. Assign it to walls like any wall type.
ab-cmd-wall-move-end-label = Move Wall End
ab-cmd-wall-move-end-description = Moves one end of a wall to a point; the other end stays and doors and windows keep their place along the wall, or the move is refused naming them. The walls that met the end stay and the corner opens, unless the corner is taken along.
ab-cmd-wall-set-length-label = Set Wall Length
ab-cmd-wall-set-length-description = Sets the length of a wall: one end stays and the other goes along the line of the wall, or along its circle for a curved wall. Only this wall changes.
ab-cmd-object-delete-label = Delete
ab-cmd-object-delete-description = Deletes the selected walls, or the selected storey when no wall is selected.

ab-prompt-wall-start = Wall on { $storey }: specify the start point (thickness { $thickness }, { $bound ->
        [level] top { $top }
       *[free] height { $height }
    }, line { $location ->
        [exterior] exterior face
        [interior] interior face
        [core_center] core center
        [core_exterior] core exterior face
        [core_interior] core interior face
       *[other] center
    }{ $join ->
        [false] , corners not joined
       *[other] { "" }
    }{ $flip ->
        [true] , flipped
       *[other] { "" }
    })
ab-prompt-wall-end = Wall on { $storey }: specify the next point, or press Enter to finish (thickness { $thickness }, { $bound ->
        [level] top { $top }
       *[free] height { $height }
    }, line { $location ->
        [exterior] exterior face
        [interior] interior face
        [core_center] core center
        [core_exterior] core exterior face
        [core_interior] core interior face
       *[other] center
    }{ $join ->
        [false] , corners not joined
       *[other] { "" }
    }{ $flip ->
        [true] , flipped
       *[other] { "" }
    })
ab-prompt-wall-thickness = Wall thickness (now { $thickness })
ab-prompt-wall-height = Wall height (now { $height })
ab-prompt-wall-location = Location line
ab-keyword-wall-thickness = Thickness
ab-keyword-wall-height = Height
ab-keyword-wall-location = Location line
ab-keyword-wall-flip = Flip
ab-keyword-wall-arc = Arc
ab-prompt-wall-through = Pick a point on the arc
ab-keyword-wall-top = Top level
ab-keyword-wall-done = Finish
ab-keyword-wall-close = Close
ab-keyword-wall-center = Center
ab-keyword-wall-exterior = Exterior face
ab-keyword-wall-interior = Interior face
ab-cmd-wall-join-style-label = Wall Join Style
ab-cmd-wall-join-style-description = Sets how one or both ends of walls join the walls they meet: automatic, butt, square or not joined.
ab-cmd-wall-disallow-join-label = Disallow Wall Join
ab-cmd-wall-disallow-join-description = Keeps wall ends square and out of any join; the walls may overlap there.
ab-cmd-wall-allow-join-label = Allow Wall Join
ab-cmd-wall-allow-join-description = Puts wall ends back into automatic joins.
ab-cmd-no-wall-selected = Point at a wall or select one first.
ab-cmd-no-insert-selected = Select a door or a window first.
ab-cmd-door-place-label = Door
ab-cmd-door-place-description = Places a door in a wall at a distance along it, with a width, a height, a hand and a facing.
ab-cmd-window-place-label = Window
ab-cmd-window-place-description = Places a window in a wall at a distance along it, with a width, a height, a sill height, a hand and a facing.
ab-cmd-insert-flip-hand-label = Flip Hand
ab-cmd-insert-flip-hand-description = Flips the hand of doors and windows: the hinge moves to the other side.
ab-cmd-insert-flip-facing-label = Flip Facing
ab-cmd-insert-flip-facing-description = Flips the facing of doors and windows: the leaf swings to the other side of the wall.
ab-prompt-door-place = Door on { $wall }: click a wall or type a distance ({ $width } x { $height })
ab-prompt-window-place = Window on { $wall }: click a wall or type a distance ({ $width } x { $height })
ab-prompt-insert-width = Width (now { $width })
ab-prompt-insert-height = Height (now { $height })
ab-prompt-insert-sill = Sill height (now { $sill })
ab-keyword-insert-width = Width
ab-keyword-insert-height = Height
ab-keyword-insert-sill = Sill height
ab-keyword-insert-hand = Flip hand
ab-keyword-insert-facing = Flip facing
ab-cmd-floor-arcs-unsupported = The floor { $name } has arc edges, which this command cannot keep. Make its edges straight, or edit its boundary instead.
ab-cmd-floor-no-loop = These walls do not make a closed outline. Pick walls that meet end to end around the area, or click inside a closed loop of walls.
ab-cmd-floor-walls-parallel = Two walls that follow each other in the outline are parallel and do not meet. Pick walls that meet at corners.
ab-cmd-no-floor-selected = No floor is named or selected. Select a floor first.
ab-cmd-floor-too-big = A floor takes at most { $loops } loops and { $points } points in all.
ab-cmd-floor-create-label = Floor
ab-cmd-floor-create-description = Creates a floor slab on a storey, from picked walls (edges follow the wall faces) or from a sketched boundary, with a thickness and an offset of its top from the storey's level.
ab-cmd-floor-edit-boundary-label = Edit boundary
ab-cmd-floor-edit-boundary-description = Replaces the outline and the openings of a floor, with arcs and the walls its edges follow, in one step.
ab-cmd-floor-add-hole-label = Floor hole
ab-cmd-floor-add-hole-description = Cuts a hole in a floor from a sketched closed boundary.
ab-prompt-floor-pick = Floor on { $storey }: click a wall, or click inside a closed loop of walls ({ $face ->
        [exterior] exterior face
       *[interior] interior face
    }, thickness { $thickness }, offset { $offset }). { $count } wall(s) picked; press Enter to finish.
ab-prompt-floor-start = Floor on { $storey }: specify the first point of the boundary (thickness { $thickness }, offset { $offset }).
ab-prompt-floor-next = Floor on { $storey }: specify the next point, or press Enter or choose Close to finish ({ $count } points, thickness { $thickness }, offset { $offset }).
ab-prompt-floor-hole-start = Hole in { $floor }: specify the first point of the hole.
ab-prompt-floor-hole-next = Hole in { $floor }: specify the next point, or press Enter or choose Close to finish ({ $count } points).
ab-prompt-floor-thickness = Floor thickness (now { $thickness })
ab-prompt-floor-offset = Top offset from the level (now { $offset })
ab-keyword-floor-thickness = Thickness
ab-keyword-floor-offset = Level offset
ab-keyword-floor-interior = Interior face
ab-keyword-floor-exterior = Exterior face
ab-keyword-floor-sketch = Sketch
ab-keyword-floor-walls = Pick walls
ab-keyword-floor-done = Done
ab-keyword-floor-close = Close
ab-keyword-floor-undo = Undo point

ab-cmd-not-movable = Storeys and levels cannot be moved, copied, rotated or mirrored.
ab-cmd-insert-alone = A door or window alone can only slide along its wall. Turn or mirror its wall with it.
ab-cmd-mirror-axis = The two points of the mirror line must differ.
ab-cmd-foreign-mirror = Imported elements cannot be mirrored: their shape keeps its handedness. Nothing was changed.
ab-cmd-foreign-shape = The shape of an imported element could not be moved or copied. Nothing was changed.
ab-cmd-modify-move-label = Move
ab-cmd-modify-move-description = Moves the selected walls, floors, doors and windows; doors and windows follow their wall, and one alone slides along its wall.
ab-cmd-modify-copy-label = Copy
ab-cmd-modify-copy-description = Copies the selected walls (with their doors and windows) and floors by a displacement; copies get new names.
ab-cmd-modify-rotate-label = Rotate
ab-cmd-modify-rotate-description = Turns the selected objects about a base point by an angle, or from a reference angle to a new one.
ab-cmd-modify-mirror-label = Mirror
ab-cmd-modify-mirror-description = Mirrors the selected objects across a line, keeping or erasing the originals; mirrored doors and windows swap hand.
ab-prompt-modify-base = Specify base point or [Displacement]:
ab-prompt-modify-second-move = Specify second point or type a distance:
ab-prompt-modify-second-copy = Specify second point (Enter to finish):
ab-prompt-modify-displacement = Specify displacement (for example 12,0):
ab-prompt-rotate-base = Specify base point:
ab-prompt-rotate-angle = Specify rotation angle or [Reference]:
ab-prompt-rotate-reference = Specify reference angle:
ab-prompt-rotate-new = Specify new angle:
ab-prompt-mirror-first = Specify first point of mirror line:
ab-prompt-mirror-second = Specify second point of mirror line:
ab-prompt-mirror-erase = Erase the original objects? [Yes/No] <No>:
ab-keyword-modify-displacement = Displacement
ab-keyword-rotate-reference = Reference
ab-keyword-yes = Yes
ab-keyword-no = No
ab-prompt-modify-select = Select objects (each click adds, Ctrl+click takes out; window left to right, crossing right to left), then press Enter:
ab-cmd-select-before-points = Select the objects first (click or drag a window), then press Enter, before giving points.

ab-cmd-room-no-region = This point is not inside a closed loop of walls. Click inside walls that enclose an area.
ab-cmd-room-region-taken = This region already has a room.
ab-cmd-room-none-missing = Every enclosed region of this storey already has a room.
ab-cmd-room-region-unresolved = { $count } region(s) enclosed by walls have a boundary that cannot be resolved, so they have no room. Check the walls around them.
ab-cmd-room-region-sliver = This region has { $area } m², less than the least room area of { $least } m²: it is a sliver between walls and gets no room.
ab-cmd-room-only-slivers = Every region without a room is smaller than the least room area of { $least } m² ({ $count } slivers): no room was placed.
ab-cmd-room-label-far = The label of "{ $name }" would stand farther from its room than the storey is wide. Put it nearer.
ab-cmd-room-move-label-label = Move Room Label
ab-cmd-room-move-label-description = Puts the label of a room at a point, inside the room or beside it with a leader to the room, or back at the automatic place. The room itself, its boundary and its area do not change.
ab-cmd-room-place-label = Room
ab-cmd-room-place-description = Places a room on a storey at a point inside a region closed by walls. The boundary, area, perimeter and volume follow the walls; the room gets the next number of the storey.
ab-cmd-room-place-all-label = Place all rooms
ab-cmd-room-place-all-description = Places a room in every enclosed region of a storey that has none.
ab-prompt-room-place = Room on { $storey }: click inside a region closed by walls, Escape to finish.
ab-cmd-clipboard-paste-label = Paste
ab-cmd-clipboard-paste-description = Pastes copies of the clipboard objects (walls with their doors and windows, floors and rooms) at an insertion point or in place.
ab-cmd-clipboard-paste-storey-label = Paste to Storey
ab-cmd-clipboard-paste-storey-description = Pastes copies of the clipboard objects into another storey at the same plan position; elevations follow the storey.
ab-prompt-paste-point = Specify insertion point (Enter to paste in place):
ab-cmd-clipboard-empty = Nothing has been copied yet. Select walls, floors, doors, windows or rooms and copy them first.
ab-cmd-storey-not-selected = Select the target storey first (for example in the outliner), then paste to storey.
ab-cmd-shortcuts-invalid = The file is not a shortcut table, or it binds a key that is not two letters or a command that does not exist.
ab-cmd-object-not-found = No object has the id { $id }.
ab-cmd-stair-create-label = Stair
ab-cmd-stair-create-description = Creates a stair from a storey's level to the level above: straight, with an L or U turn over a landing or winders, or a spiral, with a width, a tread depth and a highest riser; the riser count and height follow from the levels.
ab-prompt-stair-start = Stair on { $storey } ({ $shape ->
    [l_turn] L turn to the { $turn ->
        [right] right
       *[left] left
    }
    [l_winder] L turn with winders to the { $turn ->
        [right] right
       *[left] left
    }
    [u_winder] U turn with winders to the { $turn ->
        [right] right
       *[left] left
    }
    [spiral] spiral to the { $turn ->
        [right] right
       *[left] left
    }
    [u_turn] U turn to the { $turn ->
        [right] right
       *[left] left
    }
   *[straight] straight
}, { $risers } risers of { $riser }, width { $width }, tread { $tread }): specify the start, the middle of the first riser, or an option.
ab-prompt-stair-direction = Stair ({ $risers } risers of { $riser }, width { $width }, tread { $tread }): specify the direction of the first run, or an option.
ab-prompt-stair-turn = Turn to which side, seen walking up?
ab-prompt-stair-width = Stair width (now { $width })
ab-prompt-stair-tread = Tread depth (now { $tread })
ab-keyword-stair-straight = Straight
ab-keyword-stair-l-turn = L turn
ab-keyword-stair-u-turn = U turn
ab-keyword-stair-l-winder = L turn with winders
ab-keyword-stair-u-winder = U turn with winders
ab-keyword-stair-spiral = Spiral
ab-keyword-stair-radius = Inner radius
ab-prompt-stair-radius = Radius of the inner edge (now { $radius })
ab-keyword-stair-left = Left
ab-keyword-stair-right = Right
ab-keyword-stair-width = Width
ab-keyword-stair-tread = Tread
ab-prompt-stair-turn-again = "{ $typed }" is not a side. Answer Left (l) or Right (r), or press Enter for the side shown.

ab-cmd-field-from-type = { $field } comes from the type. Edit the type, or choose another type for the selected objects.
ab-cmd-type-unknown = No type is named "{ $name }". Choose one of the types of this kind.
ab-cmd-type-in-use = The type "{ $name }" is used by { $count ->
        [one] one object
       *[other] { $count } objects
    }. Choose a type to replace it with, then delete it.
ab-cmd-type-last = "{ $name }" is the last type of its kind and cannot be deleted. Duplicate it first, or edit it.
ab-cmd-type-kind = The objects are not of the kind of that type. A wall takes a wall type, a floor a floor type, a door a door type and a window a window type.
ab-cmd-type-set-label = Edit Type
ab-cmd-type-set-description = Changes a type's name, layers, core, flags or size; every object of the type changes with it in one step.
ab-cmd-type-duplicate-label = Duplicate Type
ab-cmd-type-duplicate-description = Makes a copy of a type under a new name.
ab-cmd-type-delete-label = Delete Type
ab-cmd-type-delete-description = Deletes a type; the objects that use it get the replacement type.
ab-cmd-type-assign-label = Change Type
ab-cmd-type-assign-description = Gives the selected walls, floors, doors or windows another type of their kind.
ab-cmd-type-match-label = Match Type
ab-cmd-type-match-description = Gives the selected objects the type of a source object of the same kind.
ab-cmd-type-upgrade-label = Add Types
ab-cmd-type-upgrade-description = Gives every wall, floor, door and window without a type a type that matches its size, made when none matches.

ab-type-wall-generic = Generic 200
ab-type-wall-cavity = Exterior masonry cavity
ab-type-wall-partition = Interior partition 100
ab-type-floor-generic = Generic 200
ab-type-floor-slab = Concrete slab with screed and finish
ab-type-door-single = Single 900 × 2100
ab-type-door-double = Double 1500 × 2100
ab-type-window-large = Window 1200 × 1500
ab-type-window-small = Window 600 × 600
ab-type-wall-generated = Generic { $mm }
ab-type-floor-generated = Generic { $mm }
ab-type-roof-generic = Generic roof 300
ab-type-roof-rafters = Timber rafters with insulation and tiles
ab-type-roof-generated = Roof { $mm }
ab-material-roof-tiles = Roof tiles
ab-material-battens = Timber battens
ab-material-roof-underlay = Roof underlay
ab-material-rafters-insulation = Timber rafters with insulation
ab-type-door-generated = Door { $width } × { $height }
ab-type-window-generated = Window { $width } × { $height }
ab-type-copy-name = { $name } ({ $n })
ab-material-generic = Generic
ab-material-brick = Brick
ab-material-air = Air gap
ab-material-insulation = Insulation
ab-material-vapor-barrier = Vapor barrier
ab-material-concrete-block = Concrete block
ab-material-plaster = Plaster
ab-material-gypsum-board = Gypsum board
ab-material-steel-stud = Steel studs
ab-material-floor-finish = Floor finish
ab-material-screed = Screed
ab-material-separation-layer = Separation layer
ab-material-concrete = Concrete
ab-keyword-wall-core-center = Core center
ab-keyword-wall-core-exterior = Core exterior face
ab-keyword-wall-core-interior = Core interior face
ab-type-door-sliding = Sliding 1800 × 2100
ab-type-window-sliding = Sliding window 1800 × 1200

## Align, offset, trim, split, merge, arrays, pin

ab-cmd-modify-align-label = Align
ab-cmd-modify-align-description = Turns and moves an element so the picked line of it lies on a reference line: a wall face or center line, or a floor edge. Walls keep their joins and their doors and windows follow.
ab-cmd-modify-offset-label = Offset
ab-cmd-modify-offset-description = Moves or copies the selected walls and floor boundaries across by a distance, toward the side of the picked point. Walls joined end to end move as a chain.
ab-cmd-modify-trim-label = Trim to corner
ab-cmd-modify-trim-description = Trims or extends two walls so they meet in a clean corner; the picked part of each stays.
ab-cmd-modify-trim-to-label = Trim to boundary
ab-cmd-modify-trim-to-description = Trims or extends one wall at a time to a picked boundary line; the picked part stays.
ab-cmd-modify-trim-many-label = Trim several to boundary
ab-cmd-modify-trim-many-description = Trims or extends several walls to a picked boundary line at once; Enter ends the picks.
ab-cmd-wall-split-label = Split wall
ab-cmd-wall-split-description = Splits a wall in two at a point, or at a distance from its nearest end, with an optional gap. Doors and windows go to the piece that holds them.
ab-cmd-wall-merge-label = Merge walls
ab-cmd-wall-merge-description = Merges two collinear walls that touch end to end, of the same type and height, into one; their doors and windows move with them.
ab-cmd-modify-array-label = Linear array
ab-cmd-modify-array-description = Makes independent copies of the selection in a row, by a spacing or by the distance to the last copy.
ab-cmd-modify-array-radial-label = Radial array
ab-cmd-modify-array-radial-description = Makes independent copies of the selection around a center, over an angle.
ab-cmd-element-pin-label = Pin
ab-cmd-element-pin-description = Pins the selected elements: commands that would move, reshape or delete them refuse.
ab-cmd-element-unpin-label = Unpin
ab-cmd-element-unpin-description = Unpins the selected elements.

ab-prompt-align-reference = Pick the reference line (a wall face or center line, or a floor edge):
ab-prompt-align-target = Pick the line to align to it:
ab-prompt-offset-distance = Type the offset distance, or pick the point to offset to, or [Copy/Move]:
ab-prompt-offset-side = Pick the side to offset toward:
ab-keyword-offset-copy = Copy
ab-keyword-offset-move = Move
ab-prompt-trim-first = Pick the first wall on the part to keep:
ab-prompt-trim-other = Pick the second wall on the part to keep:
ab-prompt-trim-boundary = Pick the boundary line:
ab-prompt-trim-target = Pick the wall to trim or extend, on the part to keep:
ab-prompt-trim-targets = Pick the walls to trim or extend, on the part to keep; Enter when done:
ab-keyword-done = Done
ab-prompt-split-point = Pick the point on a wall to split it, or type a distance from its end, or [Gap]:
ab-prompt-split-end = Pick the wall near the end to measure from:
ab-prompt-split-gap = Type the width of the gap between the pieces:
ab-keyword-split-gap = Gap
ab-prompt-merge-first = Pick the wall that stays:
ab-prompt-merge-other = Pick the wall to merge into it:
ab-prompt-array-count = Type the number of items, the original included:
ab-prompt-array-base = Pick the base point:
ab-prompt-array-second = Pick where the second item goes, or [Last]:
ab-prompt-array-last = Pick where the last item goes, or [Spacing]:
ab-keyword-array-last = Last
ab-keyword-array-spacing = Spacing
ab-prompt-array-center = Pick the center:
ab-prompt-array-angle = Type the angle the items cover, or pick a direction (Enter for a full turn):

ab-cmd-no-wall-at = No wall at that point. Pick on a wall.
ab-cmd-arc-wall-unsupported = This edit works on straight walls only; the wall "{ $name }" is an arc. Make it straight first, or move, rotate, mirror or copy it instead.
ab-cmd-no-line-at = No wall face, wall center line or floor edge at that point. Pick closer to one.
ab-cmd-nothing-to-pick = Nothing to pick at that point. Pick closer to { $faces ->
    [yes] a wall face, floor edge, mass or column
   *[no] a wall, floor edge, grid line, reference plane or room separation line
}.
ab-cmd-wall-there = A wall already stands there.
ab-cmd-parallel = The two lines are parallel and never meet.
ab-cmd-same-wall = The same wall was picked twice. Pick another one.
ab-cmd-fixed-elsewhere = The wall to keep as it is must be one of the two walls.
ab-cmd-body-join-label = Join Bodies
ab-cmd-body-join-description = Joins two bodies that touch (walls, columns, beams, floors): they read and count as one, and the one with priority runs through the other.
ab-cmd-body-separate-label = Separate Bodies
ab-cmd-body-separate-description = Separates two joined bodies. The pair is remembered as left apart, so its overlap is not asked about again.
ab-cmd-body-leave-label = Leave Overlap
ab-cmd-body-leave-description = Leaves two overlapping bodies as they are and does not ask about the pair again.
ab-cmd-body-swap-priority-label = Swap Join Priority
ab-cmd-body-swap-priority-description = Swaps which of two joined bodies runs through the other.
ab-cmd-body-cut-label = Cut Body
ab-cmd-body-cut-description = Removes the space of the second body from the first in every view, in the quantities and in exchange files.
ab-cmd-body-remove-cut-label = Remove Cut
ab-cmd-body-remove-cut-description = Removes the cut of the first body by the second; the body is whole again.
ab-cmd-body-list-label = List Joins and Overlaps
ab-cmd-body-list-description = Lists the joins (also the inactive ones and the pairs left apart), the cuts, and the bodies that overlap without a join.
ab-cmd-body-pair = Name two different walls, columns, beams, floors or roofs, or select exactly two of them.
ab-cmd-bodies-apart = "{ $name }" and "{ $other }" do not touch, so one cannot be joined to the other or cut by it.
ab-cmd-body-fixed = "{ $name }" cannot give space to "{ $other }": a leaning wall, a wall with a profile, a sloped floor and a beam that is sloped, turned or not rectangular give none; a floor and a roof give way only to a column or a beam that passes through them; a roof takes none.
ab-cmd-body-ring = "{ $name }" and "{ $other }" would close a ring of bodies that take space from each other. Separate one pair of the ring first, or swap its priority.
ab-cmd-body-divides = "{ $other }" would leave "{ $name }" in two pieces, together with the bodies that pass through it already: a floor stays one piece. Shorten "{ $other }", or draw two floors.
ab-cmd-not-joined = These two bodies have no such join or cut.
ab-cmd-wall-corner-label = Wall Corner
ab-cmd-wall-corner-description = Sets how the walls whose ends meet at a point join there: by position in the list of arrangements, or stepped to the next or the previous one. Only the ends at that corner change.
ab-cmd-wall-corner-list-label = List Corner Arrangements
ab-cmd-wall-corner-list-description = Lists the ways the walls at a corner can join (mitered, one stopped at the other, one left out, not joined), without repeats, and which one the corner has.
ab-cmd-no-corner-at = No two wall ends meet there. Pick the point where the walls meet.
ab-cmd-face-region-label = Face Region
ab-cmd-face-region-description = Makes a region on a face of a wall or floor: a closed outline in the coordinates of the face, or the whole face, with or without a material. The element and its type do not change.
ab-cmd-face-split-label = Split Face
ab-cmd-face-split-description = Divides a face in two regions by a line over its full width (at a height) or over its full height (at a distance).
ab-cmd-face-paint-label = Paint Face
ab-cmd-face-paint-description = Gives a region of a face, or a whole face, a material of its own. Openings are not painted; the painted area is counted for that material.
ab-cmd-face-clear-label = Clear Face Material
ab-cmd-face-clear-description = Takes the material of a region away. The region still divides the face.
ab-cmd-face-set-outline-label = Edit Region Outline
ab-cmd-face-set-outline-description = Replaces the outline of a region of a face; without an outline the region is the whole face.
ab-cmd-face-remove-label = Remove Face Region
ab-cmd-face-remove-description = Removes a region of a face.
ab-cmd-face-takeoff-label = Face Areas
ab-cmd-face-takeoff-description = Lists the faces of an element with their net area, the area of each region, the painted area and what remains of the finish; a region that is not visible now is listed as hidden.
ab-cmd-face-outline = The outline of a region needs at least three points that make a closed shape without crossing itself.
ab-cmd-would-cut = "{ $name }" would be cut.
ab-cmd-would-overlap = "{ $name }" would run into "{ $other }".
ab-cmd-corner-apart = "{ $name }" and "{ $other }" cannot keep their corner: the end of each curved wall stays on its own circle. Drag one of them alone.
ab-cmd-arc-sweep = The angle of a curved wall stays between 1° and 337°.
ab-cmd-arc-radius = The radius must be at least half the distance between the ends of the wall.
ab-cmd-not-an-arc = This wall is straight. Give it an arc first.
ab-cmd-split-end = Splitting "{ $name }" there would leave a piece too short. Pick farther from its ends.
ab-cmd-split-insert = "{ $name }" lies across the split point of "{ $wall }". Split beside it, or move it first.
ab-cmd-merge-refused = "{ $name }" and "{ $other }" cannot merge: they must be collinear, touch end to end and have the same type, height, base, top and location line.
ab-cmd-array-insert = "{ $name }" can only be arrayed along its own wall.
ab-cmd-nothing-to-offset = Select walls or floors to offset, and pick a side away from their lines.
ab-cmd-roof-create-label = Roof
ab-cmd-roof-create-description = Creates a roof by footprint on a storey, from picked walls (edges follow the wall faces) or from a sketched outline. Each edge either slopes at its own angle or is a gable, and has an overhang.
ab-cmd-roof-set-edge-label = Roof edges
ab-cmd-roof-set-edge-description = Sets whether roof edges slope, their slope and their overhang.
ab-cmd-roof-move-vertex-label = Move roof point
ab-cmd-roof-move-vertex-description = Moves a point of a roof's footprint; the two edges at it stop following walls.
ab-cmd-roof-move-edge-label = Move roof edge
ab-cmd-roof-move-edge-description = Moves an edge of a roof's footprint outward or inward; an edge that follows a wall keeps following it at a new offset.
ab-cmd-wall-attach-top-label = Attach top
ab-cmd-wall-attach-top-description = Attaches the top of the selected walls to the roof or floor above them, so the top follows its underside, including gable ends and hips.
ab-cmd-wall-detach-top-label = Detach top
ab-cmd-wall-detach-top-description = Detaches the top of the selected walls from a roof or floor; each wall gets back the top it had before.
ab-cmd-no-roof-selected = No roof is named or selected. Select a roof first.
ab-cmd-roof-edge-index = The roof has no edge or point with that number.
ab-cmd-no-attach-target = No roof or floor is above the wall "{ $name }". Place a roof over it, or name the roof or floor to attach to.
ab-cmd-attach-target-kind = A wall top can attach only to a roof or a floor.
ab-prompt-roof-pick = Roof on { $storey }: click the walls in order around the area, or click inside a closed loop of walls, then choose Done (slope { $slope }, overhang { $overhang }).
ab-prompt-roof-start = Roof on { $storey }: specify the first point of the footprint (slope { $slope }, overhang { $overhang }).
ab-prompt-roof-next = Roof on { $storey }: specify the next point, or press Enter or choose Close to finish ({ $count } points, slope { $slope }, overhang { $overhang }).
ab-prompt-roof-slope = Slope of the edges (now { $slope }): an angle (30°), a percentage (58%) or a rise over a run (1:2); a bare number is in the project's slope unit
ab-prompt-roof-overhang = Overhang (now { $overhang })
ab-prompt-roof-base = Height of the eaves above the level
ab-keyword-roof-slope = Slope
ab-keyword-roof-overhang = Overhang
ab-keyword-roof-base = Eaves height
ab-cmd-slope-invalid = That slope cannot be used. Type a slope from { $low } to { $high }: an angle (30°), a percentage (58%) or a rise over a run (1:2).
ab-cmd-ceiling-create-label = Ceiling
ab-cmd-ceiling-create-description = Creates a ceiling on a storey from a click inside a room (its boundary is the room's region at the wall faces), from picked walls or from a sketched boundary with arcs, at a height above the storey's level and with an optional slope arrow.
ab-cmd-ceiling-slope-label = Ceiling slope
ab-cmd-ceiling-slope-description = Gives a ceiling a slope arrow: a start line, a direction, and a slope or an end height. A flat ceiling has none.
ab-cmd-shaft-create-label = Shaft
ab-cmd-shaft-create-description = Cuts a sketched footprint through every floor, roof and ceiling between a base and a top, each a level with an offset.
ab-cmd-vertical-opening-create-label = Vertical opening
ab-cmd-vertical-opening-create-description = Cuts a sketched opening in one floor, roof or ceiling, which hosts it.
ab-cmd-opening-place-label = Wall opening
ab-cmd-opening-place-description = Cuts a rectangular or arched opening in a wall at a distance along it, with a width, a height, a sill and a rise, without a door or window.
ab-cmd-no-ceiling-selected = No ceiling is named or selected. Select a ceiling first.
ab-cmd-no-host-selected = No floor, roof or ceiling is named or selected to host the opening. Select one first.
ab-prompt-ceiling-pick = Ceiling on { $storey }: click inside a room or a closed loop of walls, or on walls ({ $face ->
        [exterior] exterior face
       *[interior] interior face
    }, height { $offset }, thickness { $thickness }). { $count } wall(s) picked; press Enter to finish.
ab-prompt-ceiling-start = Ceiling on { $storey }: specify the first point of the boundary (height { $offset }, thickness { $thickness }).
ab-prompt-ceiling-next = Ceiling on { $storey }: specify the next point, or press Enter or choose Close to finish ({ $count } points, height { $offset }).
ab-prompt-ceiling-height = Height of the underside above the level (now { $offset })
ab-prompt-shaft-start = Shaft from { $storey }: specify the first point of the footprint.
ab-prompt-shaft-next = Shaft from { $storey }: specify the next point, or press Enter or choose Close to finish ({ $count } points).
ab-prompt-cut-start = Opening in { $floor }: specify the first point of the cut.
ab-prompt-cut-next = Opening in { $floor }: specify the next point, or press Enter or choose Close to finish ({ $count } points).
ab-prompt-opening-place = { $host ->
    [none] Wall opening
   *[some] Opening in { $wall }
}: click a wall or type a distance ({ $width } x { $height })
ab-prompt-opening-rise = Rise of the arch (0 for a rectangle)
ab-keyword-opening-rise = Arch rise
ab-type-ceiling-generic = Generic ceiling 20
ab-type-ceiling-grid = Suspended grid 600 x 600
ab-type-ceiling-generated = Ceiling { $mm }
ab-material-ceiling-board = Ceiling board
ab-material-ceiling-tile = Ceiling tile
ab-prompt-arc-mid = Arc: specify a point on the arc.
ab-prompt-arc-end = Arc: specify the end point of the arc.
ab-keyword-arc = Arc
ab-prompt-shaft-base = Base level (name)
ab-prompt-shaft-top = Top level (name)
ab-prompt-shaft-offset = Top offset from the top level
ab-keyword-shaft-base = Base level
ab-keyword-shaft-top = Top level
ab-keyword-shaft-offset = Top offset

ab-cmd-last-view = The last plan view of a storey cannot be deleted. A storey keeps at least one view.
ab-cmd-view-setting = The view setting "{ $name }" is not valid: a key is up to 64 letters, digits, dots, hyphens and underscores, a value up to 4096 bytes, a view up to 64 settings.
ab-cmd-view-controlled = The view takes "{ $field }" from its view template. Change the template, or free the view from it.
ab-cmd-view-duplicate-label = Duplicate Plan View
ab-cmd-view-duplicate-description = Copies a plan view with its range, scale, detail level, category flags and hidden elements, under a new name.
ab-cmd-view-rename-label = Rename Plan View
ab-cmd-view-rename-description = Renames a plan view; the name must be unused by the other views of its storey.
ab-cmd-view-delete-label = Delete Plan View
ab-cmd-view-delete-description = Deletes a plan view. The last view of a storey stays.
ab-cmd-view-hide-label = Hide in View
ab-cmd-view-hide-description = Hides elements in one plan view only; the model and the other views are unchanged.
ab-cmd-view-show-label = Show in View
ab-cmd-view-show-description = Shows elements hidden in a plan view again, or all of them when none is named.
ab-cmd-view-defaults-label = Make Default Plan Views
ab-cmd-view-defaults-description = Gives every storey without a plan view its default view.
ab-cmd-view-set-label = Change View Setting
ab-cmd-view-set-description = Sets one setting of a plan view; for a storey without a view, makes its view first.
ab-cmd-view-set-setting-label = Set Named View Setting
ab-cmd-view-set-setting-description = Sets or unsets one named setting of a view; for a storey without a view, makes its view first.
ab-cmd-view-override-label = Set Category Graphics
ab-cmd-view-override-description = Sets or removes the graphics of one category in a view or view template: visibility, color, line weight, halftone.
ab-cmd-view-filter-apply-label = Set View Filter
ab-cmd-view-filter-apply-description = Adds a filter to a view or view template with what it changes, moves it, or takes it off.
ab-cmd-filter-create-label = New View Filter
ab-cmd-filter-create-description = Makes a filter: the categories it looks at and the rule that picks elements.
ab-cmd-filter-set-label = Change View Filter
ab-cmd-filter-set-description = Changes the name, categories or rule of a view filter.
ab-cmd-filter-delete-label = Delete View Filter
ab-cmd-filter-delete-description = Deletes a view filter; views that used it lose it.
ab-cmd-template-create-label = New View Template
ab-cmd-template-create-description = Makes a view template, from the settings of a view when one is given.
ab-cmd-template-set-label = Change View Template
ab-cmd-template-set-description = Changes a view template or what it sets.
ab-cmd-template-apply-label = Apply View Template
ab-cmd-template-apply-description = Binds views to a view template, or frees them.
ab-cmd-template-delete-label = Delete View Template
ab-cmd-template-delete-description = Deletes a view template; its views keep their own settings.
ab-cmd-style-set-label = Set Object Style
ab-cmd-style-set-description = Sets the color and line weight of a category in every view.
ab-cmd-view-create-3d-label = New 3D View
ab-cmd-view-create-3d-description = Makes a saved 3D view with its own camera, visual style, section box and visibility.
ab-cmd-view-create-section-label = New Section
ab-cmd-view-create-section-description = Makes a section along a line in plan, looking to the left of its direction, with a far clip distance.
ab-cmd-view-set-line-label = Change Section Line
ab-cmd-view-set-line-description = Moves the ends, the steps and the far clip of a section or elevation.
ab-cmd-view-create-stepped-label = New Stepped Section
ab-cmd-view-create-stepped-description = Makes a section whose cut steps sideways between its points, looking to the left of its first leg.
ab-cmd-view-create-elevations-label = New Elevations
ab-cmd-view-create-elevations-description = Makes the four elevations of a building, one facing each side of its extent.
ab-cmd-view-set-camera-label = Save Camera to View
ab-cmd-view-set-camera-description = Stores a camera (eye, target, projection, field of view) in a 3D view.
ab-cmd-view-set-section-box-label = Section Box
ab-cmd-view-set-section-box-description = Switches the section box of a 3D view on or off and sets its corners; switched on without corners, it takes the extent of the walls.
ab-cmd-view-display-label = Set View Display
ab-cmd-view-display-description = Sets how a 3D view or a view template displays the model: visual style, edges, smooth lines, transparency of faces and silhouettes.
ab-cmd-view-presentation-label = Set Presentation
ab-cmd-view-presentation-description = Sets how a section or an elevation is drawn to be shown: shadows, far lines that fade and a heavy line around the building.
ab-cmd-view-displace-label = Move Elements in View
ab-cmd-view-displace-description = Draws elements away from their place in a 3D view; the model does not change.
ab-cmd-view-lines-label = Draw Lines Another Way
ab-cmd-view-lines-description = Hides single lines of a plan view, section or elevation, or draws them in another weight, color or line type; without a look they are drawn as usual again.

ab-cmd-set-create-label = Create Selection Set
ab-cmd-set-create-description = Saves a named selection set in the document: the given elements, else the selected ones.
ab-cmd-set-update-label = Change Selection Set
ab-cmd-set-update-description = Adds elements to a selection set or removes members from it.
ab-cmd-set-rename-label = Rename Selection Set
ab-cmd-set-rename-description = Renames a selection set; the name must be unused by the other sets.
ab-cmd-set-delete-label = Delete Selection Set
ab-cmd-set-delete-description = Deletes a selection set; its elements stay in the model.
ab-cmd-set-select-label = Select Set Members
ab-cmd-set-select-description = Selects the members of a selection set, replacing the selection or joining it.
ab-cmd-statistics-label = Model Statistics
ab-cmd-statistics-description = Reports element counts by kind, type and storey, and the number of views, selection sets and element types.
ab-cmd-schedule-label = Quantity Schedule
ab-cmd-schedule-description = Lists every element with the base quantities of the quantity rules: length, width, height, perimeter, net and gross area, net and gross volume.
ab-cmd-floor-slope-label = Floor slope
ab-cmd-floor-slope-description = Gives a floor a slope arrow: a start line, a direction, and a slope or an end height. A level floor has none.
ab-cmd-floor-slope-edge-label = Floor slope from an edge
ab-cmd-floor-slope-edge-description = Slopes a floor away from one of its boundary edges, which stays at the top offset.
ab-cmd-floor-slope-points-label = Floor slope by three points
ab-cmd-floor-slope-points-description = Slopes a floor so that its top passes through three given elevations.
ab-cmd-floor-edge-create-label = Floor edge
ab-cmd-floor-edge-create-description = Sweeps a profile along selected edges of a floor (slab edge, curb, nosing), mitered at corners and following the floor when its edges change.
ab-cmd-floor-edge-edit-label = Edit floor edge
ab-cmd-floor-edge-edit-description = Changes the profile or the edges of a floor edge.
ab-cmd-roof-extrusion-create-label = Roof by extrusion
ab-cmd-roof-extrusion-create-description = Creates a roof by extruding an open profile sketched in a vertical plane between a start and an end distance, with the layers of its type offset normal to the profile.
ab-cmd-vault-create-label = Vault
ab-cmd-vault-create-description = Makes a barrel vault: an arch over the width between two points, extruded along its length.
ab-cmd-dome-create-label = Dome
ab-cmd-dome-create-description = Makes a dome over a circle: a half arch turned about its middle.
ab-prompt-vault-from = Vault: click one side of the arch.
ab-prompt-vault-across = Click the other side: the width it spans.
ab-prompt-vault-to = Click how far the vault runs.
ab-prompt-vault-height = Height of the springing above the level
ab-prompt-vault-rise = Rise of the arch above the springing
ab-prompt-dome-center = Dome: click its middle.
ab-prompt-dome-edge = Click a point on its edge.
ab-cmd-roof-extrusion-edit-label = Edit roof by extrusion
ab-cmd-roof-extrusion-edit-description = Changes the plane, the profile or the extrusion distances of a roof by extrusion.
ab-cmd-railing-create-label = Railing
ab-cmd-railing-create-description = Creates a railing from a sketched path of lines and arcs, or hosted on a stair or ramp so that it follows its host. The type gives the height, top rail, balusters and posts; extensions at the ends and a continuing rail are set on the railing.
ab-cmd-railing-type-define-label = Railing Type
ab-cmd-railing-type-define-description = Creates a railing type, or edits the one named: height, top rail and baluster profiles, baluster spacing, post size, handrail height and corner join.
ab-cmd-ramp-create-label = Ramp
ab-cmd-ramp-create-description = Creates a ramp from a foot and the end of its run, with landings, a width, a thickness and a form; more runs follow the first, or a sketched boundary shapes it. The slope follows from the rise and the length; a slope over the largest of its type is a warning. Railings are made on the chosen sides, and a ramp that arrives at the level above cuts an opening in its floor.
ab-cmd-ramp-type-define-label = Ramp Type
ab-cmd-ramp-type-define-description = Creates a ramp type, or edits the one named: the largest slope and the thickness.
ab-cmd-ramp-set-run-label = Ramp Run
ab-cmd-ramp-set-run-description = Changes one run of a ramp: its length, its landing, its turn or its own slope, or removes it. A change of one run's slope moves the elevations of the runs after it and nothing before it.
ab-cmd-ramp-add-run-label = Add Ramp Run
ab-cmd-ramp-add-run-description = Adds a run after the last one of a ramp, turned at the middle of the landing before it, with its own length, landing and, if wanted, slope.
ab-cmd-ramp-move-end-label = Move Ramp End
ab-cmd-ramp-move-end-description = Moves the foot of a ramp (the end of its first run stays) or the end of its first sloped run (the foot stays), which turns and lengthens the run; the railings on it follow.
ab-cmd-railing-move-point-label = Move Railing Point
ab-cmd-railing-move-point-description = Moves one point of the path of a railing by path to a new place in plan; its height stays.
ab-prompt-railing-first = Railing: specify the first point of the path.
ab-prompt-railing-next = Railing ({ $count } points): specify the next point, or press Enter to finish.
ab-keyword-railing-done = Done
ab-prompt-ramp-start = Ramp: specify the foot of the sloped run.
ab-prompt-ramp-end = Ramp: specify the end of the sloped run.
ab-prompt-ramp-boundary = Ramp sketch ({ $count } points of the boundary): specify the next point, or press Enter to finish.
ab-keyword-ramp-sketch = Sketch
ab-cmd-no-work-plane = A work plane needs a level, a grid, a reference plane, a wall, a floor or a ceiling (name it or select it), or three points that are not on one line.
ab-cmd-no-line = Give the start and end points, or a wall whose baseline the line takes.
ab-cmd-grid-create-label = Grid
ab-cmd-grid-create-description = Draws a grid line, straight, an arc or several segments through a list of points, from two points, a wall's baseline or a chain of walls. The label follows the last one: 1, 2, 3 or A, B, C or A.1, A.2.
ab-cmd-reference-plane-create-label = Reference plane
ab-cmd-reference-plane-create-description = Makes a named vertical reference plane, bounded or not, with a strength of strong, weak or none that decides whether snapping finds it.
ab-cmd-work-plane-set-label = Work plane
ab-cmd-work-plane-set-description = Makes a level, grid, reference plane, a face of a wall, floor or ceiling, or three points the active work plane, and displays it.
ab-cmd-work-plane-show-label = Show work plane
ab-cmd-work-plane-show-description = Shows or hides the active work plane.
ab-cmd-datum-set-extent-label = Datum extent
ab-cmd-datum-set-extent-description = Sets the levels a grid reaches between and whether each end shows its head.
ab-cmd-datum-set-view-extent-label = Grid extent in views
ab-cmd-datum-set-view-extent-description = Pulls grid ends in or pushes them out and shows or hides their heads in chosen plan views only, or copies those overrides from one view to others; the grid itself does not change.
ab-prompt-section-start = Section: specify the start of the cut line.
ab-prompt-section-end = Section: specify the end of the cut line; the section looks to its left.
ab-prompt-grid-start = Grid: specify the start point.
ab-prompt-grid-end = Grid: specify the end point.
ab-prompt-reference-plane-start = Reference plane: specify the first point.
ab-prompt-reference-plane-end = Reference plane: specify the second point.
ab-type-wall-curtain = Curtain Wall
ab-type-wall-stacked = Stacked wall
ab-cmd-curtain-type-label = Curtain Wall Type
ab-cmd-curtain-type-description = Makes or edits a curtain wall type: the grid rules of both directions, the system panel and the interior, border and corner mullions; every curtain wall of the type changes with it.
ab-cmd-curtain-grid-add-label = Add Grid Line
ab-cmd-curtain-grid-add-description = Adds a vertical or horizontal grid line to a curtain wall, across the whole wall or along one segment.
ab-cmd-curtain-grid-remove-label = Remove Grid Segment
ab-cmd-curtain-grid-remove-description = Removes a grid line of a curtain wall, or one segment of it; the cells next to it merge.
ab-cmd-curtain-grid-move-label = Move Grid Line
ab-cmd-curtain-grid-move-description = Moves a grid line of a curtain wall, or pins it where it is so that it stays when the grid rule changes.
ab-cmd-curtain-panel-label = Set Panel
ab-cmd-curtain-panel-description = Gives one cell of a curtain wall a glazed, solid or empty panel, or a door or window, or clears the choice.
ab-cmd-curtain-schedule-label = Curtain Wall Schedule
ab-cmd-curtain-schedule-description = Lists the panels (key, kind, type, size, area, whether overridden) and the mullions (key, role, profile, size, length) of one or every curtain wall, for schedules and exports; derived, never stored.
ab-cmd-curtain-wall-label = Curtain Wall
ab-cmd-curtain-wall-description = Places a curtain wall on a storey from a baseline of two points, with the first curtain wall type of the document unless a type is given.

## Prompts of the floor slope, roof by extrusion and selection set commands
ab-prompt-floor-slope-from = Floor slope: specify the start of the arrow (the floor keeps its top offset along the line square to the arrow there).
ab-prompt-floor-slope-to = Floor slope: specify the end of the arrow (the direction the floor rises toward).
ab-prompt-floor-slope-value = Floor slope: type the slope: an angle (2°), a percentage (2%) or a rise over a run (1:50); a bare number is in the project's slope unit.
ab-prompt-roof-extrusion-plane-start = Roof by extrusion: specify the first point of the vertical plane the profile is drawn in.
ab-prompt-roof-extrusion-plane-end = Roof by extrusion: specify a second point of the plane, along its horizontal axis.
ab-prompt-roof-extrusion-profile = Roof by extrusion: type the next point of the profile as u,z (along the plane's axis, height above the level), or press Enter to finish ({ $count } points).
ab-keyword-roof-extrusion-done = Done
ab-prompt-roof-extrusion-end = Roof by extrusion: type the depth of the extrusion from the plane (negative goes to the other side).
ab-prompt-set-name = Name of the new selection set (the selected elements become its members):
ab-prompt-set-select = Name of the selection set to select ({ $count } sets; Enter takes the first):
ab-cmd-set-unknown = No selection set has that name. Save a selection set first, or type the name of one.
ab-cmd-coordinates-set-label = Project Location
ab-cmd-coordinates-set-description = Sets the project base point, the survey point, true north and the geodetic reference (coordinate system, eastings, northings, height, scale). Elements never move; only the coordinates reported for a point change. Without values it selects the project, whose properties list the same fields.
ab-cmd-coordinates-query-label = Coordinates
ab-cmd-coordinates-query-description = Reports a point in internal, project, survey and map coordinates.
ab-cmd-measure-label = Measure
ab-cmd-measure-description = Reports the distances and angles between points and the area they enclose, without creating anything.
ab-prompt-coordinates-point = Coordinates: pick a point.
ab-cmd-coordinates-recenter-label = Recenter Model
ab-cmd-coordinates-recenter-description = Moves the whole model, with the project base point and the survey point, so that the survey point lies on the internal origin. Map coordinates of every element stay the same.
ab-cmd-stair-create-sketch-label = Stair by sketch
ab-cmd-stair-create-sketch-description = Creates a stair along sketched run lines: one straight run for each line, the risers shared in proportion to the lengths and a landing between each two runs, with the rules and outputs of the component stairs.
ab-cmd-elevator-create-label = Elevator
ab-cmd-elevator-create-description = Places an elevator: a car in a shaft that cuts the floors it passes between its base and its top level and stops at the levels it serves, with a landing door at each stop.
ab-cmd-dormer-create-label = Dormer
ab-cmd-dormer-create-description = Places a gable or shed dormer on a roof: an opening in the roof with its front and cheek walls and its own small roof, as one assembly that goes with the roof.
ab-cmd-skylight-create-label = Skylight
ab-cmd-skylight-create-description = Places a skylight in the slope of a roof: an opening with a frame that lines it and a glass pane, as one element that goes with the roof.
ab-cmd-roof-edge-create-label = Roof edge
ab-cmd-roof-edge-create-description = Sweeps a fascia or gutter profile along the sloped edges of a roof, mitered at the corners and following the roof when its edges change.
ab-cmd-insert-rehost-label = Change Host
ab-cmd-insert-rehost-description = Moves doors, windows and wall openings to another wall in one step, keeping their place in the plan or at a given distance; refused when the result lies outside the wall or in the way of another opening.
ab-cmd-insert-rooms-label = Door and Window Rooms
ab-cmd-insert-rooms-description = Reports the room on each side of doors and windows: the room a door swings away from and the one it swings into, and the room of a window. Derived from the rooms and walls; nothing is stored.
ab-cmd-dormer-opening-create-label = Dormer opening
ab-cmd-dormer-opening-create-description = Cuts a roof where the selected walls of a dormer meet it: the opening follows the wall faces, closed by the roof when the walls do not form a loop, and moves with the walls.
ab-cmd-project-set-units-label = Display Units
ab-cmd-project-set-units-description = Sets the display unit, the decimals and the rounding step of lengths, areas, volumes, angles and slopes. Stored values stay in SI units; only how values are shown and how a typed number is read changes. Without values it selects the project, whose properties list the same fields.
ab-cmd-project-set-info-label = Project Information
ab-cmd-project-set-info-description = Sets the project information: name, number, client, address, status, issue date, author, organization, description, long name, and the occupancy type, year and method of construction of the building. An empty text clears a field. The IFC export writes these values. Without values it selects the project, whose properties list the same fields.
ab-cmd-template-invalid = The file is not a template: it has no project with a site, a building and a storey, or it is not an ArchBuilder document.
ab-cmd-template-target-has-elements = A project is started from a template in a document without elements. This document has { $count } element(s); use a new document.
ab-cmd-project-purge-label = Purge Unused
ab-cmd-project-purge-description = Removes the element types that nothing uses, with the types only they use, in one undoable step; the last type of a kind stays. With preview it only lists them and why each is unused.
ab-cmd-variable-create-label = New Variable
ab-cmd-variable-create-description = Adds a document variable: a named value or formula that other formulas read by its identifier.
ab-cmd-variable-set-label = Set Variable
ab-cmd-variable-set-description = Gives a document variable a new value or formula; everything that reads it is evaluated again.
ab-cmd-variable-rename-label = Rename Variable
ab-cmd-variable-rename-description = Renames a document variable; a new formula identifier is written into every formula that reads it.
ab-cmd-variable-delete-label = Delete Variable
ab-cmd-variable-delete-description = Deletes a document variable that no formula reads.
ab-cmd-variable-list-label = List Variables
ab-cmd-variable-list-description = Lists the document variables with their formulas and values.
ab-cmd-parameter-create-label = New Project Parameter
ab-cmd-parameter-create-description = Adds a project parameter bound to categories of elements (by default those of the selection), set on each element or on its type.
ab-cmd-parameter-update-label = Change Project Parameter
ab-cmd-parameter-update-description = Changes a project parameter's scope, categories, group, order, default or rule; stored values are kept.
ab-cmd-parameter-rename-label = Rename Project Parameter
ab-cmd-parameter-rename-description = Renames a project parameter; a new formula identifier is written into every formula that reads it.
ab-cmd-parameter-delete-label = Delete Project Parameter
ab-cmd-parameter-delete-description = Deletes a project parameter that no other formula reads, with its values.
ab-cmd-parameter-set-label = Set Parameter Value
ab-cmd-parameter-set-description = Gives elements or types a value or formula for a project parameter, or clears their own value.
ab-cmd-parameter-list-label = List Project Parameters
ab-cmd-parameter-list-description = Lists the project parameters and the values of the elements and types.
ab-prompt-variable-name = Name of the new variable:
ab-prompt-variable-formula = Value or formula of the variable (other variables by their identifier):
ab-prompt-data-type = Data type (length, area, volume, angle, slope, number, integer, boolean, text, enumeration, material, family_type):
ab-prompt-parameter-name = Name of the new project parameter (bound to the categories of the selected elements):
ab-cmd-family-manifest-label = Set package manifest
ab-cmd-family-manifest-description = Sets the name, version, license, source, author and dependencies of a family package.
ab-cmd-family-publish-label = Publish family
ab-cmd-family-publish-description = Publishes a family definition as a new version of the package after all its test cases pass.
ab-cmd-family-check-label = Check family package
ab-cmd-family-check-description = Reports what would make the package refused: checksums, texts, test cases and dependencies.
ab-cmd-family-load-label = Load family
ab-cmd-family-load-description = Copies family definitions and their types from a package or another document into the project, in one undoable step.
ab-cmd-family-load-preview-label = Preview family load
ab-cmd-family-load-preview-description = Reports which families and types a load would add, keep, replace or rename, and which conflict, without changing the project.
ab-cmd-family-update-label = Update family
ab-cmd-instance-set-label = Edit placed family instance
ab-cmd-instance-set-description = Changes a placed component or hosted instance: its mark, placement, and the instance values of its family (a formula or a literal; an empty value clears it), in one undoable step.
ab-cmd-family-update-description = Moves a loaded family to a newer version, carrying values by parameter identifier and a mapping for removed or retyped parameters, in one undoable step.
ab-cmd-family-update-preview-label = Preview family update
ab-cmd-family-commit-label = Commit family edit
ab-cmd-family-commit-description = Publishes an edited family definition as its next version (patch, minor or major by the change) and reports the types and instances it affects; a new family when no family is named. Undoable in one step.
ab-cmd-family-update-preview-description = Reports the parameters removed, added or retyped, the values that change and the instances that would fail, without changing the project.
ab-cmd-component-place-label = Component
ab-cmd-component-place-description = Places an instance of a family type on a storey.
ab-prompt-family-package = Package or document to load families from
ab-prompt-component-type = Family type
ab-prompt-component-point = Insertion point

ab-cmd-family-insert-place-label = Hosted component
ab-cmd-family-insert-place-description = Places an instance of a family type in a host element; a family that cuts its host cuts it.

ab-prompt-family-insert-type = Family type
ab-cmd-group-create-label = Create group
ab-cmd-group-create-description = Makes a group definition from the selection, with the openings of its walls, the components and the rooms it holds. The selection stays as it is.
ab-cmd-group-place-label = Place group
ab-cmd-group-place-description = Places a group instance by its reference point, rotation and mirror, mapping each level of the group to a storey of the same building.
ab-cmd-group-edit-label = Edit group
ab-cmd-group-edit-description = Writes the changes of an instance into the group definition and updates every instance.
ab-cmd-group-exclude-label = Exclude from group
ab-cmd-group-exclude-description = Leaves elements of one group instance out, or includes them again.
ab-cmd-group-exception-label = Set group exception
ab-cmd-group-exception-description = Sets or clears a name, room number or offset that one instance keeps for one of its elements.
ab-cmd-group-separate-label = Separate group
ab-cmd-group-separate-description = Turns a group instance into ordinary elements with new identifiers.
ab-cmd-group-delete-label = Delete group definition
ab-cmd-group-delete-description = Deletes a group definition that has no instances.
ab-cmd-group-kind-unsupported = A group cannot hold a { $kind }. Walls with their openings, family components and rooms can be grouped.
ab-cmd-group-in-use = The group has instances. Separate or delete them first.
ab-cmd-group-edited = An element generated by the group instance "{ $name }" was changed directly. Edit the group, exclude the element from the instance, or separate the instance.
ab-cmd-group-piece = A wall of "{ $name }" was split, and the piece "{ $wall }" is no element of the group: taking this edit would leave every other instance with the shorter wall alone. Merge the pieces again, or separate the instance.
ab-cmd-group-level-mapped = A group instance maps this storey. Separate the instance before removing the storey.
ab-prompt-group = Group name or identifier
ab-prompt-group-origin = Pick the reference point of the group
ab-prompt-family-insert-point = Host wall: click a wall, then the distance along it (flip hand and facing with the keys)
ab-cmd-audit-label = Audit Model
ab-cmd-audit-description = Checks every reference and every schema version of the document and reports what it finds. It changes nothing.
ab-cmd-audit-repair-label = Repair Model
ab-cmd-audit-repair-description = Clears the references the audit may repair, in one step, and reports the fields it cleared and the findings that remain.
ab-cmd-performance-label = Model Performance
ab-cmd-performance-description = Reports the stored size of the document by table, the element types that take the most space and the measured regeneration time of each element kind.

# Annotations of plan views
ab-cmd-annotation-mixed = The selection holds annotations and model elements. Annotations belong to a view; edit them separately from the model.
ab-cmd-annotation-anchor-unresolved = An anchor has no element, or the element has no such point.
ab-cmd-annotation-anchors = The annotation has the wrong number of anchors for this change.
ab-cmd-annotation-other-storey = An anchor is on an element of another storey than the view's.
ab-cmd-annotation-text-empty = The text must not be empty.
ab-cmd-annotation-tag-target = A tag cannot name this element.
ab-cmd-annotation-dimension-label = Dimension
ab-cmd-annotation-dimension-description = Draws a dimension between anchors in a plan view: aligned, linear, angle, radius, diameter or arc length. The value is measured from the current geometry of the anchors, so it follows the elements.
ab-cmd-annotation-wall-dimension-label = Wall Dimension
ab-cmd-annotation-wall-dimension-description = Dimensions a wall as one chain through its doors, windows and openings and the walls that cross it.
ab-cmd-annotation-text-label = Text Note
ab-cmd-annotation-text-description = Places a text note in a plan view, with an optional straight leader to an element or a point.
ab-cmd-annotation-tag-label = Tag
ab-cmd-annotation-tag-description = Tags an element with its mark and type, or with a template of its values.
ab-cmd-annotation-spot-label = Spot Elevation
ab-cmd-annotation-spot-description = Writes the elevation of a point of a section or elevation, or of the floor under a point of a plan; it follows the model.
ab-cmd-annotation-tag-all-label = Tag All
ab-cmd-annotation-tag-all-description = Tags every door and window, or every element of a category, of a plan view that has no tag in it.
ab-cmd-annotation-set-label = Change Annotation
ab-cmd-annotation-set-description = Changes the text, offset, direction, wrap width or position of an annotation. Replacement text of a dimension is marked as overridden and never changes the geometry.
ab-cmd-annotation-reattach-label = Reattach Annotation
ab-cmd-annotation-reattach-description = Picks a new anchor for an annotation, for instance after its element was deleted. Nothing rebinds an anchor by itself.
ab-cmd-annotation-delete-label = Delete Annotations
ab-cmd-annotation-delete-description = Deletes annotations of a plan view; the model is not changed.
ab-prompt-annotation-wall = Wall to dimension: click a wall.
ab-prompt-annotation-tag = Tag: click an element.
ab-prompt-annotation-text-point = Text note: click where the text starts.
ab-prompt-annotation-text-body = Text note: type the text.
ab-prompt-annotation-dimension-first = Dimension: click the first point.
ab-prompt-annotation-dimension-second = Dimension: click the second point.
ab-prompt-annotation-dimension-line = Dimension: click where the dimension line goes.
ab-cmd-sheet-create-label = Create Sheet
ab-cmd-sheet-create-description = Creates a sheet of an ISO paper (A0 to A4) or a custom size in millimeters, with a number and a name.
ab-cmd-sheet-set-label = Change Sheet
ab-cmd-sheet-set-description = Changes the number, name, date or paper size of a sheet.
ab-cmd-sheet-delete-label = Delete Sheet
ab-cmd-sheet-delete-description = Deletes a sheet with its viewports; the views stay in the project.
ab-cmd-sheet-place-view-label = Place View on Sheet
ab-cmd-sheet-place-view-description = Places a plan view, section or elevation on a sheet at the view's own scale. A view is on one sheet only.
ab-cmd-sheet-set-view-label = Change Viewport
ab-cmd-sheet-set-view-description = Moves a viewport on its sheet or changes its title.
ab-cmd-sheet-remove-view-label = Remove View from Sheet
ab-cmd-sheet-remove-view-description = Removes a viewport from its sheet; the view stays in the project.
ab-cmd-sheet-place-item-label = Place Schedule or Symbol on Sheet
ab-cmd-sheet-place-item-description = Places a schedule as a table, a north arrow or a scale bar on a sheet. A scale bar measures the scale of a viewport of the same sheet.
ab-cmd-sheet-set-item-label = Change Sheet Item
ab-cmd-sheet-set-item-description = Moves a schedule, north arrow or scale bar on its sheet or changes its size.
ab-cmd-sheet-remove-item-label = Remove Item from Sheet
ab-cmd-sheet-remove-item-description = Removes a schedule, north arrow or scale bar from its sheet; the schedule and the viewport stay in the project.
ab-cmd-sheet-paper = The paper is not an ISO size from A0 to A4. Give a width and a height in millimeters for a custom size.
ab-cmd-sheet-size-invalid = A sheet size is a width and a height together, each from 50 to 5000 millimeters.
ab-cmd-schedule-place-all-label = Place Schedules on Sheets
ab-cmd-schedule-place-all-description = Creates schedules and puts them side by side on as many sheets as they need at full text size.
ab-cmd-schedule-create-label = Create Schedule
ab-cmd-schedule-create-description = Saves a schedule of elements, sheets, views or revisions: its columns, filter, sort, grouping and color rules.
ab-cmd-schedule-update-label = Change Schedule
ab-cmd-schedule-update-description = Changes the name, columns, filter, sort, grouping, itemizing or color rules of a schedule.
ab-cmd-schedule-delete-label = Delete Schedule
ab-cmd-schedule-delete-description = Deletes a schedule; its elements stay in the model.
ab-cmd-bill-create-label = Create Bill of Quantities
ab-cmd-bill-create-description = Makes a priced bill of the model: one work item for each kind of thing the model holds, with its quantity measured and its unit price to fill in, and the schedule that lists them.
ab-cmd-work-item-save-label = Save Work Item
ab-cmd-work-item-save-description = Makes or changes a work item of the bill: its number, description, unit, unit price, what it measures, a filter and a factor.
ab-cmd-work-item-delete-label = Delete Work Items
ab-cmd-work-item-delete-description = Deletes work items of the bill of quantities. The model does not change.
ab-cmd-schedule-set-cell-label = Edit Schedule Cell
ab-cmd-schedule-set-cell-description = Changes the value of a schedule column for some elements. A value that the elements' type decides changes the type, and with it every element of the type; the result says how many elements changed.
ab-cmd-schedule-table-label = Schedule Table
ab-cmd-schedule-table-description = Returns the rows, cells and totals of a schedule, derived from the model.
ab-cmd-schedule-select-label = Select Schedule Row
ab-cmd-schedule-select-description = Selects the elements of one row of a schedule.
ab-cmd-schedule-export-csv-label = Export Schedule as CSV
ab-cmd-schedule-export-csv-description = Writes a schedule as a CSV file, or returns the CSV text when no file is given.
ab-cmd-schedule-unknown = No schedule has the identifier or name "{ $name }".
ab-cmd-schedule-row-unknown = The schedule has no row { $row }.
ab-cmd-schedule-cell-computed = The column "{ $column }" is calculated from other columns and cannot be edited. Change its formula instead.
ab-cmd-schedule-cell-derived = The column "{ $column }" is measured from the model and cannot be edited in the schedule. Edit the elements or their type instead.
ab-cmd-duct-create-label = Duct
ab-cmd-duct-create-description = Creates a duct along points, rectangular, round or oval, with insulation and lining, in a system.
ab-cmd-pipe-create-label = Pipe
ab-cmd-pipe-create-description = Creates a pipe along points with a diameter and insulation, in a system.
ab-cmd-tray-create-label = Cable tray
ab-cmd-tray-create-description = Creates a cable tray or cable ladder along points.
ab-cmd-conduit-create-label = Conduit
ab-cmd-conduit-create-description = Creates a conduit for cables along points.
ab-cmd-run-slope-label = Slope run
ab-cmd-run-slope-description = Gives a run a fall by a percentage toward its start or its end.
ab-cmd-run-move-point-label = Move run point
ab-cmd-run-move-point-description = Moves one point of the path of a run.
ab-cmd-system-create-label = New system
ab-cmd-system-create-description = Creates a named building services system of one class, such as supply air or domestic cold water.
ab-cmd-system-assign-label = Assign to system
ab-cmd-system-assign-description = Puts runs in a system that carries what they carry, or takes them out of their system.
ab-cmd-system-delete-label = Delete system
ab-cmd-system-delete-description = Deletes a system; its runs stay, without a system.
ab-cmd-run-type-define-label = Define run type
ab-cmd-run-type-define-description = Defines or changes a run type: material, roughness and the loss factor of its bends.
ab-keyword-run-done = Done
ab-keyword-run-elevation = Elevation
ab-prompt-run-first = Run: specify the first point.
ab-prompt-run-next = Run: specify the next point (height { $elevation } m), or press Enter to finish.
ab-prompt-run-elevation = Run: give the height above the level.
ab-cmd-material-create-label = New Material
ab-cmd-material-create-description = Adds a material: the color, cut pattern and physical, carbon and cost values that layers of its name take.
ab-cmd-material-set-label = Edit Material
ab-cmd-material-set-description = Changes a material; a new name is written into every type that uses it.
ab-cmd-material-delete-label = Delete Material
ab-cmd-material-delete-description = Deletes a material that no type uses.
ab-cmd-material-create-missing-label = Materials from Types
ab-cmd-material-create-missing-description = Makes a material for every layer material that has none, its graphics taken from the name.
ab-cmd-material-list-label = List Materials
ab-cmd-material-list-description = Lists the materials with their graphics and values.
ab-cmd-material-color = { $color } is not a color written as #rrggbb.
ab-cmd-material-value = The value of { $field } is out of range or not one of the choices.
ab-cmd-material-in-use = The material { $name } is used by a type and cannot be deleted.
ab-cmd-phase-create-label = New phase
ab-cmd-phase-create-description = Adds a phase of work after the others and makes it the phase new elements are created in. In a project without phases, what is drawn becomes existing work and a phase for new construction is added.
ab-cmd-phase-set-label = Change phase
ab-cmd-phase-set-description = Renames a phase or moves it in the order of work.
ab-cmd-phase-delete-label = Delete phase
ab-cmd-phase-delete-description = Deletes a phase; its elements move to the phase before it.
ab-cmd-phase-set-current-label = Set current phase
ab-cmd-phase-set-current-description = Chooses the phase new elements are created in.
ab-cmd-element-set-phase-label = Set element phases
ab-cmd-element-set-phase-description = Sets the phase elements are created in and the phase they are demolished in.
ab-cmd-element-demolish-label = Demolish
ab-cmd-element-demolish-description = Marks elements as demolished in the current phase.
ab-cmd-view-set-phase-label = Set view phase
ab-cmd-view-set-phase-description = Chooses the phase a view shows and which of its work it shows.
ab-cmd-phase-unknown = The document has no such phase.
ab-cmd-phase-order = An element cannot be demolished before the phase it is created in.
ab-cmd-phase-name = The phase name "{ $name }" is empty, too long or already used.
ab-cmd-phase-limit = The document has the most phases it can hold.
ab-prompt-elevator-center = Elevator: click the middle of the car.
ab-prompt-elevator-front = Click a point the doors face.
ab-prompt-dormer-center = Dormer: click the middle of the opening on the roof.
ab-prompt-skylight-center = Skylight: click its middle on the roof.
ab-prompt-stair-run-start = Stair by sketch, run { $run }: click the middle of the first riser.
ab-prompt-stair-run-end = Stair by sketch, run { $run }: click the end of the run.
ab-cmd-section-type-define-label = Define Section
ab-cmd-section-type-define-description = Makes or edits a structural cross section.
ab-cmd-column-create-label = Column
ab-cmd-column-create-description = Places a structural column on a storey.
ab-cmd-column-at-grids-label = Columns at Grids
ab-cmd-column-at-grids-description = Places a column at every crossing of the grid lines.
ab-cmd-column-attach-top-label = Attach Column Top
ab-cmd-column-attach-top-description = Takes column tops to a level or to the underside of a floor, or detaches them.
ab-cmd-retaining-wall-create-label = Create Retaining Wall
ab-cmd-retaining-wall-create-description = Builds a concrete wall that holds back the ground: a base along a path and a stem that thins upward. Sizes that are not given follow from the height.
ab-prompt-retaining-wall-start = Retaining wall: click its start.
ab-prompt-retaining-wall-end = Click its end; the front is on the left.
ab-cmd-column-capital-label = Set Column Capital
ab-cmd-column-capital-description = Widens upright columns under the slab by a capital, a square drop panel, or both.
ab-cmd-floor-ribs-label = Create Slab Ribs
ab-cmd-floor-ribs-description = Puts concrete ribs under level floors, in one direction or both.
ab-cmd-lintel-create-label = Create Lintels
ab-cmd-lintel-create-description = Puts a concrete lintel on the head of doors, windows and openings, resting on the wall at each side.
ab-cmd-beam-hole-label = Make Hole in Beam
ab-cmd-beam-hole-description = Makes a round or rectangular hole through the beam nearest to a point, or takes the holes of beams away.
ab-prompt-beam-hole-at = Hole in beam: click the beam where the hole goes through.
ab-cmd-hole-outside = The hole does not lie inside a straight beam.
ab-cmd-column-lean-label = Lean Column
ab-cmd-column-lean-description = Leans the selected columns: their tops stand beside their bases.
ab-prompt-column-lean-top = Lean column: click where the top of the first selected column stands; click its base to set it upright.
ab-cmd-beam-create-label = Beam
ab-cmd-beam-create-description = Places a beam between two points.
ab-cmd-brace-create-label = Brace
ab-cmd-brace-create-description = Places a diagonal brace from the foot of one point to the head of the other.
ab-cmd-beam-on-grids-label = Beams on Grids
ab-cmd-beam-on-grids-description = Places a beam on every span between columns along the grid lines.
ab-prompt-column-at = Column position
ab-prompt-beam-start = Beam start
ab-prompt-beam-end = Beam end
ab-cmd-member-move-end-label = Move End of Member
ab-cmd-member-move-end-description = Moves one end of a column or a beam; the other end stays.
ab-cmd-rebar-check-label = Check Reinforcement
ab-cmd-rebar-check-description = Compares the bars of concrete elements with what the code and the forces ask for, and checks how safe retaining walls stand.
ab-cmd-beam-crank-label = Kink Beam
ab-cmd-beam-crank-description = Breaks the axis of the selected beams at a point, up or down.
ab-prompt-beam-crank-at = Kink beam: click where the first selected beam breaks.
ab-prompt-beam-crank-up = Kink beam: type how far the axis lies above the line between its ends there; negative below.
ab-cmd-beam-bend-label = Bend Beam
ab-cmd-beam-bend-description = Puts the selected beams on an arc in plan through a point.
ab-prompt-beam-bend-through = Bend beam: click a point the first selected beam passes through; one on the line of its ends straightens it.
ab-prompt-brace-start = Brace foot
ab-prompt-brace-end = Brace head
ab-cmd-section-unknown = There is no section "{ $name }", and it is not a designation such as HEB200, IPE300 or 30x50.
ab-cmd-no-grid-crossing = There is no free grid crossing or column span to place a member at.
ab-cmd-separation-create-label = Room separator
ab-cmd-separation-create-description = Draws lines that bound rooms and areas like a wall without a body.
ab-prompt-separation-first = Start of the separation line
ab-prompt-separation-next = Next point ({ $count } so far)
ab-prompt-measure-first = First point to measure from
ab-prompt-measure-next = Next point, Enter to finish ({ $count } so far)
ab-keyword-points-done = Done
ab-cmd-area-scheme-create-label = Area scheme
ab-cmd-area-scheme-create-description = Names a rule for area boundaries: gross, center or net.
ab-cmd-area-create-label = Area
ab-cmd-area-create-description = Puts an area of a scheme at each point; its outline and size follow the walls and separation lines around it.
ab-prompt-area-first = Point inside the area
ab-prompt-area-next = Next area ({ $count } so far)
ab-cmd-area-plan-label = Area plan
ab-cmd-area-plan-description = Makes a plan view that shows the areas of a scheme instead of rooms.
ab-cmd-view-crop-label = Crop view
ab-cmd-view-crop-description = Crops a plan view to a rectangle, or removes its crop
ab-cmd-draw-crop-label = Draw Crop
ab-cmd-draw-crop-description = Crops a plan view by the polygon through its corners
ab-cmd-callout-label = Create callout
ab-cmd-callout-description = Makes an enlarged view of a part of a plan, section or elevation and marks it there
ab-cmd-dependent-label = Create dependent view
ab-cmd-dependent-description = Makes a view that follows a plan view and its annotations through its own crop
ab-cmd-interior-elevations-label = Create interior elevations
ab-cmd-interior-elevations-description = Makes the four elevations of an enclosed room
ab-error-view-crop = A crop needs two opposite corners at least 0.1 m apart, or elements drawn in the view.
ab-error-room-not-enclosed = Interior elevations need an enclosed room.
ab-cmd-terrain-create-label = Terrain
ab-cmd-terrain-create-description = Makes a terrain from surveyed points.
ab-cmd-terrain-import-label = Import terrain points
ab-cmd-terrain-import-description = Makes a terrain from a text file with one x, y, z point per line.
ab-cmd-terrain-edit-label = Edit terrain points
ab-cmd-terrain-edit-description = Adds, moves and deletes points of a terrain.
ab-cmd-pad-create-label = Building pad
ab-cmd-pad-create-description = Flattens the terrain inside a boundary to an elevation.
ab-cmd-property-line-create-label = Property line
ab-cmd-property-line-create-description = Draws a property line from its corners or from bearings and distances.
ab-cmd-earthwork-label = Cut and fill
ab-cmd-earthwork-description = Reports the earth every pad removes and adds.
ab-cmd-point-file = The point file is too large, or line { $line } is not x, y, z.
ab-cmd-parking-short = The line is too short for one parking stall.
ab-cmd-nothing-sunk = No foundation, wall or floor stands in a terrain: draw the terrain over them first.
ab-cmd-excavate-label = Excavate
ab-cmd-excavate-description = Digs the pits of the foundations, basement walls and floors, with working space and banks.
ab-cmd-road-label = Road
ab-cmd-road-description = Lays a road or path along an axis, with sidewalks, rounded corners and banks.
ab-prompt-road-first = Start of the road
ab-prompt-road-next = Next point of the axis, or Enter
ab-cmd-road-level-label = Set Road Height
ab-cmd-road-level-description = Gives a road a height at a point of its axis and rounds its changes of slope by vertical curves.
ab-prompt-road-level-at = Road height: click a point on the road.
ab-prompt-road-level-height = Road height: type the height of the road there.
ab-cmd-road-mark-heights-label = Mark Road Heights
ab-cmd-road-mark-heights-description = Writes the heights of roads at their ends and at the middle and the corners of their crossings.
ab-cmd-shore-label = Shore Pit
ab-cmd-shore-description = Holds back the sides of a pit with bored piles, a beam on their heads and anchors.
ab-cmd-map-ground-label = Ground map
ab-cmd-map-ground-description = Colors the terrain of a view by its slope, its height or the direction it falls in.
ab-cmd-travel-no-way = No way of this width leads there.
ab-cmd-travel-no-exit = This storey has no door to the outside and no stair.
ab-cmd-conveyor-level = There is no level above to climb to.
ab-cmd-travel-path-label = Walking path
ab-cmd-travel-path-description = Draws the shortest way on foot between two points of a plan, around walls and furniture, with its length
ab-cmd-travel-escape-label = Escape routes
ab-cmd-travel-escape-description = Measures the way from the farthest point of every room to the nearest exit and draws the longest one and those over the limit
ab-cmd-escalator-create-label = Escalator
ab-cmd-escalator-create-description = Places an escalator that climbs to the next level and cuts the floor above it
ab-cmd-moving-walk-create-label = Moving walk
ab-cmd-moving-walk-create-description = Places a moving walk, level or with a small incline
ab-prompt-conveyor-start = Click the edge of the lower landing.
ab-prompt-conveyor-to = Click a point the way goes to.
ab-prompt-terrain-first = First terrain point
ab-prompt-terrain-next = Next terrain point, or Enter
ab-prompt-pad-first = First corner of the pad
ab-prompt-pad-next = Next corner, or Enter
ab-prompt-property-line-first = First corner of the property
ab-prompt-property-line-next = Next corner, or Enter
ab-cmd-site-region-label = Site region
ab-cmd-site-region-description = Lays a lawn, paving or road region with a material on the terrain.
ab-cmd-parking-label = Parking row
ab-cmd-parking-description = Lines up parking stalls of a width, length and angle on the left of a line.
ab-prompt-site-region-first = First corner of the region
ab-prompt-parking-first = Start of the parking row
ab-prompt-parking-next = End of the row, next point or Enter
ab-cmd-family-library-label = Load starter library
ab-cmd-family-library-description = Loads the built-in families: furniture, sanitary ware, kitchen, doors, windows, planting, parking and vehicles.
ab-cmd-footing-create-label = Footing
ab-cmd-footing-create-description = Places an isolated footing at a point.
ab-cmd-footing-strip-label = Strip Footing
ab-cmd-footing-strip-description = Places a strip footing between two points.
ab-cmd-footing-under-columns-label = Footings under Columns
ab-cmd-footing-under-columns-description = Places a footing under every column that has none.
ab-cmd-footing-under-walls-label = Footings under Walls
ab-cmd-footing-under-walls-description = Places a strip footing under every wall that has none.
ab-cmd-raft-create-label = Raft Foundation
ab-cmd-raft-create-description = Makes a raft inside points or the selected floor.
ab-cmd-pile-create-label = Pile
ab-cmd-pile-create-description = Places a pile.
ab-cmd-pile-cap-create-label = Pile Cap
ab-cmd-pile-cap-create-description = Places a pile cap with its piles.
ab-prompt-footing-at = Footing position
ab-prompt-strip-start = Strip start
ab-prompt-strip-end = Strip end
ab-prompt-pile-at = Pile position
ab-prompt-pile-cap-at = Pile cap position
ab-cmd-system-check-label = Check systems
ab-cmd-system-check-description = Reports open ends, runs without a system and class conflicts, and counts the fittings.
ab-cmd-family-services-label = Load services families
ab-cmd-family-services-description = Loads the terminal, equipment, sprinkler and electrical device families.
ab-cmd-beam-system-create-label = Beam System
ab-cmd-beam-system-create-description = Fills a boundary with beams by a spacing rule.
ab-cmd-truss-create-label = Truss
ab-cmd-truss-create-description = Places a truss between two points.
ab-prompt-truss-start = Truss start
ab-prompt-truss-end = Truss end
ab-cmd-circuit-create-label = New circuit
ab-cmd-circuit-create-description = Puts the selected devices on a circuit of a panel.
ab-cmd-circuit-set-label = Change circuit
ab-cmd-circuit-set-description = Changes the devices, slot, breaker or wire of a circuit.
ab-cmd-panel-schedule-label = Panel table
ab-cmd-panel-schedule-description = Lists the circuits of a panel by slot with the load of each phase, also as CSV.
ab-cmd-system-size-preview-label = Preview sizes
ab-cmd-system-size-preview-description = Shows the flow of every run and the size it asks for.
ab-cmd-system-size-label = Size systems
ab-cmd-system-size-description = Gives ducts and pipes the size their flow asks for.
ab-cmd-circuit-size-label = Size circuit
ab-cmd-circuit-size-description = Chooses the breaker and conductor of a circuit from its load and voltage drop.
ab-cmd-rebar-cage-label = Reinforcement Cage
ab-cmd-rebar-cage-description = Puts longitudinal bars and ties into the selected columns and beams.
ab-cmd-rebar-area-label = Area Reinforcement
ab-cmd-rebar-area-description = Puts meshes into the selected floors, walls and foundations.
ab-cmd-detail-line-label = Detail line
ab-cmd-detail-line-description = Draws lines of a detail through clicked points
ab-cmd-detail-region-label = Filled region
ab-cmd-detail-region-description = Draws a closed region with a hatch or solid fill
ab-cmd-detail-mask-label = Masking region
ab-cmd-detail-mask-description = Draws a region that covers the model behind it
ab-cmd-detail-component-label = Detail component
ab-cmd-detail-component-description = Places a shape of a building part at its size, once or repeated along a path
ab-cmd-detail-insulation-label = Insulation
ab-cmd-detail-insulation-description = Draws batt insulation between two points
ab-cmd-detail-break-label = Break line
ab-cmd-detail-break-description = Draws a break line between two points
ab-cmd-view-plan-region-label = Plan region
ab-cmd-view-plan-region-description = Cuts a part of a plan at a height of its own
ab-cmd-view-matchline-label = Matchline
ab-cmd-view-matchline-description = Draws the line along which a plan is divided between sheets
ab-cmd-view-create-walkthrough-label = Walkthrough
ab-cmd-view-create-walkthrough-description = Makes a 3D view that walks along a path drawn in plan at eye height
ab-cmd-view-set-walkthrough-label = Change Walkthrough
ab-cmd-view-set-walkthrough-description = Adds a camera to the walk of a 3D view, removes the last one or sets the time it takes
ab-prompt-detail-first = First point
ab-prompt-detail-next = Next point
ab-prompt-detail-done = Done
ab-cmd-drafting-label = New drafting view
ab-cmd-drafting-description = Makes an empty view for drawing details, without the model
ab-cmd-space-set-label = Room use
ab-cmd-space-set-description = Sets the zone, people, gains and temperatures of rooms.
ab-cmd-space-loads-label = Heating and cooling loads
ab-cmd-space-loads-description = Lists the steady heating and cooling load of every room and zone.
ab-cmd-run-openings-label = Openings for runs
ab-cmd-run-openings-description = Cuts openings where ducts, pipes and carriers pass walls and floors.
ab-cmd-load-case-create-label = Load Case
ab-cmd-load-case-create-description = Adds a load case.
ab-cmd-load-combination-create-label = Load Combination
ab-cmd-load-combination-create-description = Adds factors on the load cases.
ab-cmd-load-create-label = Load
ab-cmd-load-create-description = Puts a point, line or area load on columns, beams or floors.
ab-cmd-analytical-check-label = Check Analytical Model
ab-cmd-analytical-check-description = Builds the analytical model and selects members with a free end.
ab-cmd-analytical-solve-label = Analyze Frame
ab-cmd-analytical-solve-description = Runs a linear analysis of the frame under the loads.
ab-cmd-analytical-export-label = Export Analytical Model
ab-cmd-analytical-export-description = Writes the analytical model as JSON.
ab-cmd-run-fabrication-label = Hangers and spools
ab-cmd-run-fabrication-description = Lists the hangers of every run with their rods and the run cut to stock lengths, also as CSV.
ab-cmd-no-circuit-selected = Select a panel and the devices of the circuit first.
ab-cmd-option-create-set-label = New option set
ab-cmd-option-create-set-description = Creates a set of design alternatives with its primary option.
ab-cmd-option-create-label = New option
ab-cmd-option-create-description = Adds an alternative to an option set.
ab-cmd-option-rename-label = Rename option
ab-cmd-option-rename-description = Renames an option set or an option.
ab-cmd-option-show-label = Show option
ab-cmd-option-show-description = Shows an alternative in the model.
ab-cmd-option-edit-label = Edit option
ab-cmd-option-edit-description = Chooses whether new elements go into an option or the main model.
ab-cmd-option-assign-label = Move to option
ab-cmd-option-assign-description = Moves elements into an option or the main model.
ab-cmd-option-primary-label = Make primary
ab-cmd-option-primary-description = Makes an option the primary one of its set.
ab-cmd-option-accept-label = Accept primary
ab-cmd-option-accept-description = Merges the primary option into the model and removes the others.
ab-cmd-option-delete-label = Delete option
ab-cmd-option-delete-description = Deletes an option that is not primary, with its elements.
ab-option-primary = The primary option cannot be deleted; make another one primary first.
ab-cmd-revision-create-label = New revision
ab-cmd-revision-create-description = Adds a revision to the drawing set
ab-cmd-revision-set-label = Change revision
ab-cmd-revision-set-description = Changes the number, date, description or issue of a revision
ab-cmd-revision-issue-label = Issue revision
ab-cmd-revision-issue-description = Issues a revision, which locks it and its clouds
ab-cmd-revision-delete-label = Delete revision
ab-cmd-revision-delete-description = Deletes a revision that has no clouds
ab-cmd-revision-cloud-label = Revision cloud
ab-cmd-revision-cloud-description = Draws a cloud around what the latest open revision changed
ab-error-revision-issued = The revision is issued and locked.
ab-error-revision-has-clouds = The revision has clouds; delete them first.
ab-site-two-heights = Two terrain points at x { $x }, y { $y } have different heights.
ab-error-detail-points-coincide = Two points in a row are the same.
ab-error-detail-self-crossing = The outline of the region crosses itself.
ab-cmd-detail-wall-legend-label = Wall legend
ab-cmd-detail-wall-legend-description = Places a table of the wall types in use
ab-cmd-detail-door-legend-label = Door legend
ab-cmd-detail-door-legend-description = Places a table of the door types in use
ab-cmd-detail-window-legend-label = Window legend
ab-cmd-detail-window-legend-description = Places a table of the window types in use
ab-cmd-sheet-create-many-label = New sheets
ab-cmd-sheet-create-many-description = Makes several sheets from rows of number and name
ab-cmd-sheet-align-view-label = Align viewport
ab-cmd-sheet-align-view-description = Moves a plan viewport so that it lines up with one on another sheet
ab-cmd-sheet-set-save-label = Save sheet set
ab-cmd-sheet-set-save-description = Saves a named list of sheets to publish together
ab-cmd-sheet-set-delete-label = Delete sheet set
ab-cmd-sheet-set-delete-description = Deletes a saved sheet set
ab-cmd-base-plate-label = Base Plate
ab-cmd-base-plate-description = Puts a bolted base plate under the selected steel columns.
ab-cmd-end-plate-label = End Plate
ab-cmd-end-plate-description = Puts bolted end plates on the selected steel beams.
ab-cmd-angle-cleat-label = Angle cleats
ab-cmd-angle-cleat-description = Puts angles on both sides of the web at the ends of the selected steel beams.
ab-cmd-haunch-label = Haunch
ab-cmd-haunch-description = Puts bolted end plates with a haunch under the selected steel beams.
ab-cmd-splice-label = Splice
ab-cmd-splice-description = Joins the selected steel members to the next one in their line with flange and web plates.
ab-cmd-gusset-label = Gusset plate
ab-cmd-gusset-description = Puts bolted gusset plates at the ends of the selected steel braces.
ab-cmd-stiffener-label = Stiffeners
ab-cmd-stiffener-description = Puts a pair of stiffener plates between the flanges of the selected steel members.
ab-cmd-cap-plate-label = Cap plate
ab-cmd-cap-plate-description = Puts bolted cap plates on the selected steel columns.
ab-cmd-fin-plate-label = Fin Plate
ab-cmd-fin-plate-description = Puts bolted fin plates beside the web of the selected steel beams.
ab-cmd-view-override-elements-label = Element graphics in view
ab-cmd-view-override-elements-description = Changes the color, line weight or halftone of single elements in one view
ab-cmd-family-type-unknown = No family type is named { $name }. Pick one from the Components list.
ab-cmd-annotation-replace-label = Find and replace in texts
ab-cmd-annotation-replace-description = Replaces words in the text notes, in any letter case, in one view or in all of them.
ab-cmd-mass-create-label = Mass
ab-cmd-mass-create-description = Draws a concept mass: an outline raised by a height.
ab-cmd-mass-build-label = Build from mass
ab-cmd-mass-build-description = Makes walls, floors and a nearly flat roof from a mass on the storeys inside its height.
ab-prompt-mass-first = First corner of the mass
ab-prompt-mass-next = Next corner ({ $count } so far), Enter to finish
ab-cmd-no-mass-selected = Select a mass first.
ab-cmd-mass-no-storey = No storey lies inside the height of the mass.
ab-cmd-mass-no-side = No side of a mass is near this point.
ab-cmd-mass-push-label = Push side of mass
ab-cmd-mass-push-description = Moves the side of a mass nearest to a point square to itself.
ab-cmd-mass-wall-label = Wall on mass
ab-cmd-mass-wall-description = Makes a wall on every storey along one side of a mass.
ab-cmd-mass-curtain-label = Curtain wall on mass
ab-cmd-mass-curtain-description = Makes a curtain wall on every storey along one side of a mass.
ab-prompt-mass-push-at = Click a side of the mass
ab-prompt-mass-push-to = Click where the side goes
ab-prompt-mass-side = Click a side of the mass
ab-cmd-sun-study-label = Shadow Study
ab-cmd-sun-study-description = Draws a sheet of plans with the shadows of the chosen days and times.
ab-cmd-view-sun-label = Shadows
ab-cmd-view-sun-description = Shows the shadows of a place, date and time in a plan view; called again with nothing, turns them off.
ab-cmd-annotation-angle-label = Angle dimension
ab-cmd-annotation-angle-description = Dimensions the angle between two walls; it follows them.
ab-cmd-annotation-radius-label = Radius dimension
ab-cmd-annotation-radius-description = Dimensions the radius of an arc wall; it follows the wall.
ab-cmd-annotation-diameter-label = Diameter dimension
ab-cmd-annotation-diameter-description = Dimensions the diameter of the circle of an arc wall; it follows the wall.
ab-cmd-annotation-arc-label = Arc length dimension
ab-cmd-annotation-arc-description = Dimensions the length of an arc wall; it follows the wall.
ab-prompt-annotation-replace-find = Type the text to find
ab-prompt-annotation-replace-with = Type the new text
ab-cmd-view-color-rooms-label = Color rooms
ab-cmd-view-color-rooms-description = Colors the rooms of a plan view by name, department, area or any other value, with a legend.
ab-cmd-wall-shape = These points and values give no walls: a side would be shorter than a wall.
ab-cmd-outline-shape = These values give no shape: a side would be too short, or a polygon takes 3 to 64 sides.
ab-cmd-wall-tight = The arc is too tight for this wall: the inner face of an arc wall needs a radius of at least 5 cm. Use a larger radius or a thinner wall.
ab-cmd-wall-draw-label = Wall Shape
ab-cmd-wall-draw-description = Places walls in a shape (rectangle, polygon, circle or arc around a center), with an offset, a corner radius and the values of a wall, as one step.
ab-keyword-wall-offset = Offset
ab-keyword-wall-radius = Corner radius
ab-keyword-wall-join = Join
ab-keyword-wall-sides = Sides
ab-prompt-wall-offset = Offset from the drawn shape
ab-prompt-wall-radius = Corner radius
ab-prompt-wall-sides = Number of sides
ab-prompt-draw = Walls on { $storey }: { $step ->
        [corner] specify a corner
        [opposite] specify the opposite corner, or type width and depth
        [center] specify the center
        [vertex] specify a corner, or type the radius
        [side] specify the middle of a side, or type the radius
        [rim] specify a point on the circle, or type the radius
        [arc_start] specify the start of the arc
        [arc_far] specify the other end of the arc
        [arc_through] specify a point on the arc, or type the radius
        [tail] specify a point behind the start, on the line the arc leaves
        [fillet_first] click the first wall on the part that stays
        [fillet_other] click the other wall on the part that stays
        [pick_line] click beside a line: the wall goes along it, its inner side toward the click
        [pick_face] click beside a face: the wall stands against it, on the side of the click
        [path_start] specify the first point
        [path_next] specify the next point
        [path_more] specify the next point, or press Enter to finish
       *[arc_end] specify the end of the arc
    } { $shape ->
        [fillet] (corner radius { $radius })
       *[other] (thickness { $thickness }, { $bound ->
        [level] top { $top }
       *[free] height { $height }
    }, offset { $offset }{ $location ->
        [face] { "" }
        [exterior] , line exterior face
        [interior] , line interior face
        [core_center] , line core center
        [core_exterior] , line core exterior face
        [core_interior] , line core interior face
       *[other] , line center
    }{ $join ->
        [false] , corners not joined
       *[other] { "" }
    }{ $rounded ->
        [yes] , corner radius { $radius }
       *[other] { "" }
    }{ $shape ->
        [polygon] , { $sides } sides
        [polygon_outside] , { $sides } sides
       *[other] { "" }
    }{ $location ->
        [face] { "" }
       *[other] { $flip ->
            [true] , flipped
           *[other] { "" }
        }
    })
    }
ab-keyword-outline-rectangle = Rectangle
ab-keyword-outline-polygon = Polygon
ab-keyword-outline-circle = Circle
ab-keyword-outline-sides = Sides
ab-prompt-outline-sides = Number of sides of the polygon
ab-prompt-outline-point = { $shape ->
    [polygon] { $step ->
        [first] Polygon of { $sides } sides: specify the center
       *[second] Polygon of { $sides } sides: specify a corner
    }
    [circle] { $step ->
        [first] Circle: specify the center
       *[second] Circle: specify a point on it
    }
   *[rectangle] { $step ->
        [first] Rectangle: specify a corner
       *[second] Rectangle: specify the opposite corner
    }
}
ab-cmd-annotation-chain-label = Chain dimension
ab-cmd-annotation-chain-description = Dimensions between any number of anchors that continue each other on one line.
ab-cmd-annotation-baseline-label = Baseline dimension
ab-cmd-annotation-baseline-description = Dimensions of every anchor from the first one, on lines stacked above each other.
ab-cmd-annotation-ordinate-label = Ordinate dimension
ab-cmd-annotation-ordinate-description = Writes the distance of every anchor from the first one at the end of its extension line.
ab-cmd-annotation-dimension-style-label = Dimension style
ab-cmd-annotation-dimension-style-description = Sets the end mark, text height, decimals and unit of the dimensions of a view, or of every view when none is named.
ab-cmd-title-block-save-label = Save Title Block
ab-cmd-title-block-save-description = Makes or changes a title block type: its place on the paper and rows of your own.
ab-cmd-title-block-delete-label = Delete Title Block
ab-cmd-title-block-delete-description = Deletes a title block type; its sheets get the built-in one.
ab-cmd-sheet-set-title-block-label = Set Title Block of Sheets
ab-cmd-sheet-set-title-block-description = Gives the named sheets, or all sheets, a title block type.

# Bodies drawn in the project
ab-cmd-family-draw-label = Draw body
ab-cmd-family-draw-description = Draws a body in place: an outline raised by a height, straight or with a smaller or larger top. It becomes a family with the height as a parameter, placed where it is drawn.
ab-cmd-family-turn-label = Turn body
ab-cmd-family-turn-description = Draws a half section in the plan and turns it once about its left side. Up in the drawing is up in the body.
ab-cmd-family-sweep-label = Body along path
ab-cmd-family-sweep-description = Carries a section along a path drawn in the plan: a rectangle with a width and a height, or a circle. The corners are mitred, or rounded with corner_radius. It becomes a family placed where it is drawn.
ab-prompt-family-sweep-first = First point of the path
ab-cmd-family-draw-add-label = Add to body
ab-cmd-family-draw-add-description = Adds an outline raised by a height to the family of the selected component. Every component of that family changes.
ab-cmd-family-draw-cut-label = Cut hole
ab-cmd-family-draw-cut-description = Cuts an outline from bottom to top through the family of the selected component. Every component of that family changes.
ab-cmd-component-span-label = Component between points
ab-cmd-component-span-description = Places a component from each point to the next; its instance parameter Length takes the distance. Without a type it places a railed panel, whose posts repeat with the length.
ab-prompt-family-draw-first = First corner of the body
ab-prompt-family-turn-first = First corner of the half section; its left side is the axis
ab-prompt-family-draw-add-first = First corner of the added body
ab-prompt-family-draw-cut-first = First corner of the cut
ab-prompt-component-span-first = First point
ab-prompt-component-span-next = Next point ({ $count } so far), Enter to finish
ab-cmd-annotation-tag-match-label = Match tags
ab-cmd-annotation-tag-match-description = Gives the outline and the text of the selected tag to every other tag on the same kind of element.
ab-cmd-annotation-arrange-label = Move tags apart
ab-cmd-annotation-arrange-description = Gives each tag of a view that covers another text or a line of the drawing a free place near its element.
ab-cmd-analysis-settings-label = Climate and building values
ab-cmd-analysis-settings-description = Sets the climate, the U-values, the equipment and the glass the yearly figures are worked out with.
ab-cmd-analysis-energy-label = Yearly energy
ab-cmd-analysis-energy-description = Works out the energy of a year by month and room.
ab-cmd-analysis-carbon-label = Carbon of the building
ab-cmd-analysis-carbon-description = Lists the carbon of the materials and of the yearly energy.
ab-macro-empty = There is no step to make a macro of. Do something first; opening files and changing the view leave no step.
ab-macro-too-long = A macro has at most { $max } steps.
ab-macro-unreadable = This is not a macro this version can read.
ab-macro-select = The macro works on { $count } elements. Select that many, or a multiple.
ab-macro-select-first = The element the macro was recorded on is not here. Select elements and run it again.
ab-macro-missing = The project has no “{ $name }”, which the macro uses.
ab-macro-unknown = There is no macro called “{ $name }”.
ab-cmd-graph-save-label = Save node graph
ab-cmd-graph-save-description = Saves the nodes and wires of a graph in the project.
ab-cmd-graph-delete-label = Delete node graph
ab-cmd-graph-delete-description = Deletes a node graph; the elements it made stay.
ab-cmd-element-renumber-along-label = Renumber Along a Line
ab-cmd-element-renumber-along-description = Numbers rooms, doors, columns and other elements in the order a line passes them.
ab-prompt-renumber-first = Start of the line through the elements
ab-prompt-renumber-next = Next point ({ $count } so far), Enter to number
ab-cmd-key-table-save-label = Save key table
ab-cmd-key-table-save-description = Keeps a table of keys, such as room names, with the values their elements should have.
ab-cmd-key-table-delete-label = Delete key table
ab-cmd-key-table-delete-description = Deletes a key table. The elements keep their values.
ab-cmd-key-table-apply-label = Apply key table
ab-cmd-key-table-apply-description = Gives the elements the values of their keys.
ab-cmd-key-table-not-found = There is no key table named { $name }.
ab-cmd-annotation-restore-label = Restore dimension
ab-cmd-annotation-restore-description = Moves the elements of a locked or equal dimension until it has its lengths again.
ab-cmd-dimension-holds = A locked or equal dimension prevents this: an element cannot go where the dimension needs it. Set the dimension free first.
ab-cmd-element-split-layers-label = Split into layers
ab-cmd-element-split-layers-description = Makes one wall or floor of each layer outside the core, where the layer is now.
ab-cmd-no-layers-to-split = Nothing here can be split: choose straight walls or floors whose type has layers outside its core.
ab-cmd-nothing-to-skin = Choose roofs, vaults, domes or walls first; a curtain wall already has its panels.
ab-cmd-skin-set-label = Glass Roof or Cladding
ab-cmd-skin-set-description = Turns roofs, vaults and domes into glass on bars and puts cladding panels in front of walls, with the grid of a curtain wall type; also changes or removes them.
ab-type-wall-glass-roof = Glass Roof
ab-type-wall-cladding = Cladding

ab-cmd-no-lamp = This type gives no light.
ab-cmd-electric-settings-label = Electrical settings
ab-cmd-electric-settings-description = Sets the shares of the load drawn at the same time, the light wanted in rooms and the phases of panels.
ab-cmd-panel-balance-label = Even out phases
ab-cmd-panel-balance-description = Moves the circuits of a panel to other slots so that its phases carry about the same.
ab-cmd-light-layout-label = Lay out lamps
ab-cmd-light-layout-description = Gives rooms the rows of lamps that light them as much as wanted, in place of the lamps they have.
ab-cmd-panel-report-label = Report on panels
ab-cmd-panel-report-description = Lists the connected load, the demand, the phases and the main breaker of every panel.
ab-cmd-light-report-label = Report on lighting
ab-cmd-light-report-description = Lists the light of every room against the light wanted.
ab-cmd-detail-insert-label = Place detail
ab-cmd-detail-insert-description = Places the items of a detail of the library in a plan or drafting view.
ab-cmd-view-detach-label = Detach view
ab-cmd-view-detach-description = Draws what a view shows as a drafting view of its own, which the model no longer changes.
ab-cmd-view-check-source-label = Compare with source view
ab-cmd-view-check-source-description = Tells whether the view a detached drawing was made from draws something else now.
ab-cmd-keynote-set-label = Set keynote
ab-cmd-keynote-set-description = Adds a keynote to the project or changes one.
ab-cmd-keynote-delete-label = Delete keynotes
ab-cmd-keynote-delete-description = Takes keynotes out of the project; their keys stay in the drawings.
ab-cmd-keynote-not-found = The project has none of these keynotes.
ab-cmd-detail-keep-component-label = Keep detail component
ab-cmd-detail-keep-component-description = Keeps lines, regions and masks as a component of the project. With the name of one that exists it changes in every place.
ab-cmd-detail-delete-component-label = Delete detail component
ab-cmd-detail-delete-component-description = Deletes a detail component of the project that no drawing shows.
ab-cmd-detail-follow-label = Follow element
ab-cmd-detail-follow-description = Lets detail items of a view move and turn with an element of the model, or stay in place again.
ab-cmd-detail-part-not-found = The project has no such detail component.
ab-cmd-detail-part-empty = Select lines, regions or masks for the component.
ab-cmd-detail-part-used = The component still stands in { $count } places. Delete those first.
ab-cmd-detach-size = The view draws { $items } items; a detached drawing has 1 to { $most }. Crop the view to a smaller part first.
ab-cmd-system-pressure-label = Pressure losses
ab-cmd-system-pressure-description = Reports what ducts and pipes lose on the way to every terminal, the fan or pump that is needed and what has to be throttled.
ab-cmd-egress-report-label = Check fire safety
ab-cmd-egress-report-description = Reports the way out of every room over the stairs, the widths of doors and stairs for the people, the exits of each storey, and the fire zones with what does not hold between them.
ab-cmd-egress-set-zone-label = Set fire zone
ab-cmd-egress-set-zone-description = Puts rooms into a fire zone, or takes them out of theirs.
ab-cmd-classification-set-label = Give Classification Code
ab-cmd-classification-set-description = Gives categories, element types or elements a code of a classification system, which goes into the IFC file; without a code they lose it.
ab-cmd-requirement-set-label = Set Requirement for the IFC File
ab-cmd-requirement-set-description = Adds or changes a rule of the project: a property, an attribute, a classification code or a material the elements of a category must have in the IFC file.
ab-cmd-requirement-delete-label = Delete Requirements for the IFC File
ab-cmd-requirement-delete-description = Deletes rules of the project for its IFC file by their numbers.
ab-cmd-plant-label = Planting
ab-cmd-plant-description = Sets plants at even distances along a line or all over an area, on the ground as it lies.
ab-prompt-plant-first = Start of the row, or a corner of the area
ab-prompt-plant-next = Next point, or Enter; close the outline to fill it
ab-cmd-plant-count = There is room for { $count } plants here. Set between 1 and 2,000 of them at once.
ab-cmd-price-list-not-found = There is no price list named { $name }.
ab-cmd-no-bill = The project has no bill of quantities to keep.
ab-cmd-price-list-use-label = Use Prices of List
ab-cmd-price-list-use-description = Gives the work items the prices a list of the price library has for their codes.
ab-cmd-price-list-take-label = Add Works to Bill
ab-cmd-price-list-take-description = Makes work items of works in a list of the price library.
ab-cmd-price-list-delete-label = Delete Price List
ab-cmd-price-list-delete-description = Deletes a list of the price library; the bill keeps its prices.
ab-cmd-bill-keep-label = Keep Bill of Quantities
ab-cmd-bill-keep-description = Keeps the bill with its quantities and prices as it is, to compare later ones with it.
ab-cmd-bill-compare-label = Compare Bill of Quantities
ab-cmd-bill-compare-description = Sets the bill beside price lists and kept bills, work by work and in total.
ab-cmd-share-hangers-label = Shared Hangers
ab-cmd-share-hangers-description = Hangs runs beside each other on channels they share, or gives them hangers of their own again.
ab-cmd-two-runs = Select two or more ducts, pipes or trays that run beside each other.
ab-cmd-panel-protection-label = Check of the Breakers
ab-cmd-panel-protection-description = Works out the current of a short circuit at every panel and circuit and checks the breakers and conductors with it.
ab-cmd-panel-protect-label = Protect Circuits
ab-cmd-panel-protect-description = Gives circuits the devices for residual current and the conductors that the check of the breakers asks for.

ab-cmd-work-item-analyze-label = Analyze Unit Price
ab-cmd-work-item-analyze-description = Keeps the labor, the materials and the machines one unit of a work takes, with overhead and profit, and gives the work the price they make.
ab-cmd-reprice-label = Change Prices in Analyses
ab-cmd-reprice-description = Changes the price of labor, materials or machines in every unit price analysis, typed or from a price list.
ab-cmd-payment-save-label = Save Payment
ab-cmd-payment-save-description = Makes an interim payment that goes on from the last one, or changes how far the works of one are done, its tax and its deductions.
ab-cmd-payment-delete-label = Delete Last Payment
ab-cmd-payment-delete-description = Deletes the last interim payment.
ab-cmd-contact-set-label = Set Person
ab-cmd-contact-set-description = Adds a person to the project or changes one, by the e-mail address.
ab-cmd-contact-delete-label = Delete Person
ab-cmd-contact-delete-description = Takes a person out of the project.
ab-cmd-no-ceiling-grid = No ceiling has a grid. Give the ceiling type a tile size first.
ab-cmd-room-set-tiling-label = Tile Rooms
ab-cmd-room-set-tiling-description = Lays tiles on the floor or the walls of rooms; without a length the surface has none.
ab-cmd-ceiling-center-grid-label = Center Ceiling Grid
ab-cmd-ceiling-center-grid-description = Moves the grid of ceilings so that the cuts at opposite walls are even and as wide as they can be.
ab-cmd-ceiling-align-fixtures-label = Align Fixtures to Ceiling Grid
ab-cmd-ceiling-align-fixtures-description = Moves the lamps, grilles and sprinklers under ceilings with a grid to the middle of its panels.
ab-cmd-storey-set-typical-label = Set Typical Storey
ab-cmd-storey-set-typical-description = Makes a storey the same as another storey of its building, so it changes with it; without another storey it stands on its own again.
ab-cmd-storey-add-typical-label = Add Typical Storeys
ab-cmd-storey-add-typical-description = Adds storeys above a storey that are the same as it and change with it. What is above moves up.
ab-cmd-typical-edited = { $storey } is the same as { $name }. Change this on { $name }, or let { $storey } stand on its own.
ab-cmd-typical-chain = A storey cannot follow { $name }: a typical storey stands on its own and is in the same building.
ab-cmd-typical-not-empty = { $name } is not empty (elements: { $count }). Say that they may be replaced.
ab-cmd-typical-count = Add at least 1 and at most { $most } storeys at once.
ab-cmd-programme-set-label = Set Construction Programme
ab-cmd-programme-set-description = Keeps the construction programme: tasks with working days that follow each other, and the elements each builds.
ab-cmd-programme-draft-label = Draft Construction Programme
ab-cmd-programme-draft-description = Makes a first construction programme from the model, storey by storey from the foundations to the furnishings.
ab-cmd-programme-report-label = Construction Programme Report
ab-cmd-programme-report-description = Tells the days of each task, which of them are critical and how many elements they build.
ab-cmd-programme-export-label = Export Construction Programme
ab-cmd-programme-export-description = Writes the tasks with their days to a CSV file.
ab-cmd-programme-there = The project has a construction programme. Say that it may be replaced.
ab-cmd-programme-empty = There is nothing to build, or the project has no construction programme.
ab-programme-unsound = Every task needs a name, a date is written as 2027-03-01, the week needs a working day, and tasks must not wait for each other in a circle.
