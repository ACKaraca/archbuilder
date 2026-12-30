# Editing behavior

How ArchBuilder behaves while a person points, drags, types and joins. This is the single source for
the 0.2.0 editing work ([epic](https://github.com/ACKaraca/archbuilder/issues/130)). Where the code
differs, the code is wrong. Sizes are logical pixels and are multiplied by the display scale.

## 1. Words

| Word | Meaning |
|---|---|
| held | an element the person drags, or whose value is typed |
| peer | a wall whose end shares a corner with an end of the held wall |
| collinear peer | a peer that runs on in the same line, such as the other half after a split |
| rider | a wall whose end rests on the body of the held wall (the stem of a T) |
| carrier | a wall on whose body an end of the held wall rests |
| corner | derived: exists exactly while two wall ends, or an end and a baseline, coincide within tolerance and neither end is disallowed |
| join | a stored relation between two bodies that makes them read and count as one |
| cut | a stored relation in which one body removes space from another |

## 2. General rules

1. **What you hold is what moves.** An unheld wall never turns. It may only get longer or shorter along
   its own line, and only to keep a corner that existed when the gesture began.
2. **The program never closes a gap by itself.** Corners follow from where ends are.
3. **See it before you release.** The preview and the command use the same function, checks included.
   A normal preview whose command is then refused is a defect. An impossible result is drawn in the
   warning color with a one-line reason at the pointer; releasing it changes nothing and adds no undo
   step.
4. **One gesture, one undo step.** Undo and redo say what they changed.
5. **Escape climbs down one rung per press:** typed text, held locks and guides, the gesture (restored
   exactly), one step of the tool, the tool, the selection. A right click during a gesture cancels it
   and opens no menu. Escape never undoes what is committed.
6. **What is drawn can be selected.**
7. **Full precision inside, readable numbers outside.** A rounded display is never written back.
8. **Nothing about geometry is a modal dialog.**

## 3. Dragging

1. A click selects. A press-drag on an element that is **already selected**, or on a handle, moves it and
   never starts a selection box. This holds inside area elements too: a selected floor moves by a drag
   anywhere on it. The topmost element under the pointer decides.
2. A selection box starts only where nothing selected is under the pointer: on empty space or on an
   unselected element. Shift and drag starts one anywhere, also on a selected element, and adds to the
   selection.
3. A drag starts after 6 px. A shorter travel is a click, also with Ctrl or Shift.
4. Every kind the move command accepts can be dragged. There is no separate list of draggable kinds.
5. Area elements (room, floor, ceiling, roof) are picked last. A room has no body of its own, its walls
   define it: a drag on a selected room moves its label and starts no selection box.
6. While dragging: the element is drawn at its new place, the original is dimmed, and live distances to
   the nearest references are shown.
7. The part that was grabbed is the part that snaps: the nearest end or corner within 12 px of the
   press, else a face, else the center line, else the center. It is marked on the preview, and the snap
   label names both sides.
8. A door or window slides along its wall. It changes its host only while the pointer is inside another
   wall and more than 0.30 m and 20 px away from the old one; the new host is highlighted.
9. The view pans when a drag comes within 24 px of its edge.
10. Arrow keys nudge by a fixed model distance, independent of zoom. Nudges in a row are one undo step.

### 3.1 Walls that meet

| Gesture | Peer | Collinear peer | Rider | Carrier |
|---|---|---|---|---|
| End drag | stays, the corner opens | stays, a gap opens; dragging into it is refused | its foot follows by length; beyond the new extent it stays and its corner opens | never changes |
| End drag, corner taken along | shifts parallel to itself so that its end is at the new corner; its far corners are kept by length, one level deep | the shared point slides: one longer, the other shorter | as above | as above |
| Whole move | follows by length | stays, a step appears | follows by length | never changes; the held end slides along it |
| Whole move, neighbors left | unchanged | unchanged | unchanged | unchanged |
| Typed length | stays, the corner opens | stays | as end drag | never changes |

- A whole move of one wall with a peer, rider or carrier is locked to the normal of the wall. The label
  shows the real offset. A wall without them, or several held walls, move freely.
- **Space** toggles "corner taken along" in an end drag and "neighbors left" in a whole move. The
  toggle ends with the gesture.
- When both walls of a corner are selected, the corner has one handle and both walls may turn.
- Pinned walls and curved walls that are not held never change: the corner opens and is marked, the
  gesture is not refused. A pinned wall cannot be held; the pointer says why.
- Disallowed ends, other storeys and other phases are never neighbors.
- Every wall that changes is previewed. Corners that open or close are marked. A chip at the pointer
  counts them and names the key, for example "1 follows · 1 opens · Space: take the corner along".
- Detection of peers, riders and carriers uses the true arc of a curved wall, not its chord.

### 3.2 Splitting

The two lengths are shown before the click and can be typed. A split inside a door or window is refused
before the click. Both halves stay selected and are independent from then on (3.1).

### 3.3 Curved walls

| Handle | Moves | Stays |
|---|---|---|
| end | the end along its circle; sweep 1° to 337° (the largest stored bulge) | center, radius, other end |
| middle | the radius | both ends |
| center | the whole wall | radius, sweep |

Radius, angle and arc length are shown while drawing, while dragging and in the properties, and each
can be typed. Radius keeps both ends; angle and arc length keep the center and one end. The raw arc
ratio is not shown. Doors on the arc keep their place; one that would fall off makes the result
impossible. Snapping, joining and door handles use the true arc.

## 4. Keys

| Key | During a tool or drag | Idle |
|---|---|---|
| Tab, Shift+Tab | next, previous field of the value box; keeps what was typed | next, previous candidate under the pointer |
| Space | drag of existing elements, nothing typed yet: the toggle of 3.1. Placing: flip or turn. After typing began: text | repeat the last command |
| Shift | keep the present direction or guide | click: add to the selection; drag: selection box anywhere |
| Ctrl | copy, in whole moves only | toggle in the selection |
| Alt | suspend snapping; free angle on the rotation handle, which steps by 15° | |
| F3 | snapping on or off | same |
| F4, Shift+F4 | next, previous snap candidate | |

- AltGr counts as no modifier. A modifier pressed while the mouse rests updates the preview at once,
  and the release does what the preview last showed.
- Letter shortcuts accept "ı" and "i" as I.

## 5. Values

1. The box holds the number only; the unit stands beside it and follows the project unit. Focus selects
   everything. Leaving an untouched box changes nothing and adds no undo step.
2. One parser serves the canvas and the properties: comma or point as decimal mark, any length unit,
   `+ - * /` and parentheses with a unit per term.
3. The reading is echoed under the box before Enter: "= 4,20 m (was 3,80 m)". Text that could be a
   grouped thousand in the interface language offers the other reading.
4. In fields that cannot be negative, a leading `+` or `-` is a change. In signed fields it is a sign.
5. A shown value that hides more than 0.001 mm of rounding starts with "≈" on screen; hovering shows
   the full value and a click offers to set it exactly. Sheets carry no mark.
6. Invalid text stays in the box with the reason. Nothing changes until it is valid.
7. Several selected elements with different values show "mixed"; typing applies to all in one step.

### 5.1 Length and distance are different numbers

- **Wall length** runs along the selected wall and changes only that wall.
- **Clear distance** runs from face to face to the nearest parallel wall on each side; typing it moves
  the selected wall as a whole move, so the room changes size.

Fixed end for a typed length, first match wins: the end opposite the dragged or clicked handle; the end
whose pin mark was clicked; the joined end when only one is joined; the end farther from the click that
selected the wall; the start. The fixed end carries a pin mark and the moving end an arrow, before
anything is typed; clicking the other mark swaps them.

### 5.2 Temporary dimensions

| Element | Shown when selected |
|---|---|
| wall | its length; clear distance to the nearest parallel wall on each side |
| curved wall | radius, angle, arc length; distance from the center to the nearest references |
| door, window | distance to the next opening or wall face on both sides; width |
| column, furniture | nearest face in both directions of its own axes |
| beam, floor edge, others | nearest parallel reference on each side |

- In plan and in 3D, where they lie on the work plane.
- The end dot of a dimension can be dragged to any face, axis, center or corner; a click on it steps
  near face, center line, far face. The choice is kept while the element stays selected.
- A mark beside the value makes the dimension permanent; the ends of a permanent dimension can be
  dragged to other references as well.
- Labels never cover handles.

## 6. Snapping

1. A typed value or a held direction is never overruled; candidates are projected onto what is still
   free.
2. The first class with a candidate within its reach wins; inside a class the nearest wins.

| # | Class | Reach |
|---|---|---|
| 1 | wall ends, face corners, grid crossings, column corners and centers | 10 |
| 2 | crossings of edges and guides | 8 |
| 3 | middle of an edge; center of a room, circle or arc | 6 |
| 4 | perpendicular foot, tangent point, extension, from the start of the gesture | 6 |
| 5 | on a face, center line or grid line | 6 |
| 6 | guide through a rested point; 15° directions | 6 |
| 7 | grid and round values | always |

Columns, floors and roofs attract by their edges too: their corners (class 2; a column's stay in
class 1), the middles of their edges (class 3) and the edges themselves (class 5).

3. The present candidate stays until another is 3 px better or the pointer leaves its reach by 3 px.
4. When several class 1 points lie within 6 px, the one of the same kind as the thing being placed wins:
   an axis takes the wall end, a face takes the face corner.
5. Guides come from at most three points the pointer rested on, the start of the gesture and the fixed
   end; never from every wall.
6. A wall end placed on a face, edge or center line of another wall lands on its baseline, so that the
   room closes.
7. A shaped marker and a short name ("Midpoint", "On Wall-3") are shown, only while a point is asked
   for or a drag is running.

## 7. Bodies that meet

1. **Not joined.** The body that the cutting plane cuts is in front of what lies below it. When both are
   cut, both outlines are complete and the lines of the lower one are hidden inside the upper one, in
   the order column, beam, wall, floor.
2. **Overlap.** Two unjoined bodies sharing more than 1 mm of depth and 0.0001 m³ carry a thin hatch on
   screen, never on paper. The status line counts them and opens a list with Join, Leave and Show.
   Quantities are not reduced; affected rows are marked with the shared volume.
3. **On placing or dropping** into another body, a small offer appears at the spot: Join or Leave.
   Leave is stored for the pair and is not asked again; so is an explicit separation.
4. **Joined.** Between bodies of the same material there is no line. Between different materials there
   is one line, and the body with priority is complete. Shared volume is counted once.
5. **Priority inside a join** is decided per layer: the layer function first (structure before
   insulation before finish), then the table, then the older element. It can be swapped per pair.

| Pair | Runs through |
|---|---|
| column and wall, column and beam, beam and wall | column, column, beam |
| floor with wall, beam or column | floor |
| roof and wall | roof |
| roof with column or beam | column or beam |
| beam and beam | the deeper one |
| parallel walls | the thicker one; its openings cut the other |

6. A join whose bodies no longer touch **sleeps**: no effect, no message, listed as inactive, and it
   works again when they touch. Deleting a partner deletes it. Copying both partners copies it.
7. **Cut** removes the space of one body from another in every view, in quantities and in exchange
   files. Without the cutter the body heals.
8. The commands are join, separate, swap priority, cut and remove cut, for the canvas, the command line
   and the assistant. Nothing is joined unless one of them is used; wall corners are not joins.
9. Exchange: bodies are written already resolved, with the matching relation, so that a reader never
   subtracts twice.

### 7.1 Corner tool

Pick a corner, step through the arrangements with previous and next, apply. The list is finite, has no
repeats and covers butt in each order, miter, square and no join, for any number of walls. The result is
stored for that corner only. A miter longer than three times the larger thickness falls back to butt.
Without a choice: at a T the continuous wall runs through; at an L walls of the same build-up are
mitered, otherwise the wall with priority, then the thicker one, runs through.

### 7.2 Face regions

- A region is a closed outline on a named face (side, top, end, reveal), kept in the coordinates of that
  face, with a material. A whole face is a region without an outline.
- What is visible is the outline clipped to the face, less openings and joined areas. Clipping never
  deletes it: a region that is hidden comes back when the wall grows again.
- Changing the type keeps regions; splitting the wall divides them; the later one wins where two overlap.
- Painted areas and the remaining finish add up to the net face in every takeoff.

### 7.3 Modeling in place

"In-Place Element" asks for a name and a category and opens a session. The rest of the model steps back
and still attracts the pointer; its tools wait until the session ends. **Finish** puts one element into the
project as one undo step; **Cancel** leaves the project as it was. A double click on such an element, or
"Edit in place" in its context menu, opens a session on it. The menu offers it for a body drawn in the
plan too.

- **Work plane.** Outlines lie on the level of the storey, on the active work plane, or on a picked face of
  any element, level, upright or slanted, and the plane can be moved out from it.
- **Forms.** Extrusion, blend, revolve, sweep and sweep between two sections, each solid or void. A form
  asks for its outlines one after the other; `Enter` goes on and makes it. An outline inside another is a
  hole. Lines, rectangles, polygons, circles, arcs through three points, smooth lines and the outline of a
  face are drawn; two typed numbers are a point or the size of a rectangle, one is a length or a radius.
- **Sections** are drawn on the plane across the start or the end of the path in a 3D view, or taken from
  the window: a rectangle, a circle, a rounded rectangle or an angle with its sizes.
- **Handles.** The one selected form has an arrow at each end, a square on each straight side, and one for
  its angle or its climb; dragging its body moves it. All in steps of 1 cm or 1 degree, with the forms cut
  and joined while dragging. The window has every number to type.
- **Move, Rotate, Mirror** take points or a typed value; with a number of copies they make a row or a
  ring instead. **Edit outline** opens the outline, the section or the path again.
- **Undo** steps back inside the session, form by form. `Escape` ends the running step and never the
  session.
- **Ready starts** put the forms of a leaning, tapered or wave wall, a wall with openings or niches, a
  twisted tower, a shell, a bench, a table, a shelf, a reception desk or a planter where the next click is.

## 8. Rooms

1. A curved wall bounds a room like any other.
2. A room is selected by its fill in plan, also when it is not enclosed (by its mark), and by its volume
   in 3D when volumes are shown. The label is an object of its own; outside the room it has a leader.
3. Selecting a room that is not enclosed highlights where its boundary is open.
4. When a wall moves across the point of a room, the room keeps its space if at least 60 % of its
   walls still bound one region without another room. Otherwise the notice names it.
5. A wall end closer than 0.5 m to another wall without forming a corner is marked on screen, with the
   reason and a one-click fix.

## 9. Tools and panels

1. **Wall tool.** One tool with the shapes line, rectangle, polygon (inscribed, circumscribed), circle,
   arc (start-end-radius, center-ends, tangent, corner fillet), pick lines and pick faces. Options:
   chain, offset, corner radius, height or top level, position line, corner joining. For closed shapes
   the position line is read against the enclosed side, whichever way the shape is drawn.
2. Floors, roofs, ceilings and room separation use the same shapes.
3. One job per place: the status line names the step and the keys; the options strip, of fixed height,
   holds the options of the running tool or the quick commands of the selection; the value box holds
   numbers; the chip at the pointer holds at most two keys.
4. The tab of a selected kind is offered but never takes over the present tab, and nothing above the
   drawing changes height.
5. **Panel docking.** The shaded area is exactly where the panel lands, computed by the real layout, with
   a short label. Targets: tab strip (at a position), four edge bands of a group (25 %, 32 to 160 px),
   its center (as a tab), the edges of the window (16 px), outside (a window of its own). Ctrl forces a
   window of its own. Nothing moves before release; Escape cancels. The same moves are in the menu of
   the panel. A minimum of 180 × 120 px is kept.
6. **Workspaces.** The present layout is always saved and returns at the start. A named workspace
   changes only through Update, and a dot shows that the present layout differs from it. Save as,
   Update, Reset, Rename, Delete, export and import. Panels off screen are brought back.
7. **Touchpad.** Two fingers pan, pinch and Ctrl+scroll zoom, a mouse wheel zooms.
8. **Assistant key.** Masked field with Save, Test, Replace and Remove; only the last four characters
   are shown after saving; kept in the credential store of the signed-in user on this machine. Without a
   store it lasts for the session. It never reaches a document, setting, log or error text.
9. **After every command** the changed elements flash once and the notice names the action and its side
   effects; an arrow at the edge of the view points to changes outside it.

## 10. Acceptance scenarios

Fixture **Room R**: four walls 0.20 m thick on their center lines, A (0,0)-(5,0), B (5,0)-(5,4),
C (5,4)-(0,4), D (0,4)-(0,0), in meters; the inner clear size is 4.80 × 3.80.

Each is given / action / expected. Numbers are exact unless a tolerance is stated. "Ghost" is the
preview before release.

**A1 Shorten at a corner.** Given Room R, A selected. Drag A's end handle from (5,0) to (4,0).
Ghost: A only, one open-corner marker at (5,0), chip "0 follow · 1 opens". After: A (0,0)-(4,0);
B, C, D unchanged to the last digit. One undo step restores.

**A2 Take the corner along.** As A1, press Space once during the drag. Ghost: chip reads the
switch; B and C ghosted. After: A (0,0)-(4,0), B (4,0)-(4,4), C (4,4)-(0,4), D unchanged. No wall
changed direction.

**A3 Split halves.** Given a wall (0,0)-(9,0) split at x = 5. Select the first half, drag its
end to (4,0). After: halves (0,0)-(4,0) and (5,0)-(9,0); the gap is 1,00. Repeat with Space: halves
(0,0)-(4,0) and (4,0)-(9,0).

**A4 Into the other half.** As A3, drag the end to (6,0) without Space. Ghost in the warning
color, reason names the other half. Release changes nothing and adds no undo step.

**A5 Rider follows a turn.** Given A (0,0)-(5,0) and P (2,0)-(2,3). Select A, drag its end to (5,1).
After: A (0,0)-(5,1); P (2,0.4)-(2,3).

**A6 Rider left behind is said.** Given A5's start. Drag A's end to (1.5,0). After: A (0,0)-(1.5,0),
P unchanged; the ghost had one open marker at (2,0); the notice names P.

**A7 Whole move, locked.** Given Room R, A selected. Drag A's body with a pointer travel of
(0.7,-0.5). Ghost label "0,50 m". After: A (0,-0.5)-(5,-0.5), B (5,-0.5)-(5,4), D (0,4)-(0,-0.5),
A's length 5,000.

**A8 Whole move, alone.** As A7 with Space. After: A (0.7,-0.5)-(5.7,-0.5); B and D unchanged; two
open markers were shown.

**A9 Typed length, one free end.** Given A (0,0)-(5,0) and B (5,0)-(5,4) only. Select A; the pin
glyph is at (5,0). Click the length label, type 4,2, Enter. After: A (0.8,0)-(5,0); B unchanged.

**A10 Typed length, both ends joined.** Given Room R. Click A at x = 4.5; pin glyph at (0,0). Type
5,3: ghost shows 0,30 beyond B and the status line says that the corner with B opens. Enter: A (0,0)-(5.3,0), B unchanged.
Undo, click the other glyph, type 5,3: A (-0.3,0)-(5,0).

**A11 Clear distance.** Given Room R, A selected, interface in Turkish. The label between
A and C reads "3,80" with ticks on the inner faces; the unit stands outside the box. Click it: box
holds "3,80", all selected. Type 4, Enter: A (0,-0.2)-(5,-0.2), B (5,-0.2)-(5,4), D (0,4)-(0,-0.2);
the label reads 4,00. "400 cm", "4000mm", "4 m" and "3,8+0,2" give the same. Enter on an untouched
box: no command, undo list unchanged.

**A12 Pinned follower.** Given Room R, B pinned. Move A as in A7. After: A (0,-0.5)-(5,-0.5),
D follows, B unchanged; the ghost marked (5,0) with a pin; no error.

**A13 Column drag.** Given a 0.40 x 0.40 column at (2,2), selected. Drag by (1,0). Ghost
follows with two distances to the nearest faces. After: column at (3,2). With the column not
selected, the same press-drag draws a selection box and moves nothing.

**A14 Snap classes.** Given a wall (0,0)-(5,0), wall tool asking for a point, 100 px per meter.
Pointer 8 px from the middle and 1 px from the face: label "On Wall-1", point on the wall. Pointer
5 px from the middle: "Midpoint", point (2.5,0). Pointer 9 px from the end: "End", point (5,0). Moving
1 px back and forth across a class boundary does not change the label (stickiness).

**A15 Wall end meets a face.** Given Room R. Draw a wall from C's inner face at (2,3.9) down;
click with the pointer at (2,0.11), on A's inner face. After: the new wall ends at (2,0), label read
"Meets Wall A"; rooms placed left and right of it are both enclosed.

**A16 Arc end.** Given an arc wall from (0,0) to (4,0), center (2,0), radius 2, sweep
180° through (2,-2). Drag the end handle to the direction 315° from the center. During the drag the
label reads radius 2,00, angle 135°, length 4,71. After: end (3.414,-1.414) within 0.001, center and
radius unchanged, bulge 0.668. Properties show radius, angle and arc length; leaving them untouched
writes nothing.

**A17 Rooms with arcs.** Given walls (0,0)-(4,0), (4,0)-(4,3), (0,3)-(0,0), all 0.20 thick, and
a half-circle wall from (4,3) to (0,3) bulging away. A room placed at (2,2): enclosed, area
16,69 m2 within 0,02, gross 18,28 within 0,02. Given two half-circle walls of radius 3 forming a
circle: enclosed, area 26,42 within 0,03.

**A18 Selected means movable.** Given Room R with a room and a floor. Click at (2.5,2): the topmost of
them is selected and its outline highlighted. With the floor selected, press-drag from (2,2) to (3,3):
the floor moves by (1,1) and no selection box appears. Undo. The same drag with Shift draws a selection
box and moves nothing. With the room selected, the same drag moves only its label; the room's point and
the walls are unchanged.

**A19 Room keeps its space.** Given Room R and a 0.10 partition P (3,0)-(3,4); room 101 with point
(2.8,2), room 102 with point (4,2). Move P to x = 2.5. After: 101 is the left room, 8,93 m2; 102 the
right, 8,93 m2; none redundant; the notice says 101 was re-seated; one undo step restores both.

**A20 Overlap and join.** Given a wall (0,0)-(5,0), 0.20 thick, 3.00 high, and a column
0.40 x 0.40 x 3.00 centered at (2.5,0), not joined. Plan: column outline complete, no wall line
inside it, hatch on the overlap; status "1 overlap"; wall volume 3,000 m3 with the mark "0,24 m3 also
counted in Column". Join: wall net volume 2,760 m3; same material: no line between them, different
material: one line, the column's outline complete. Unjoin: back to 3,000 and the mark.

**A21 Cut height.** Given the same wall 1.00 high and the column 3.00 high, cut plane at 1.20,
not joined. Plan: the column is cut and in front; the wall is drawn as seen below with its lines
hidden inside the column outline. Swap the heights: the wall is in front.

**A22 Corner arrangements.** Given three walls meeting at one point. Corner tool, click the
node: the first arrangement is ghosted; "next" walks a finite list without repeats and returns to
the first; apply stores it for this node only; the other ends of the three walls are unchanged.

**A23 Rectangle by clear size.** Wall tool, rectangle, location line "inner face". Click (0,0),
type 3,45 Tab 4,20 Enter, with the pointer in any quadrant. After: four walls whose inner faces
enclose exactly 3,450 x 4,200; a room placed inside has that area, 14,49 m2.

**A24 Panels.** Drag the Properties tab to the left edge band of the window: the shaded
rectangle is where the panel lands, to the pixel, with the words of the action. Esc during the drag:
layout unchanged. Save the layout under a name, move two panels, choose "reset to saved": the saved
arrangement returns. Quit and start: the last live arrangement returns.

**A25 Large window.** On a display wider than 2048 px (3840 x 2160), maximize and go full
screen. The viewport keeps drawing; no "rejected" line appears in the log; resizing to 5000 px wide
on a device that cannot do it shows one notice and the last good size, not a frozen picture.

**A26 Paste and key.** Copy text in another program, paste into a Properties text field and
into the assistant's key field: the outside text arrives. The key field is masked, shows only the
last four characters after saving, and the key is not in the settings file, the document or the log.

**A27 Scale 200 %.** On a display at 200 %, select a wall: the end handles are 9 logical points
wide; a press 6 points from a handle's center takes it; a press that travels 5 points is still a
click; the snap reach of an end is 10 points; the click area of a distance value covers its text.

**A28 Turkish keyboard.** Interface in Turkish. Typing "ıs" starts Isolate. "3,5" in a length field
is 3,500. "3,5;4,2" as a point is (3.5,4.2). In a millimeter project "1.250" shows the echo
"= 1,25 mm · or 1250 mm?" in the warning color. Holding AltGr during a drag neither copies nor
switches snapping off.

**A29 Touchpad.** Two-finger scroll down and right moves the plan up and left by the same pixels.
Pinch zooms at the pointer. Ctrl+scroll zooms. A wheel mouse zooms. During a wall drag, two-finger
scroll moves the plan and the drag goes on.

**A30 Shaky click.** Ctrl+press on an unselected wall, move 5 logical px, release: the wall is added
to the selection; no element is created or moved; the undo list is unchanged.

**A31 Ghost equals result.** Given a 5 m wall with a door from 4.0 to 4.9 along it. Drag the
far end to shorten the wall to 4.5: the ghost is in the warning color with "Door D1 would be cut".
Release: nothing changes, no error dialog, no undo step. In a test, 1000 random end drags and moves
on a fixture: whenever the ghost was normal the command succeeded with the ghost's geometry.

**A32 Keys repaint.** Drag a wall, hold the mouse still, press Ctrl: the ghost changes to a copy and
the pointer shows a plus without any pointer move. Let Ctrl go: it changes back. The release does
what the ghost last showed.

**A33 Outcome trace.** After A7, press Ctrl+Z with A scrolled out of view: an arrow at the viewport
edge reads "3", the notice reads "Undone: Moved Wall A by 0,50 m · 2 walls follow"; a click on it
frames the three walls.

**A34 Split at a door.** Given the wall of A31. Split at 4.5 along it: refused before the click
(marker in the warning color, the door's name); at 3.0: two walls, the door on the second at 1.0 to
1.9 along it, both selected, each end handle moves only its own wall (A3).

**A35 Face region.** Given a wall face 5.00 x 3.00 with one door 0.90 x 2.10. Split the face at
1.20 above the base over its full width and paint the lower band. Takeoff: painted
5.00 x 1.20 - 0.90 x 1.20 = 4,92 m2; remaining base finish 15,00 - 1,89 - 4,92 = 8,19 m2; sum plus
door equals 15,00. Shorten the wall to 4.00: painted 3,72 m2 (door still inside), the region is
still listed. Lengthen back to 5.00: 4,92 m2 again.
