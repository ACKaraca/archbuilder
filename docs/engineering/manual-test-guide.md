# Manual test guide

One document to test everything the current `main` can do by hand: in the desktop application, in
the headless CLI and through IFC round trips. It is for a person who has not used ArchBuilder
before. The gate that a machine runs is in [the acceptance runbook](acceptance-runbook.md); this
guide is what a person adds to it.

How to read a test: the steps are numbered, the line that starts with **Expect** is the result, and
the line that starts with **Check** is what to look at besides the result. Every test that changes
the model ends the same way unless it says otherwise: undo (`Ctrl+Z`), see the change go, redo
(`Ctrl+Y`), see it return, save (`Ctrl+S`), close the project, open it again, and see the same
state. Call that **the round**.

Labels in this guide are the English labels of the window (`locales/en-US`). The window follows the
language of the operating system; `tr-TR` has the same set of messages.

What was run when this guide was written: every CLI command, every `cargo xtask` task and every
`--params` example below was run, and the answers quoted are the ones seen. The window steps follow
the tab layout of `apps/archbuilder/src/chrome.rs`, the prompts and labels of the message catalogs
and the command registry; where the window differs from this text, the window is right: correct the
guide in the same change that fixes or files it.

## Contents

1. [Build and run](#1-build-and-run)
2. [Where the files and logs are](#2-where-the-files-and-logs-are)
3. [The window in one minute](#3-the-window-in-one-minute)
4. [Fixtures and the headless gate](#4-fixtures-and-the-headless-gate)
5. [Feature areas in the window](#5-feature-areas-in-the-window)
6. [The CLI](#6-the-cli)
7. [IFC and mesh round trips](#7-ifc-and-mesh-round-trips)
8. [Known limitations](#8-known-limitations)
9. [Recording results and filing issues](#9-recording-results-and-filing-issues)

## 1. Build and run

The toolchain is pinned by `rust-toolchain.toml`; `rustup` installs it on the first build. The
`arc-core` foundation is fetched by revision from its repository, so the first build needs network
access and takes several minutes.

On Windows the build also needs the Visual Studio C++ build tools with a Windows SDK, and NASM or the
environment variable `AWS_LC_SYS_PREBUILT_NASM=1` (for the TLS library of the assistant).

**Windows (the primary target).** In a terminal in the repository folder:

```sh
cargo build -p archbuilder-cli
cargo run -p archbuilder              # the window, debug build
cargo run -p archbuilder --release    # faster to use, slower to build
cargo run -p archbuilder-cli -- help
```

Files named after the program on the command line are opened at start (`archbuilder.exe my.archb`).
Without a file the start screen shows; `Ctrl+N` makes a new project.
A start-up failure is written to standard error and the program exits with a non-zero code.

**Linux and macOS.** The same commands. The gate runs on Linux, Windows and macOS when asked, and
the window needs a GPU and a display. A window test on these two systems is welcome and is recorded
the same way (section 9); the guide gives paths for them in section 2.

**Checks a tester may run first** (they are the developer gate, not a test of the product):
`cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
`cargo test --workspace --all-features`, `cargo xtask catalogs`, `cargo xtask layers`.

**The window on a virtual display (Linux, no GPU).** A window can be driven without a screen:
Mesa's software Vulkan (`lavapipe`), `Xvfb`, `xdotool` and ImageMagick's `import` are enough.

```sh
Xvfb :55 -screen 0 1600x1000x24 &
export DISPLAY=:55
ARCHBUILDER_DATA=$(mktemp -d) cargo run -p archbuilder &     # the first frame takes 15 to 20 s
sleep 30; import -window root 00-start.png                   # the window is 1440 x 900, top left
xdotool windowfocus "$(xdotool search --name . | head -1)"   # once, so typing reaches the window
xdotool key ctrl+n                                           # a new project
xdotool mousemove 1200 827 click 1                           # the command field
xdotool type --delay 60 'archbuilder.model.statistics'; xdotool key Return
```

Frames take one to three seconds in software, so sleep two to three seconds before each
screenshot. Move the mouse a little over the viewport before a click there (the tools use the
hover), click the command field before typing, and scroll the Architecture ribbon sideways (the
wheel over the buttons, `xdotool click 5`) to reach buttons that do not fit (Room, Grid). The file dialogs do not open without a desktop
portal; the window then says so and names the typed form, so use the commands with a path:
`app.file.save_as path=<file>.archb`, `app.file.open path=<file>.archb`,
`archbuilder.file.publish_pdf path=<file>.pdf`, `archbuilder.file.publish_dxf path=<file>.dxf` (with
a plan open), `archbuilder.file.export_ifc path=<file>.ifc` and `archbuilder.file.import_ifc
path=<file>.ifc` (each works in the folder of its file), or start the program with the project's
path to reopen it. A program stopped by a signal leaves its lock on the project; the next start opens it read-only
until "Take over the lock" is pressed.

## 2. Where the files and logs are

The application keeps one data directory per user: the value of the environment variable
`ARCHBUILDER_DATA` when it is set, else `archbuilder` inside the system's application data folder.

| System | Default data directory |
|---|---|
| Windows | `%APPDATA%\archbuilder` |
| macOS | `~/Library/Application Support/archbuilder` |
| Linux | `$XDG_DATA_HOME/archbuilder`, else `~/.local/share/archbuilder` |

| Inside it | What |
|---|---|
| `settings.toml` | the user's settings (the Settings panel: snap, snap grid step, typed shortcuts) |
| `recent.toml` | recent files, at most twenty |
| `windows.toml` | window and panel layout |
| `logs/` | the application's logs; attach the newest file to an issue |

Projects are `.archb` files wherever the person saves them. Set `ARCHBUILDER_DATA` to an empty
folder to test a first start, and delete that folder to start again.

## 3. The window in one minute

- **Panels.** Project browser (left, top), Properties, Types and Settings (left, bottom tabs), the
  Viewport (middle), and the Command line and Warnings (bottom). Panels dock and can be rearranged;
  `windows.toml` remembers it.
- **Menu.** File (with an Export submenu: Export IFC, Export mesh, Export keys; and an Import
  submenu: Import IFC, Import keys), Structure and Modify.
- **Command tabs.** Architecture, Modify, View, Manage and Exchange are always there; a contextual tab
  appears beside them, without taking over, while elements are selected (**Walls**, **Doors and windows**, **Floors, ceilings and shafts**, else
  **Selection**), and the options strip offers the same selection's main commands while no tool runs. The buttons are listed per feature below. A
  button starts a command exactly as if its identifier were typed in the Command line.
- **Quick access.** New, Open, Save, Save As, Undo, Redo, then the status line: `Storey: <name>`,
  `<n> selected`, and the Snap toggle (`F3`).
- **The Command line panel.** Tools ask their questions here (for example `Wall on Ground Floor:
  specify the start point ...`). Answer by clicking in the viewport or by typing: `x,y` for a
  point in the project's length unit (meters in a new project), a number for a distance or a
  value, `Enter` (or `Space`) to finish, `Escape` to cancel. Any registered command can be typed by
  its identifier (`archbuilder.model.statistics`); typing `WR` and the other two-letter words runs
  the tool with that shortcut (`WA` wall, `DR` door, `WN` window, `FL` floor, `RM` room, `ST`
  stair, `RF` roof, `CL` ceiling, `OP` opening, `SH` shaft, `VO` vertical opening, `MV` move, `CP`
  copy, `RT` rotate, `MR` mirror, `AL` align, `OF` offset, `TR` trim, `TB` trim to boundary, `TM`
  trim many, `SL` split, `MG` merge, `AR` array, `RA` radial array, `PN` pin, `UP` unpin, `WR`
  warnings, `DL` delete, `CB` copy, `CU` cut, `PS` paste, `PT` paste to storey, `RR` repeat, `SA`
  select all, `SK` select all of a kind, `SP` select previous, `HD` hide, `IS` isolate, `HK` hide
  kind, `IK` isolate kind, `RV` reset visibility, `ZE` zoom extents, `SN` snap, `CS` create
  similar, `MT` match type, `UD` undo). The full table is in `apps/archbuilder/src/shortcuts.rs`.
- **Keys.** `Ctrl+N`, `Ctrl+O`, `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+W`, `Ctrl+Q`, `F11` (full screen), `Ctrl+Z`, `Ctrl+Y`,
  `Ctrl+C`, `Ctrl+X`, `Ctrl+V` (`Ctrl+Shift+V` pastes into the working storey), `Ctrl+A`,
  `Delete`, `Tab`, `Space`, `F3`, `Escape`, `Enter`.

**First project.** Start the application, choose **New** on the start screen, then use the project
for section 5. A new
project has a site, one building and storeys with their levels and plan views; the storey named
`Ground Floor` is at 0.

## 4. Fixtures and the headless gate

Fixture B is a recipe, not a file: a task builds a two-storey duplex through the commands and checks
it against `fixtures/fixture-b/expected.json`. Details: [fixtures/README.md](../../fixtures/README.md).

```sh
cargo build -p archbuilder-cli
cargo xtask fixture                  # builds target/fixtures/fixture-b.archb and checks it
cargo xtask fixture --ifc            # also writes target/fixtures/fixture-b.ifc
cargo xtask fixture --out target/my  # elsewhere
cargo xtask acceptance               # build, reopen, crash, ifc and mvp scenarios
cargo xtask acceptance build         # one scenario: build | reopen | crash | ifc | mvp
```

**T-4.1 Fixture.** Run `cargo xtask fixture --ifc`. **Expect:** `fixture: 7 expectation groups
hold`, then `ifc: ... 27 elements ... 0 loss entries`, then the path of `fixture-b.archb`.
**Check:** the document opens in the window (`archbuilder target/fixtures/fixture-b.archb`): two
storeys, twelve walls, a stair, a curtain wall facade on the first floor, four rooms (101, 102,
201, 202).

**T-4.2 Acceptance.** Run `cargo xtask acceptance`. **Expect:** `PASS build`, `PASS reopen`, `PASS
crash`, `PASS mvp`, then `acceptance: every scenario passed`. Every run passes; a failure is a
defect, report it.

**T-4.3 The MVP house.** Run `cargo xtask acceptance mvp`. **Expect:** `PASS mvp` after a few
seconds, with a line `2 pages`. **Check:** open `target/fixtures/mvp.archb` in the window (two
storeys, eleven walls, five rooms, five annotations on the ground plan, two schedules, one
section, two sheets) and `target/fixtures/mvp.pdf` in a PDF viewer (two pages, A-101 with both
plans, A-201 with the section). Section 5.28 draws the same house by hand.

## 5. Feature areas in the window

Every test uses a project that you made new, unless it says to open fixture B. Draw in plan: open
the plan view of the working storey (View tab, Navigate, **Plan**; **3D** goes back).

### 5.1 Project and spatial structure

**T-5.1.1 New and project information.** 1. `Ctrl+N` (New). 2. In the Project browser select the
project. 3. In Properties set Name, Number, Client, Address (and Status, Author, Organization,
Description, Long name, Occupancy type, Year of construction, Construction method) under the
Identity aspect. **Expect:** each edit takes effect at once and shows in the title or the
browser. **Check:** the round. The Manage tab, Project group, **Project Information** explains where
the fields are.

**T-5.1.2 Template.** Run `archbuilder.file.new_from_template` (the dialog is titled `Choose a template`)
and pick a `.archb`. **Expect:** a new project with that file's types and settings.

**T-5.1.3 Spatial tree.** In the Project browser open Site > Building > Storeys > Levels and
Views. **Expect:** a site, one building, storeys each with a level and a plan view. Rename a
building or storey (the browser or the Name field of Properties). The field on top of the browser
keeps the rows that match a name or a type, with the rows above them. **Check:** names are unique among siblings; a
duplicate is refused with a message.

**T-5.1.4 Purge and transfer.** Manage tab > Project group: **Purge** removes unused types in one
step (`Removed n unused types: ...`, or `No unused types`). **Transfer Standards** opens a project
file and copies its types and unit settings (`Copied n types, kept or skipped m`). **Check:** the
round for each (one undo step).

### 5.2 Levels and storeys

**T-5.2.1 Add a storey.** Manage tab > Storeys > **Add Storey**. **Expect:** a storey above the
highest one with its level and a plan view. 2. Select its level, change **Elevation** in
Properties. **Expect:** walls constrained to that level change height in the same transaction
(draw a wall first with Top level set to it). 3. **Delete Storey** on a storey with content.
**Expect:** the content goes with it in one step (a notice counts doors and windows); a storey
that a group instance maps cannot be deleted (T-5.18). **Check:** the round.

### 5.3 Grids

**T-5.3.1 Grid lines.** Architecture > Datum > **Grid**. Prompts: `Grid: specify the start
point`, `... the end point`. Draw `0,-1` to `0,9`; the label is `1`, then each next grid counts on
by itself. Draw four lines (two each way). **Expect:** labeled lines, snapped to by other tools.
**Check:** select a line: Properties show Bulge, head at start and end, extents; curved and multi-segment
grid lines come from `archbuilder.grid.create` (`bulge`, `bulges`, `points`). A repeated label in a building is a warning (Warnings panel, kind Grids).

**T-5.3.2 Pin.** Select a grid, Modify > Element > **Pin**; try **Move**. **Expect:** the move is
refused; **Unpin** frees it.

**T-5.3.3 Per-view extent.** With the grid selected, set its view extent in the plan view
(`archbuilder.datum.set_view_extent`), then open another storey's plan. **Expect:** the extent
applies only to that view.

### 5.4 Reference planes and work planes

**T-5.4.1** Architecture > Datum > **Ref. plane**: two points. **Expect:** a named vertical
plane that snapping finds. 2. Select a level, grid or reference plane and click **Work plane**.
**Expect:** it becomes the work plane and is shown (Properties: Source Grid, Reference plane,
Three points; Active; Shown). 3. Start a floor sketch; it stores the work plane (a face of an
element is also a source). **Check:** the round.

### 5.5 Walls

**T-5.5.1 Straight walls.** Architecture > Build > **Wall**. Type `0,0`, `6,0`, `6,4`, `0,4`,
`0,0`, then `Enter`. Before the first point the prompts offer thickness, height and location line
(Center, Exterior face, Interior face, Core center, Core exterior face, Core interior face).
**Expect:** four walls with automatic joins at the corners. **Check:** select one: Properties
show Start X/Y, End X/Y, Thickness, Height, Base offset, Location line, Top level, Start join and
End join (Automatic, Butt, Square, Not joined), Volume. Change Location line: the wall moves
relative to its line. **Round.**

**T-5.5.2 Layered types.** Open the Types panel, Wall types. Select a type, add a layer (Add
layer), set Function, Material and Thickness (mm), mark a Core, and Apply. **Expect:** all walls
of that type change thickness; `Total thickness: n mm` is shown; a core that is not one run of
layers is refused (`The core layers must follow one another`). Also set Exterior, Load-bearing,
Bounds rooms and the wrapping options (Wrap at free ends, Wrap at doors and windows: None,
Exterior, Interior, Both). **Expect:** wrapped finish layers turn around the end or the opening.

**T-5.5.3 Joins.** Draw two walls meeting at an angle with different types. **Expect:** the layers
are cleaned at the join by function. Set one end join to Butt, Square, Not joined; **Expect:** the
corner changes. **Check:** moving an end by its handle keeps the join (T-5.15).

**T-5.5.4 Curved wall.** Start the wall tool, click the start point, type `arc` (or type
`archbuilder.wall.create_arc`), click the end point, then a point on the arc. **Expect:** an arc
wall previewed with its radius, angle and arc length; Properties show its radius, angle and arc length. Also set
Exterior/Interior face lean, Profile and Bands on a straight wall (Properties) to see slanted,
profiled and banded walls.

**T-5.5.4a Wall shapes.** In the wall tool choose **Line**, **Rectangle**, **Polygon**,
**Circle** or **Arc shapes** in the options strip, or type the name of a shape; the button of the
family in use goes to the next way of drawing (chained lines, single lines, path; polygon, outer
polygon; center arc, arc by ends, tangent arc). The buttons keep their places and have tooltips.
Draw each by clicking and watch the measures at the pointer. Type a width and depth, radius, angle
or arc length into the box (`Tab` moves between the fields, `Enter` or a click places); `4, 3` or `4;3`
typed there is a point; in the box a comma alone marks decimals in every language. **Expect:** a refused value stays in
the box with its reason, and a shape that cannot be built is drawn in the warning color with its
reason while the points remain. `Enter` finishes a path, a click near its start closes it, `Esc` or
Undo drops one point, and a tangent arc takes one click after a wall. Set **Thickness**,
**Height**, **Offset**, **Corner radius**, **Sides**, **Join**, **Top level** and the
location line, then change the shape: the values stay. **Expect:** the dashed preview matches the
walls placed; each shape or path is one Undo; a rectangle on the interior face has the typed clear
size; the strip fits the window at 1280 x 800.

**T-5.5.4b Picked walls.** In the wall tool choose **Pick**; the button switches between along a
line and against a face. Draw a floor, then click beside each of its edges from the inside with
against a face. **Expect:** a dashed preview under the pointer, four joined walls inside the floor,
one Undo each. Repeat along a grid line with an **Offset**. A click with nothing near says so, a
second click at the same place puts no second wall, hidden elements are not picked, and against a
face there is no location line or Flip.

**T-5.5.4d Sketched shapes.** Start a floor, ceiling, roof or room separation line and choose
**Rectangle**, **Polygon** or **Circle** (no circle for roofs and separation lines) in the options
strip; the one in use is pressed, and **Line** goes back to point by point; click the two points, or type
the second as `@10,8`. After the first point, type a size at the pointer: the radius, or the width, `Tab`
and the depth. A polygon starts with six sides; **Sides** changes them. **Expect:** a dashed preview under
the pointer, in the warning color with the reason where the points give no shape, and one element (four
separation lines for a rectangle), one Undo; the next element keeps the shape, thickness, level offset and
slope. `Enter` after one point keeps the shape. `Esc` with a point placed hides the shape, then drops the
point; with none it ends the tool. The options read in both languages.

**T-5.5.4c Rounded corner.** In the wall tool choose **Arc shapes** until **Rounded corner**, set
**Corner radius** or type it into the box, click two walls of a corner on the parts to keep.
**Expect:** the arc is previewed over the second wall; both walls end where it starts; one Undo
restores the corner. Rounding the same corner again changes its arc. The next corner keeps the
radius. A radius too large says why before the second click, and the first click stays.

**T-5.5.5 Split and merge.** Modify > Edit > **Split**: pick the point, or type a distance; type
`G` or choose Gap for a gap. **Expect:** before the click a mark across the wall with the two
lengths, or in the warning color with the door's name where a door is in the way; after it, two
walls, both selected. Their shared handle moves only the half it is dragged into; with Space the
shared point slides. **Merge**: pick the wall that stays, then the
one to merge. **Expect:** one wall again if they are collinear and touch. Do this on a curtain wall
(T-5.5.6): grid edits and overrides go to the piece they belong to.

**T-5.5.6 Curtain wall.** Architecture > Build > **Curtain wall**: draw as for a wall; it uses the
first curtain wall type. **Expect:** a grid of glazed panels and mullions. Properties show Panels
(count/area) and Mullions (count/length). Edit the type in the Types panel (grid rules, mullions);
use `archbuilder.curtain.grid_add`, `grid_move`, `grid_remove`, `panel` and `schedule` from the
Command line. A door or window can be a panel. **Check:** IFC export (T-7.2) lists panels filled by
doors or windows as approximated.

**T-5.5.7 Attach and detach top.** Walls tab (or the options strip): **Attach top** (select the
walls, `Enter`, click a roof or floor, or `Enter` for the one above), **Detach top**. **Expect:**
the wall top follows the underside; a wall that cannot follow keeps its top and is listed in
Warnings.

**T-5.5.8 Delete.** Select a wall with a door, press `Delete`. **Expect:** one step, a notice names
the doors and windows that went; undo brings all back.

### 5.6 Doors and windows

**T-5.6.1 Place.** Architecture > Build > **Door**: click a wall, or select a wall and type the
distance along it (`Door on <wall>: click a wall or type a distance (w x h)`). Do the same with
**Window**. **Expect:** an opening cut in the wall with a frame and a leaf. Properties: Distance
along wall, Width, Sill height, Frame, Frame depth, Operation, Hand, Opens to, Wall.

**T-5.6.2 Recipes.** Set Operation to each of: Single swing, Double leaf, Sliding, Folding, Fixed,
Casement, Awning, Hopper, Pivot (the Types panel sets the type's default). **Expect:** the
leaf and the plan symbol follow the recipe.

**T-5.6.3 Flip.** Doors and windows tab (or the options strip): **Flip hand**, **Flip facing**. **Expect:**
hinge side and swing side change.

**T-5.6.4 Change of host.** Select a door and a second wall, Architecture > Openings > **Host**.
**Expect:** the door moves to the other wall (refused with a message when it does not fit).

**T-5.6.5 Rooms of an insert.** Place a room on each side of a door (T-5.10). **Expect:**
Properties of the door show its room relations (From, To) after the rooms exist.

### 5.7 Wall openings

Architecture > Openings > **Opening**: click a wall or type a distance, then `Rise of the arch (0
for a rectangle)`. **Expect:** a rectangular or arched void; with `archbuilder.opening.place`
and a `profile` a sketched outline. **Check:** the opening appears in the section view and in IFC
as a void.

### 5.8 Floors

**T-5.8.0 Whole building.** In a house with inner walls, **Roof**: click inside a room. **Expect:** one roof over
the whole building, not over the room. **Floor**, `exterior`, click inside a room: one slab to the outside faces.

**T-5.8.1 By walls.** Architecture > Floors and roofs > **Floor**: click a wall or click inside
the closed loop of walls. **Expect:** a floor whose edges follow the wall faces (Associated walls
in Properties). Move a wall: the floor follows.

**T-5.8.2 Sketch.** Start **Floor** and type points `0,0`, `6,0`, `6,4`, `0,4`, then Close or
`Enter`. A hole: the prompt `Hole in <floor>: specify the first point of the hole`. **Check:**
Area and Volume in Properties. Edit the boundary: select the floor, context menu **Edit
boundary** (or `EB`): drag a vertex, an edge's diamond, add or delete a vertex, make an edge an
arc or follow a wall; `Enter` finishes, `Escape` cancels (`Boundary edit cancelled`).

**T-5.8.3 Slope.** Architecture > Floors and roofs > **Floor slope**: arrow start, arrow end, then
the slope (`2°`, `2%` or `1:50`). **Expect:** the floor rises along the arrow. Other forms:
`archbuilder.floor.set_slope_edge` and `set_slope_points`. Typing no slope takes it away.

**T-5.8.4 Floor edge.** Select a floor and its edges, **Floor edge**. **Expect:** a profile swept
along those edges, mitered at corners.

### 5.9 Roofs, ceilings

**T-5.9.1 Footprint roof.** **Roof**: click walls in order or inside a loop and choose Done, or
sketch; type the slope (`30°`, `58%`, `1:2`) and the overhang. **Expect:** a roof with sloped
edges; Properties: Slope, Plan area, Top elevation, Edges follow walls, per-edge slope and
overhang. Move a vertex or an edge by handle (`archbuilder.roof.move_vertex`, `move_edge`).

**T-5.9.2 By extrusion.** **Roof by extrusion**: two points for the vertical plane, then the
profile points as `u,z`, `Enter`, then the depth (negative goes the other way). **Expect:** a
roof thickened normal to the profile.

**Vault and dome.** **Vault**: the two ends of the arch, a point on the far end, then the height of the
springing and the rise (`Enter` takes 3 m and a half circle). **Dome**: the middle, a point of its edge, the
same two sizes. **Expect:** a closed curved shell in 3D; a smaller rise gives a flatter one; the room under it
gets the volume below the shell.

**T-5.9.3 Eave cuts.** In the Types panel, roof types: Eave cut (Plumb, Square to the slope,
Two-cut plumb, Two-cut square) and Fascia depth (mm). **Expect:** the eave end changes.

**T-5.9.4 Dormer, fascia, gutter.** **Dormer** on a roof (gable or shed); **Roof edge** on the
sloped edges (Fascia, Gutter). **Expect:** a roof opening with its cheek and front walls and a small
roof; a swept fascia or gutter. A dormer opening exists also as Openings > **Dormer**.
**Skylight:** select the roof, **Skylight**, click its middle. **Expect:** a framed glass pane in the
slope and a hole in the roof; across the ridge it is refused with a reason.

**Wall band:** select two walls that meet, **Wall band** (Modify tab), choose **Cornice**, **Exterior**
and press Enter for the sizes. **Expect:** a stepped molding under the top of both walls that closes at
their corner and stops at doors and windows. **Remove** with the same face takes it off.

**Picking in 3D:** click a roof with walls below it. **Expect:** the roof is selected, as the highlight
under the pointer says.

**T-5.9.5 Rafter cuts.** They are the eave cuts of T-5.9.3; individual rafter elements are not built (section 8).

**T-5.9.6 Ceilings.** **Ceiling**: click inside a room, on walls, or sketch; height of the
underside above the level. **Expect:** a ceiling; Properties: Height above level, Area, Slope.
`archbuilder.ceiling.set_slope` slopes it.

### 5.10 Rooms

Architecture > Rooms > **Room**: click inside a region closed by walls, `Escape` to finish.
**All rooms** fills every enclosed region that has none. **Expect:** rooms with name, number
(101, 102, ...), Area, Perimeter, Volume, State (Enclosed, Not enclosed, Redundant); slivers
smaller than the least area get no room (a notice says so). Move a wall: areas update. Delete a
wall: the room becomes Not enclosed and is in Warnings. Upper limit and offset, finishes and
department are in Properties.

### 5.11 Stairs, ramps, railings, elevators

**T-5.11.1 Stair.** Architecture > Circulation > **Stair**: start point, direction, then choose
the shape Straight, L turn, U turn, L or U turn with winders or Spiral (`Turn to which side, seen
walking up?`), Width, Tread and for a spiral the Inner radius.
**Expect:** a stair from this storey to the level above with its risers count, riser height,
stride (2R + T), runs, volume; a floor opening in the floor above; railings on both sides when
set. **Check:** Warnings (headroom). **Stair by sketch**: run lines with landings.
**Spiral:** steps around a column, railing outside, the arrival reachable in the floor above; the
shape and the inner radius change in Properties.

**T-5.11.2 Ramp.** **Ramp**: foot, end of the run; further runs or a sketch boundary. **Expect:**
slope (check against the type's largest slope %), rise, volume.

**T-5.11.3 Railing.** **Railing**: path points, `Enter`; or hosted on a stair or ramp. Types
panel: Railing types (top rail, handrail, balusters, posts, corners Miter or Fillet). **Expect:**
posts, balusters, widest opening in Properties; extensions at the ends.

**T-5.11.4 Elevator.** **Elevator**: Properties Car width and depth, Clearance, Door width, Pit
depth, Overrun, Stops. **Expect:** a shaft that cuts the floors it passes.

### 5.12 Shafts and vertical openings

Architecture > Openings > **Shaft**: sketch a footprint, then Base level and Top level (names).
**Expect:** a cut through every floor, roof and ceiling between the levels. **Vertical opening**:
select a floor, roof or ceiling, sketch. **Check:** Properties Footprint area, Span.

### 5.13 Modify tools

With objects selected (or pick the command, then select and press `Enter`): Modify tab,
Transform: **Move** (base point, second point or a typed distance, or `D` for a displacement),
**Copy** (repeat, `Enter` ends), **Rotate** (base point, angle or `R` for a reference), **Mirror**
(two points, then `Erase the original objects?`). Edit: **Align**, **Offset** (distance, side, `C`
Copy or `M` Move), **Trim** (two walls to a corner), **Trim to boundary**, **Split**, **Merge**.
Arrays: **Array** (count, base point, second point or `L` Last) and **Radial array** (count,
center, angle). **Expect:** the walls that met a moved wall follow along their own lines, and a
corner that cannot be kept (a parallel, pinned or curved wall) is named as open; one wall with
neighbors moves across its own line only; doors and windows travel with their wall. **Round** each.

### 5.14 Selection, clipboard, hide and isolate, pin, Tab, context menu

1. Click selects; drag left to right selects what the window fully holds, right to left what it
touches; the box starts on empty space or an unselected element, or anywhere with `Shift`;
`Ctrl+A` selects all; the status line counts. 2. `Tab` while hovering steps to the next
candidate under the pointer, `Shift+Tab` to the previous one; click takes the highlighted one. 3. Right-click: the context menu
offers Move, Copy, Rotate, Mirror, Delete, Hide, Isolate, Hide this kind, Isolate this kind,
Select all of this kind, Select all of this type, Pin, Unpin, Create Similar, Match Type, Edit
Type, Properties, Paste, Select all, Zoom extents, Repeat last command, Unhide all, and "Keep only
<kind>" entries. While a tool runs it offers Enter, Cancel and Undo last point. 4. `Ctrl+C`,
then `Ctrl+V` (insertion point or `Enter` to paste in place); `Ctrl+X` cuts; `Ctrl+Shift+V` pastes
into the working storey. **Expect:** pasting on top of the originals gives a warning notice.
Hosted elements travel with their wall. 5. View tab > Visibility: **Hide**, **Isolate**, **Unhide
all**. **Expect:** a banner `Hidden: n` or `Isolated: n` with `right-click, Unhide all, to end`;
hiding does not change the model (Properties and the model statistics still count everything). **Hide in view** hides in
the open plan only. 6. Modify > Element: **Pin** and **Unpin** (also `PN`, `UP`). **Expect:** a
pinned element refuses move and delete through commands; its mark shows in plan.

### 5.15 Temporary dimensions and handles

Select a wall. **Expect:** its length, the clear distance to the nearest parallel wall on each
side and the handles appear; a pin mark stands at the end that stays and an arrow at the end that
moves. Click the arrow: the marks swap. Click a value: the box
holds the number with the unit beside it; type `4200 mm` or `+0.4`: a line under it reads the result
and the old value before `Enter`; a typo stays in the box with the reason after `Enter`; `Enter` on
an untouched value moves nothing and adds no undo step. Select a door, a
window, a column, a beam, a floor edge and a curved wall in turn, in a plan and in 3D: each shows its
own distances (a curved wall its radius, angle and arc length). Click the dot at an end of a distance:
it steps near face, center line, far face; drag the dot at the fixed end onto another face or corner.
Click the mark beside a value in a plan: the dimension becomes permanent; select it and drag one of
its end handles onto another wall. Drag an end handle, a floor vertex or edge diamond, a roof vertex or edge, a railing
point, a ramp end. **Expect:** one undo step per drag. An end handle changes its own wall only: the wall that
met it stays and the corner opens, a wall standing on the dragged wall follows along its own line,
and dragging into the other half of a split wall or across a door is refused with the reason.
Drag the selected element itself (wall, column, floor, any mix). **Expect:** the original stays
tinted, a dashed preview follows with distances to the nearest wall faces; `Ctrl` shows a copy
and the plus cursor at once; `Shift` keeps the direction; `Alt` suspends snapping; right click or
`Escape` cancels and no menu opens; a refused move shows its reason and changes nothing. Repeat at
a 200 % display scale: the same distances in points start the drag.
Press the arrow keys with the pointer over the view. **Expect:** the selection moves 1 cm per
press and one Undo takes the whole run back; with nothing selected the keys turn the view. Drag to
the edge of a plan: the view pans and does not rotate. Drag a door into another wall: that wall is
outlined and the door moves to it. In
a section, drag a selected wall: it moves along the view and stays selected. In the 3D view, drag a
selected ceiling or floor where walls lie behind it, and a selected column in front of a door.

Draw a wall near other walls and columns. **Expect:** the marker names what is snapped to
(`End point`, `Corner`, `Midpoint`, `On Wall 1`); ending on a face of a wall reads `Meets` and the
new wall ends on its baseline; rest on a point for half a second and move away: a horizontal or
vertical guide runs through it. `F4` and `Shift+F4` step through the candidates, `Shift` keeps the
direction, `Alt` suspends snapping. Drag a wall by a face, an end or its middle: that part is
marked and is what snaps, and the label names both sides. A curved wall is met on its arc.

Draw a room of four walls and select one. Drag an end handle: **Expect:** only that wall is in the
preview, the corner that opens is marked and the chip reads `0 follow · 1 opens · Space: take the
corner along`; `Space` shows the neighbors following and the chip changes. Drag the wall itself:
it moves across only, the neighbors follow, and `Space` leaves them. On a curved wall drag the
middle and the center handle. **Expect:** radius, angle and length are read out.

Move a wall of a room by dragging it. **Expect:** the changed walls flash once and a line names the
move and how many walls followed. Pan until the room is out of view and press `Ctrl+Z`. **Expect:**
the line reads `Undone:` with the same words and an arrow at the edge of the view shows the number of
changed elements; a click on it frames them.

Place a column inside a wall. **Expect:** **Join** and **Leave** beside it. **Join** joins the two;
**Leave** keeps them apart and the offer does not come back for this pair.

Select a room in a plan view and drag inside it. **Expect:** only its label moves; released outside
the room, it stays where it was and a line says why.

### 5.15a Joins, cuts, corners and face regions

The seven tools below also have buttons in Modify > Join and paint, in the tabs of a selection
and, for one wall or two selected bodies, in the context menu.

Put a column into a wall. Type `join`: the status line asks for the first body; move over the
wall and the column. **Expect:** the body under the pointer is outlined; after the wall is
clicked, the wall is dashed and the column solid while the pointer is on the column (the column
will run through). Click the column. **Expect:** the wall stops at the column and the wall's
volume in the properties drops by the shared part; one undo step. `unjoin`, `swapjoin`, `cutbody`
and `uncut` ask the same way; with exactly the two bodies selected each runs at once. Escape
steps back from the second body to the first, then ends the tool.

Type `corner` and click where two walls meet. **Expect:** the status line says `Corner
arrangement 1 of N`, and the walls are ghosted with `1/N` at the corner. `N` or `P` and Enter step, and the
ghost changes; `A` or Enter applies in one undo step; Escape lets the corner go.

Type `paintface` and click a wall slightly to one side of its middle. **Expect:** the line of
that side is marked before the click; then the height of the band is asked (Enter takes the whole
side) and the material. `archbuilder.face.takeoff host=<wall>` lists the painted area. Start it
again, choose **Clear paint** in the options strip and click the painted side. **Expect:** the
material made last on that side is gone, in one undo step.

In a 3D view, with a second wall behind the first, start `paintface` and click the middle of the
face you see. **Expect:** that face of the front wall is painted, not the wall behind it.

### 5.16 Element types and the type editor

Manage > Types (and Modify > Types): **Edit Type** opens the Types panel on the selected element's
type; **Create Similar** starts the tool of the selected element with its type; **Match Type**:
click the source object, then the targets (`Escape` ends). In the panel the buttons at the top
duplicate and delete (with `Replace with` when in use), the one beside the name renames, and Apply
and Revert appear below while something is changed; `Used by n objects`. Kinds: wall,
floor, door, window, railing, ramp, roof, family types. **Expect:** a type change reaches every
object of that type in one step; the last type of a kind cannot be deleted. **Round.**

### 5.17 Families

**T-5.17.1 Load.** Manage > Families > **Load family**: pick a `.archbfam` package or another
`.archb` (make a package with T-6.5). **Expect:** the family and its types appear in the Types
panel under Family types, grouped by family, children nested.

**T-5.17.2 Place a component.** Architecture > Components > **Component**: pick a family type and
an insertion point. **Expect:** a Component element. For a door or window family the prompt is
`Host wall: click a wall, then the distance along it`; **Expect:** an opening cut in the wall and
the instance a building element (picked, copied with its wall, flipped, deleted with it).

**T-5.17.3 Instance values.** Select the instance: change a value or its placement in Properties
(`archbuilder.instance.set`). **Expect:** the instance updates; a bad value is refused with the
sub-expression named.

**T-5.17.4 Family editor.** Manage > Types > **Edit family** (also in the Selection tab, and in
the Family editor panel with **New from starter** per category: Door, Window, Furniture,
Casework, Generic model). Edit the canonical text, **Preview** (reports `Commit makes version n:
x types and y instances affected`, major changes, mappings needed, instances that would not
evaluate), **Commit**, **Cancel**. **Expect:** the family and its instances update on commit;
`Unsaved changes.` shows while editing. **Check:** the round.

### 5.18 Model groups (ADR 0010)

1. Draw the walls of one unit with a door and a room on the ground floor; add two storeys above
(T-5.2.1). 2. Select the walls, door and room; Manage > Groups > **Create group**. **Expect:** a
group definition named `Group 1`; its members leave the building views (only instances show).
3. **Place group**: reference point, storey; the levels map by elevation. Place it on each upper
storey. **Expect:** a Group instance per storey with generated walls, doors and rooms; IFC export
writes each as an `IfcGroup`. 4. Exclusions and exceptions have no button: type in the Command line
`archbuilder.group.exclude` (elements, include) and `archbuilder.group.set_exception` (element,
kind `name`, `number` or `offset`). **Expect:** an excluded element goes from that instance only;
a room number exception survives edits. 5. Select a generated wall and move it. **Expect:** the
change is refused later when the instance regenerates, with `ab.cmd.group_edited` naming both
ways out (exclude, or edit the group). 6. Edit a generated element, select the instance, **Edit
group**. **Expect:** every instance updates. 7. Select an upper storey and **Delete Storey**.
**Expect:** refused while an instance maps it. 8. **Separate group**. **Expect:** ordinary
elements with new identifiers; the instance goes. **Check:** the round for each step, and
Warnings.

### 5.19 Project parameters and variables

Manage > Parameters > **Variables**: name, then a value or formula (`Value or formula of the
variable`); a later variable can use the first by its identifier. **Project parameters**: name,
data type (length, area, volume, angle, slope, number, integer, boolean, text, enumeration,
material, family_type), bound to the categories of the selected elements; its values show in
Properties as `<name> (value)` and can carry a formula. **Expect:** changing a variable updates
every dependent value; a cycle or a unit error is refused with the offending sub-expression;
deleting or renaming an identifier rewrites the formulas. Headless equivalents are
`archbuilder.variable.*` and `archbuilder.parameter.*`.

### 5.20 Display units

Manage > Project > **Units**, in Properties: Length unit (Meters, Millimeters, Centimeters, Feet,
Inches), Area, Volume, Angle (Degrees, Radians, Gradians), Slope, each with decimals and a
rounding step. **Expect:** Properties and notices show values in the chosen unit and precision;
stored values do not change; typed values accept units. **Round.**

### 5.21 Project location and coordinates

Manage > Location: **Project Location** (Properties: Base point X, Y, elevation; Survey point;
True north; Coordinate system; Eastings; Northings; Survey point height; Map scale factor).
**Coordinates**: pick a point. **Expect:** `Internal ... | Project ... | Survey ... | Map ...`.
**Recenter** moves the model so the survey point is on the internal origin (one undo step).
**Expect:** a far-geometry warning when something lies far from the origin.

**Measure** (View > Navigate): click two points, then a third. **Expect:** beside the pointer the
length of the chain, the last stretch with its X, Y and Z parts, and from three points on the angle, the
enclosed area and the perimeter. Enter puts the result in the command history, where it can be
copied, and asks for the next measurement. Nothing is created and there is nothing to undo.

### 5.22 Plan views, 3D views, sections and elevations

1. View tab > Navigate: **Plan**, **3D**, **Zoom Extents**. The tab of the view reads `Plan: <name>
(1:scale, detail detail)`. Select a plan view in the browser: Properties Cut height, Top of range,
Bottom, View depth, Draw overhead, Scale, Detail level (Coarse, Medium, Fine), Underlay, Show
walls/floors/... toggles, Elements hidden in view. 2. Views group: **New 3D view** (saves the
camera), **Save camera**, **Section box** (crop to a box around the walls, again to remove).
3. Visual style: Wireframe, Hidden line, Shaded, Shaded with edges, Consistent colors. The style
button at the lower left > **All display options…** sets edges, smooth lines, transparency and
silhouettes of the view, shown at once; OK is one undo step, Cancel restores. 4.
**Section**: two points in plan; the section looks to the left of the line; a marker appears in
plan. **Elevations**: the four elevations of the building. Rename, duplicate, delete a view in
the browser. **Expect:** views redraw after edits (`Updating` shows briefly) and carry the
revision they were drawn from. **Round.**

### 5.23 Selection sets

Manage > Selection sets: select elements, **Save set** (name); clear the selection, **Select
set** (name; `Enter` takes the first). **Expect:** the members are selected again; a deleted
member drops out. IFC lists a set as an `IfcGroup`.

### 5.24 Statistics, audit, performance, schedule

Manage > Model > **Statistics**: `Model statistics: n elements (...); n types, n views, n sets`.
The others have no button; type them in the Command line: `archbuilder.model.audit`,
`archbuilder.model.audit.repair`, `archbuilder.model.performance`, `archbuilder.model.schedule`.
**Check:** the same answers in the CLI (T-6.3), the audit clean on a healthy model.

### 5.25 Warnings panel

Manage > Checks > **Warnings** (or `WR`). **Expect:** `No warnings` or `n warnings`, a filter by
kind (All kinds, Stairs, Rooms, Walls, Floors, Doors and windows, Types, Ceilings and openings,
Grids, Location) and by severity; double-click a row to select its elements and zoom to them.
Create a cause (delete a wall around a room) and watch it appear and clear on undo.

### 5.26 Shortcuts

Manage tab > Shortcuts group has **Export keys** and **Import keys**
(JSON). Settings panel: `XX=command` pairs separated by `;`, snap on/off, snap grid step.
**Expect:** a typed pair runs its command; the snap toggle (`F3`) changes snapping.

### 5.27 Mesh export in the window

Exchange > Mesh > **Export mesh** (or File > Export). Pick `.obj`, `.stl`, `.gltf`, `.glb`, `.step` or `.usda`; the
extension names the format. With a selection only the selection is written; hidden elements are
left out. **Expect:** `Wrote n elements as a mesh to <name>`; a notice when items did not fit (see
the loss report). Open the file in any mesh viewer: dimensions match, an OBJ has a `.mtl`.

### 5.28 From an empty project to a PDF set

The path of the MVP scenario (`cargo xtask acceptance mvp`, T-4.3), by hand. Start from a new
project (`Ctrl+N`), or from a template (T-5.1.2). Numbers are the ones the scenario records in
`fixtures/mvp/expected.json`.

**T-5.28.1 The house.** 1. Manage tab > Storeys > **Add Storey** until two storeys. 2. Architecture
> Build > **Wall**: with the Ground Floor plan open, type `0,0`, `0,6`, `9,6`, `9,0`, `0,0` (a
clockwise shell: a wall's exterior face is on the left of its baseline, so a clockwise shell has
its exterior faces outside); set the type `Exterior masonry cavity`, the location line Exterior
and the height `3.2 m` in Properties beforehand. Partitions: `4.5,0` to `4.5,6`, and `4.5,3` to `9,3` with thickness `150 mm`
typed in Properties. 3. **Door**: on the south wall 2.0 m from its start, on each partition;
**Window**: two on the south and north walls. 4. Architecture > Floors and roofs > **Floor** (click
inside the shell) and **Roof** (click the walls of the upper storey, Done). 5. **Room** inside each
of the three regions, then give them names and numbers in Properties. 6. Repeat the shell and one
partition on the First Floor plan, with a door, two windows and two rooms. **Expect:** the ground rooms measure 21.53,
10.46 and 10.46 m² (clear of the 365 mm walls and the partitions' half thickness); Warnings is
empty. **Round.**

**T-5.28.2 Annotations.** Annotate tab > Dimension group: **Wall Dimension**, click the south wall.
**Expect:** a chain through the door, the window and the partition crossing, whose segments sum to
9000 mm; the chain follows when the partition moves. Text and tags group: **Tag** on each door
(mark and type), **Tag All** tags what is left, **Text Note**: click where it starts, type the
note. **Check:** delete a door: its tag is listed in Warnings as an orphan and stays until
Reattach or Delete (nothing rebinds it by proximity). **Round.**

**T-5.28.3 Schedules.** Open the Schedules panel; **Door Schedule** and **Room Schedule**.
**Expect:** four door rows (marks Door 1 to Door 4, width 900 mm, height 2100 mm) and five room
rows with a total of 85.5 m². Change a room name in the table: the room changes in the plan; move
a wall and the area follows. `archbuilder.schedule.export_csv` (Command line) writes numbers in
meters and square meters whatever the display units. **Round.**

**T-5.28.4 Section.** View tab > Views group: **Section**, two points `-1,1.5` and `10,1.5`.
**Expect:** a marker in plan; opening the section shows both storeys, the slabs and the roof, cut
through the partition and the door. **Round.**

**T-5.28.5 Sheets.** Project browser > Sheets: the plus button (**New sheet**) twice (`A-101`, `A-102`; rename or
edit number and name in Properties). Select the ground plan view in the browser, **Place on
sheet**, choose A-101; the same for the first floor plan, and the section on the second sheet.
**Expect:** each viewport shows at the view's scale (the plan title reads `1:100`), the detail
numbers follow the placing order, the title block shows the project name, the sheet number and
name; **Show sheet** opens the sheet window, which shows the sheet as the PDF will, with its text
and filled regions. Drag a viewport or a schedule, north arrow or scale bar in it: an outline follows
the pointer and one command moves the part on release (undo restores it); a click selects it. A view can
sit on one sheet only: placing it on a second asks for a copy. A schedule goes on a sheet from the
sheet's context menu in the browser (**Place schedule**, then the schedule's name); it is drawn as a
table at a free default position and can be moved or removed. Legends cannot be placed yet
(section 8).

**T-5.28.6 Publish.** On a sheet in the browser: **Publish this sheet as PDF...**, pick a file name
(`PDF (*.pdf)`); to publish every sheet run `archbuilder.file.publish_pdf` in the Command line with
`path`. **Expect:** a notice with the file name; the PDF has one page per sheet, vector linework,
one bookmark per sheet; in a viewer, the ground plan's south facade measures 90.0 mm on the A1 page
at 1:100 (print at 100% or measure with the viewer's ruler); Turkish text prints with its letters
when the title block is in Turkish (`language` `tr`). **Check:** the publication is recorded in the
project (`inspect` lists an `archbuilder.publication`); undo removes the record, not the file.
**Round.**

### 5.29 Release 0.2.0: what to try by hand on Windows

Use a release build (`cargo build --release -p archbuilder -p archbuilder-cli`).

**T-5.29.1 The programs themselves.** Right-click each `.exe` > Properties > Details. **Expect:**
ArchBuilder, a description, version 0.2.0 and the copyright; the arch icon in the folder and on the
taskbar. `archbuilder-cli --version` and `archbuilder --version | more` print 0.2.0, as the start
screen does. Start both on a machine without the Visual C++ redistributable, or run
`dumpbin /dependents archbuilder.exe`. **Expect:** no `VCRUNTIME140.dll`.

**T-5.29.2 Touchpad.** In a plan and in 3D: move two fingers, then pinch. **Expect:** two fingers
pan, a pinch zooms about the pointer; with a mouse the wheel zooms. Set **Settings > Scrolling in
views** to each value and try again.

**T-5.29.3 Assistant key.** Architecture > Assistant > Settings: type a test value that is not a real
key, **Save**, close and open the application, **Replace** with a test value
copied in another program and pasted, **Remove**. **Expect:** only the last four
characters show; Windows Credential Manager holds one entry after Save and none after Remove; the
value is not in `settings.toml`, the project or `logs/`.

**T-5.29.4 Two monitors.** With two monitors of different scaling, float a panel, drag it to the
other monitor, close and open the application. **Expect:** the panel is on the same monitor, sharp
and fully reachable. Unplug that monitor and start again. **Expect:** the panel is on screen.

**T-5.29.5 Minimize, sleep and wake.** With a project open, minimize and restore; put the computer
to sleep and wake it; restart the graphics driver (`Win+Ctrl+Shift+B`). **Expect:** the window draws
again and nothing is lost.

**T-5.29.6 Paste from another program.** Copy `3,5` and a room name in a text editor and paste them
into a value field and the name field. **Expect:** the text arrives, and the number is read with the
comma as a decimal.

**T-5.29.7 Light theme.** **Settings > Appearance > Theme:** `light`. Select elements, run the wall
tool, open the assistant. **Expect:** previews, markers, warnings and icons are readable.

**T-5.29.8 Turkish strip width.** Set **Language** to `tr-TR` and narrow the window to about 1000
points; run the wall tool, the floor tool and select walls. **Expect:** every option in the strip
can be reached, and no label is cut in half.

**T-5.29.9 Join and paint buttons.** Look at the seven buttons of **Join and paint** in the
**Modify** tab, then right-click one wall, and two selected bodies. **Expect:** each button has an
icon that can be told apart and a tooltip; the menu of one wall offers Corner, Join, Cut and Paint
face, and that of two bodies the five tools of joins and cuts.

**T-5.29.10 Large window (A25).** On a 3840 x 2160 display, maximize the window, then
press `F11` twice. Then, with two monitors, size the window about 5000 px wide across both.
**Expect:** the views keep drawing and `logs/` has no line that says a size was rejected. If the
graphics device cannot draw a size, one notice appears and the last good size stays; the picture
does not freeze.

**T-5.29.11 Turkish keyboard (A28).** Set **Language** to `tr-TR`. Select a wall and type `ıs`; type
`3,5` into a length field; hold `AltGr` while dragging an element. **Expect:** `ıs` isolates the
selection, the length is 3.500, and `AltGr` neither copies the element nor switches snapping off.

### 5.30 Release 0.2.1: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.1.

**T-5.30.0 Starting again.** Start the program, open a project, close it, and start it again; then
again after a restart of the computer. **Expect:** the window opens each time. If it does not, start
it once more and keep `start.log` and `start-previous.log` from `%APPDATA%\archbuilder\logs`.

**T-5.30.1 Panning.** Open fixture B, then fixture A, in a plan with dimensions and grids. Pan with
the middle button in quick strokes and zoom with the wheel. **Expect:** no lag behind the pointer,
and walls, grid lines, dimensions and marks move as one picture.

**T-5.30.2 Style button.** In a 3D view click the style button in the bar below the view and choose
each style. **Expect:** the view changes at once and the button shows the style. Plans have no such
button.

**T-5.30.3 Full screen.** Press `F11`, work in a view, press `F11` again; then the same from **View >
Full Screen**. Close the program in full screen and start it. **Expect:** the frame comes back where
it was, also after the restart.

**T-5.30.4 Curved wall.** Draw a curved wall with a door and a straight wall that ends on the arc.
Drag the middle handle. **Expect:** the straight wall follows along its own line in the preview and
after the release, and the door stays where it was; one undo restores all.

**T-5.30.5 Panel at an edge.** Drag the tab of a panel to the left edge of the window. **Expect:** it
takes about a quarter of the window.

**T-5.30.6 Hidden command line.** Click the **Warnings** tab beside the command line, start the wall
tool from the ribbon, draw a wall and press `Esc`, then `Ctrl+Z`. **Expect:** the tool ends and the
wall is undone while the Warnings panel stays. Type `WA`: the command line comes forward with it.

**T-5.30.7 Turkish messages.** Set **Language** to `tr-TR` and place a door at the end of a wall.
**Expect:** the refusal says the allowed range with a comma, such as `0,55`.

### 5.31 Release 0.2.2: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.2.

**T-5.31.1 Moving the pointer and panning.** Let the assistant design a furnished two storey house.
In a plan and in 3D, move the pointer over the furniture, pan with the middle button in quick
strokes and turn the 3D view. **Expect:** the pointer never sticks, the element under it is
highlighted, and walls, fills, furniture and dimensions move as one picture.

**T-5.31.2 View display.** Open a saved 3D view, click the style button > **All display options…**,
set transparency 60, silhouettes on and another style. **Expect:** the view changes while the dialog
is open; Cancel brings the old look back; OK keeps it and one undo takes it back. Save, close and open
the project: the view looks the same.

**T-5.31.3 No band on the outer walls.** Zoom out in the plan of the same house. **Expect:** no solid
orange band on the outer walls. In a project made before 0.2.2 the outline of the overlap stays; the
Join button beside it removes it.

### 5.32 Release 0.2.3: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.3.

**T-5.32.1 Shadows, depth and light.** In a saved 3D view of the house from 5.31 open **All display
options…**. Switch on **Cast shadows** and **Darker corners**, and under **Light** the light of sun
and sky; drag the time from 06:00 to 20:00. **Expect:** the shadows turn and grow with the time, a
note says when the sun is down, and the view turns as smoothly as without shadows. Under **Depth**
switch on **Fade far parts** and move both ends. **Expect:** the far side fades into the background.
Cancel brings the old look back. Choose the wireframe style: the options that do not apply are gray
and say why.

**T-5.32.2 Measure.** Measure three points as in 5.21, in a plan and in 3D.

**T-5.32.3 Long use.** Work for ten minutes with a plan and a 3D view: pan, zoom, turn, draw walls.
**Expect:** the view never freezes and no message about a drawing thread appears.

### 5.33 Release 0.2.4: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.4.

**T-5.33.1 A drawing under the plan.** In a new project choose **Exchange > Underlay** and a DWG or DXF
plan. **Expect:** its lines lie faintly under every plan. **Align**: click two corners of a room in it,
then where they go. **Expect:** it moves, turns and takes the new size. Draw a wall along it: the points
snap to its lines. Select it by a line; hide a layer in the Properties panel.

**T-5.33.2 A picture and a PDF.** Lay a scanned plan (PNG or JPEG) the same way and align it by a
dimension written on it. Lay a PDF with several pages and change **Page of the PDF** in the Properties
panel. **Expect:** the other page takes its place and size.

**T-5.33.3 Reload and reopen.** Change the drawing in its program, save it, choose **Reload**.
**Expect:** the change shows, the place stays. Save the project, move the drawing away and open the
project again. **Expect:** the underlay is still there.

### 5.34 Release 0.2.5: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.5.

**T-5.34.1 A model from a drawing.** In a new project lay a DXF or DWG floor plan with **Exchange >
Underlay** and align it. Choose **To model**. **Expect:** a window with the underlay, the storey and
the layers with what they show. Correct a layer that is wrong and choose **Make the model**.
**Expect:** the assistant shows a proposal with a plan and says how many walls, doors, windows, columns
and rooms it made and what it guessed; the project is unchanged. **Apply**. **Expect:** the elements
lie on the lines of the drawing in the plan. One undo removes them all.

**T-5.34.2 Nothing to read.** Choose **To model** in a project without an underlay. **Expect:** the
window says what is missing. For a picture see 5.95.

### 5.35 Release 0.2.6: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.6. The stairs are in 5.10, the skylight,
the vault, the dome and the wall band in 5.9.

**T-5.35.1 Lean column.** Select one or more columns, **Structure > Lean column**, click beside the base of
the first. **Expect:** in 3D the tops move by the same distance and both ends stay level; the plan shows the
cut and a dashed line to the head. **Lean of the top** in Properties sets the same. Clicking the base sets
them upright.

**T-5.35.2 Bend beam.** Select a beam, **Structure > Bend beam**, click a point beside its middle.
**Expect:** the beam follows an arc through the point in plan and in 3D and still ends at the faces of its
columns. A point on the line of its ends straightens it.

### 5.36 Release 0.2.7: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.7. The buttons are on the View tab.

**T-5.36.1 Stepped section.** Draw a house with a wall across its middle. **Stepped section**, click a point
outside, one inside, one above it and one outside on the other side, Enter. **Expect:** the plan shows the
cut as one stepped line with an arrow at each end; the section opens from the browser and shows, left and
right of the step, the parts that each leg cuts.

**T-5.36.2 Plan region.** In a plan with a high window (sill above the cut height), **Plan region**, click
four points around the window, Enter. Select the dashed outline and set **Cut height** in Properties.
**Expect:** inside the outline the plan is cut at that height and the window shows; outside nothing changes;
the outline is not in the PDF.

**T-5.36.3 Matchline.** **Matchline**, two points, Enter. **Expect:** a thick dash-dot line with its text
beside the middle; the text is set in Properties and prints.

**T-5.36.4 Texture.** In 3D, **Materials** panel: choose the outer material of the walls, then **Texture**
Brick and **Apply**. **Expect:** the walls show level courses on every side; the scale is that of real bricks
(four courses in 25 cm). Do the same for a roof with Roof tiles: the tiles run down each slope. Change
**Repeat width** and **Texture turn**. Undo takes each change back.

**T-5.36.5 Own picture.** **Picture from a file...** in the same panel, choose a photograph. **Expect:** it
covers the elements of the material, one meter wide until a repeat width is set. Save, move the picture file
away, open the project again: the picture is still there. A file that is no picture is refused.

**T-5.36.6 Walkthrough.** In a plan, **Walkthrough**, click a way from outside through the entrance door into
a room, Enter. **Expect:** a dashed line follows the points; **Walkthrough 1** appears under 3D views. **Play**:
the camera walks the way at eye height, turns smoothly and returns to where it was at the end. Esc stops it at
any time. In a 3D view, turn the camera and press **Add camera** three times: the walk passes the three places.

**T-5.36.7 Picture.** In a 3D view, **Picture and video**, choose a size and **Sky**, **Save picture...**.
**Expect:** the file has that size, shows the building as the view does (style, shadows) and no level names,
axes or selection. With **Transparent**, a PNG has no background.

**T-5.36.8 Video.** With a walkthrough open, set **Time** and press **Save video...**. **Expect:** the banner
counts the pictures; you can go on working in the view; the AVI file plays in the media player of the system
and takes that time. Esc while it is saved leaves no file.

### 5.37 Release 0.2.8: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.8.

**T-5.37.1 Detail component.** In a plan or a drafting view, **Annotate > Component**, choose Steel I section,
**Place**, click two places, Esc. **Expect:** the shape follows the pointer and stands at both places; what lies
under it is hidden. Select one: **Height** and **Turn** change it in Properties.

**T-5.37.2 Repeat.** The same with Reinforcing bar, **Repeat along a path** and a spacing of 150 mm; click a
path with a corner, Enter. **Expect:** filled bars at even gaps, one at each end. Change **Spacing**: the count
follows. With Brick along a line straight up, the bricks lie level.

**T-5.37.3 Chain, baseline and ordinate.** In a plan, **Annotate > Chain**, click four grid lines, then an
empty place above them. The dimensions follow each other on one line. The same with **Baseline**: every
dimension starts at the first line, stacked. The same with **Ordinate**: the distances stand at the line ends.
Move a grid line: all three follow.

**T-5.37.4 Dimension style.** With nothing selected, in the Properties of the plan set **Dimension end mark**
to Filled arrow, **Dim. text** to 4 and **Dimension decimals** to 1. All dimensions of this plan change; those of
another plan do not.

**T-5.37.5 Title blocks.** In the project browser right-click a sheet, **Title block > Edit title blocks…**,
**New title block**. Set a name, **Along the right side**, the rows `Architect: {author}` and
`Sheet: {sheet_number} / {sheet_count}`, **Save**, **Choose a logo…** (a PNG), **Use on all sheets**. Open a sheet:
the strip shows the logo, both rows with their values and the project, sheet, date and scale. Publish it as PDF:
the same. A new sheet has the same title block; **Built-in** in the menu takes the first one back.

**T-5.37.6 DWG and one PDF per sheet.** Right-click a sheet, **Publish this sheet as DWG…**; the file opens in
another CAD program with the lines and texts of the sheet, without the logo. In the menu of **Sheets**, **Publish
all sheets, one PDF each…** writes one file per sheet.

### 5.38 Release 0.2.9: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.9.

**T-5.38.1 Sheet list.** In the Schedules panel make a new schedule of the kind Sheets. **Expect:** one row per
sheet with its number and name. Place it on a sheet; a new sheet adds a row.

**T-5.38.2 Schedule settings.** Open a door schedule, press **Schedule Settings**. Add a column, remove one, sort by width,
group by type, **Apply**. **Expect:** the table changes at once; one Ctrl+Z takes all of it back.

**T-5.38.3 Color rule.** In the same window add a rule: width less than 0.9 m, whole row, red background.
**Expect:** narrow doors are red in the table and on the sheet.

**T-5.38.4 Valve in a pipe.** Draw a pipe in a mechanical plan. **Services > Accessory**, search "check valve", click the
row, click the pipe. **Expect:** the pipe opens there and the symbol lies along it; in 3D the valve has the size
of the pipe. Select the valve, Delete: one whole pipe.

**T-5.38.5 Damper in a duct.** The same with a fire damper on a rectangular duct: it is as wide and high as the
duct. On a piece of duct shorter than the damper a message says so and nothing changes.

**T-5.38.6 Devices.** Place a smoke detector, a camera and a TV outlet. The electrical plan shows their symbols, and
a legend on its sheet names them.

**T-5.38.7 Assembly.** Select a wall with a door and the column beside it, **Manage > Assembly**. **Expect:** a new
sheet with an elevation, a plan, a section and a parts list that show these elements only; the project browser has
the set under **Selection sets** and a 3D view of it alone. Select another wall, right-click the set, **Add the
selection**: it appears in all drawings and in the list.

### 5.39 Release 0.2.10: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.10.

**T-5.39.1 Hooks.** Reinforce a concrete beam (**Structure > Rebar cage**), select its longitudinal bars, set **Bend at start**
and **Bend at end** to 90° leg. **Expect:** in 3D the bars turn up or down inside the beam; the mass in Properties grows.

**T-5.39.2 Spiral.** Reinforce a round concrete column (section `D400`), select the ties, tick **Spiral tie**. **Expect:** one bar
winds up the column. Ctrl+Z gives the ties back.

**T-5.39.3 Foundation.** Select a pad footing, **Area rebar**. **Expect:** a mesh near its bottom.

**T-5.39.4 Bending schedule.** In the Schedules panel make a **Bending Schedule** and place it on a sheet. **Expect:** one row per
shape and length; the sheet shows a sketch in each row.

**T-5.39.5 Connections.** Select a steel beam (`IPE300`) and press each new button of **Connections** in turn; undo after
each. **Expect:** cleats beside the web, a haunch under both ends, plates over the flanges at the end, stiffeners between the
flanges. A concrete beam gives a message and no plate.

**T-5.39.6 Shadow study.** **View > Shadow study**. **Expect:** a sheet with nine plans, a row per day and a column per time; the
shadows of December are the longest.

**T-5.39.7 Sun path.** In 3D open **Display options**, group Light, tick **Sun path**, turn shadows on and press **Run through
the day**. **Expect:** a ring with N, E, S, W, the arcs of the sun with the hours, and shadows that turn without stutter.

### 5.40 Release 0.2.11: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.11.

**T-5.40.1 Large project.** In a new project ask the assistant panel for `5 storey apartment with 20 flats and balconies` and
apply the proposal. Orbit, pan, click walls and windows in 3D; open the plan of a middle storey and move the pointer over it.
**Expect:** the outline follows the pointer and a click answers at once.

**T-5.40.2 Picking in a section.** Open a section. Click in the middle of a door leaf, on an empty part of a wall behind the cut
and on the name of a level. **Expect:** the door, the wall and the storey are selected in turn.

**T-5.40.3 Level names in 3D.** Click the name of a level in 3D. **Expect:** its frame lights up and Properties shows the storey.
Delete takes it away; Ctrl+Z brings it back.

**T-5.40.3a View onto a sheet.** Open an empty sheet and drag a view from the project browser onto the paper, or
right-click the paper and choose a view. **Expect:** the drawing stands where it was dropped; a view that is on a sheet
is no longer offered.

**T-5.40.4 3D view on a sheet.** Right click a saved 3D view in the project browser, **Place on sheet**. **Expect:** the sheet
shows it as a line drawing; a perspective view keeps its perspective.

**T-5.40.5 Assembly.** Select a wall and a column beside it, **Manage > Assembly**. **Expect:** the sheet has overall dimensions
and a 3D view.

### 5.41 Release 0.2.12: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.12.

**T-5.41.1 Joints and line types.** In the **Materials** panel give the brick of the outer walls the
texture **Brick**, then open an elevation. In **Display options** set the line type
of a category to dashed. **Expect:** the joints of the brick, and dashed lines of that category only.

**T-5.41.2 Site.** On a terrain draw a **Region** and a **Parking** row; type a **Setback** for a parcel. **Expect:** the region has its
material in plan and 3D, the stalls stand on the left of the line, a wall over the setback gives a warning.

**T-5.41.3 Ways.** Click two rooms with **Walking path**, then press **Escape routes** and **Access check**. **Expect:** a dashed
way through the doors with its length; the longest way out; new findings in Issues.

**T-5.41.4 Escalator.** In a project with two storeys place an **Escalator**. **Expect:** it climbs to the next level in 3D and the
floor above has an opening.

**T-5.41.5 Bill.** Schedules panel, **+**, **Bill of Quantities**. Type a unit price. **Expect:** the amount and the totals follow. Draw another
wall: the quantity of its item grows. Moving to a row selects what it measures.

**T-5.41.6 Table of two directions.** In a door schedule open the settings and choose **Spread Over Columns: Storey**. **Expect:** a
column per storey with the number of doors and a total.

**T-5.41.7 Concrete.** Draw a **Retaining wall**; select a column and press **Column capital**; select a floor and press **Ribbed
slab**, then tick **Both directions**; press **Lintels**; click a beam with **Hole in beam**. **Expect:** each shows in 3D; Ctrl+Z
takes it back.

### 5.42 Release 0.2.13: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.13.

**T-5.42.1 Masses.** Draw two overlapping outlines with **Mass**, give one a smaller height in Properties and the other **Top size**
0.8. Draw a third across them and tick **Void**. **Expect:** solid bodies in 3D, the void cut out of both, its edges in red.

**T-5.42.2 Sides.** **Push side**: click a side of a mass in a plan, then a point outside. **Wall on mass** and **Curtain on
mass**: click a side each. **Expect:** the side moves square to itself; one wall or curtain wall on every storey of that side.

**T-5.42.3 Build.** Select both masses and press **Build from mass**. **Expect:** one building: no walls between the two, a terrace on
the lower top, a roof on the higher one; the masses stay as frames. One Ctrl+Z takes it back.

**T-5.42.4 Results.** Place three columns and two beams on them, open **Results** in the Structure tab, select the beams and press
**Put on the selection**. Change **Shown**. **Expect:** diagrams over the frame in 3D with their largest values; stress colors the members;
after a beam moves, the diagrams follow.

**T-5.42.5 Bodies.** **Draw body**: an outline in a plan, Enter. With it selected **Add to body** and **Cut hole**, an outline each.
**Expect:** a body in 3D, then a second one, then a hole through both. **Height** in its type changes it. **Turn body** with a half section
gives a round body.

**T-5.42.6 Between points.** Click four points, Enter. **Expect:** three railed panels, more posts in the longer ones.

**T-5.42.7 Tags.** Tag two doors, give one the outline **Hexagon** in Properties, press **Match tags**. **Expect:** both hexagons.

### 5.43 Release 0.2.14: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.14.

**T-5.43.1 Scan.** Link a LAS, LAZ, E57 or PLY file of a building with **Link**. **Expect:** the points in 3D in their colors
after a moment, the slice at the cut height in a plan. Move the link; save, close and open the project: the scan is where it was.

**T-5.43.2 Moved scan.** Move the scan file to another folder and open the project. **Expect:** only the frame of the scan.
Set the new path in Properties. **Expect:** the points are back.

**T-5.43.3 Energy.** Open a house with rooms, press **Performance** in the Calculations tab. **Expect:** the year in kWh, twelve pairs
of bars and a list of the rooms. Under **Climate and values** lower the January temperature and press **Keep**. **Expect:** more
heating; one Ctrl+Z takes it back.

**T-5.43.4 Carbon.** The **Carbon** tab. **Expect:** the materials, largest first. **Copy the table** pastes into a spreadsheet.

**T-5.43.5 Daylight.** The **Daylight** tab, in a plan and in 3D. **Expect:** a color map on the floors, bright at the windows, dark
inside. Make a window wider: the map follows.

### 5.44 Release 0.2.15: what to try by hand on Windows

Use a release build, as in 5.29. T-5.29.1 applies with version 0.2.15.

**T-5.44.1 Shop drawings.** Draw a duct with two bends and a pipe of 8 m. Select nothing and press **Fabrication** in the Services
tab. **Expect:** the plan of the runs opens with a tick at every joint and a mark at every part. The project browser has new
sheets: the runs with the parts list, the flat patterns of the duct, the cut list of the pipe.

**T-5.44.2 They follow the runs.** Make the duct wider. **Expect:** the marks, the parts list and the flat patterns change.

### 5.45 Photorealistic pictures

**T-5.45.1 A house by day**

1. Open or generate a house, open its 3D view and use **Picture and video** in the View tab.
2. Choose **Photorealistic, draft** at **Rendering** and 1280 x 720, then **Save picture**.
3. Keep working while the banner counts.

**Expect:** a picture from the same camera with a sky, soft shadows of the sun, glass that reflects
and lets light through, and the images of the materials. Esc during the work saves nothing.

**T-5.45.2 A room by night**

1. Place a **Luminaire** under the ceiling of a room. Its Properties show light, color of light and
   beam.
2. In the display options of a 3D view inside the room set the time of the sun to night.
3. Save a photorealistic picture; change the color of light to 2700 and save another.

**Expect:** the lamp lights the room, the corners are darker, and the second picture is warmer.

### 5.46 Macros

**T-5.46.1 Record and repeat**

1. In a project with one storey open **Macros** in the Manage tab and choose **Record**.
2. Draw a wall, place a door in it, choose **Stop recording**.
3. Open **Steps**, change the height of the wall, type a name and choose **Save**.
4. Set **Offset** to 0 and 4 m and **Times** to 3, then **Run**.

**Expect:** three more walls with a door each, 4 m apart, with the new height. One Undo takes all
three back. A step undone during the recording is not in the macro.

**T-5.46.2 On other elements, in another project**

1. Select a wall and place a window in it. Set **Last steps** to 1 and choose **Make macro**, then
   save it as `Window`.
2. Select three other walls and choose **Run**.
3. Open another project, select a wall there and type `macro window` in the command line.

**Expect:** each selected wall has the window. Without a selection the message asks for one.

### 5.47 Node graphs

**T-5.47.1 An example, changed and run again**

1. Open **Node graphs** in the Manage tab and choose **New**, **Columns on a grid**.
2. Choose **Run**. Then set the number to 6 and choose **Run** again.
3. Undo once, and once more.

Expect: twelve columns 5 m apart; after the second run twelve columns 6 m apart and none of the old ones. The first
undo brings back the 5 m columns, the values in the window follow.

**T-5.47.2 Wires**

1. Add **Numbers and lists**, **Formula** and write `x / 2`. Pull a wire from the number to its input `x`, and one from its
   output to the input **X** of the grid.
2. Pull a wire away from its input and let it go on the empty canvas.
3. Pull a wire from the output of the grid to the input of the formula.

Expect: the points of the grid change at once, half as far apart along X. The wire that was let go is gone. The last wire
is refused, since the two nodes would need each other's result.

**T-5.47.3 Elements that are there**

1. Add **Elements**, **Elements of a kind** (walls, filter `length > 5`), **Value of elements** (name `length`) and
   **Change**, **Set Property** with the field `height`.
2. Wire the elements to the value and to the property, the value to a formula `x / 2` and that to the value of the
   property. Run.

Expect: every wall longer than 5 m is half as high as it is long; one undo brings all heights back.

### 5.48 Areas, room program, finishes and numbers

**T-5.48.1 Ratios**

1. Draw a closed property line of 20 by 25 m and a house of 10 by 10 m (outer faces) with two storeys on it.
2. Open **Areas and Room Program** in the Rooms group. Set the largest coverage to 0.15 and choose **Keep**.

**Expect:** plot 500 m², coverage 0.20 in red with its limit, floor area ratio 0.40, two storeys of 100 m². Undo takes the
limit back, and the field follows.

**T-5.48.2 Room program**

1. In the second tab choose **Add a room**, name it as a room of the house, ask for 2 and a least area larger than it has.
2. Write the name of another room under **Beside**. Choose **Keep**.

**Expect:** the line counts the rooms, says which are too small and which are not beside the other; each button selects them.

**T-5.48.3 Finishes**

1. Give two rooms a floor and a wall finish, then make the schedule **Finishes**.

**Expect:** one row for each finish with its area and its rooms; a door in a wall takes its area off the walls.

**T-5.48.4 Renumber**

1. Open **Renumber**, choose rooms and the pattern `{level}{n}` with two digits, then **Number all**.
2. Choose **Along a line…**, click points through some rooms from the right and press `Enter`.

**Expect:** rooms of the lowest storey are 001, 002, …, those above 101, …; the second run numbers in the order of the line and
leaves rooms far from it alone. Each run is one undo step.

### 5.49 Workbooks, key tables, kept dimensions and layers

**T-5.49.1 A workbook read back**

1. Open a door schedule, save it as a workbook, change two widths and a mark in it and save it.
2. Choose **Read the workbook back** and the file.

**Expect:** the doors have the new values; one undo takes all of them back. A workbook of another program is refused.

**T-5.49.2 Key table**

1. Open **Key tables** in the schedules panel, choose **New table** and **Take the keys of the model**.
2. Fill the floor finish of two rooms and choose **Save and apply**. Change one of these finishes in the properties.

**Expect:** rooms of these names have the finish, also those with a number behind the name. After the change the window says that one
value differs; **Apply again** puts it back.

**T-5.49.3 Locked and equal**

1. Dimension four parallel walls in one chain, select it and set **Keeps** to **Its lengths**. Move the second wall.
2. Set it to **Equal distances**, then move the last wall.
3. Lock it again and drag an end of a wall so that a length changes.

**Expect:** all four walls move together; then the distances are equal and stay so; the third step gives a warning, and **Restore** in
the properties of the dimension puts the wall right.

**T-5.49.4 Split layers**

1. Draw a room of four walls with a type that has layers outside its core, with a door. Select the walls and choose **Split
   layers** in the Modify tab.
2. Select the inner layers and give them another phase.

**Expect:** the plan looks as before, each layer can be selected, the door goes through all of them, and a view of the earlier phase
does not show the inner layers.

### 5.50 Presentation views, color schemes, glass roofs and claddings

1. Open a house, go to 3D, open the display of the view from the button at the lower left and choose **White model**, then
   **Drawn by hand**. **Expect:** white faces; wavering dark lines without color.
2. Under **Taken apart** set both distances to 3. **Expect:** the storeys and the roof stand apart. In a saved 3D view, select a
   wall and move it by `5, 0, 0` under **Moved elements**.
   **Check:** it moves with its windows here and nowhere else; undo brings it back.
3. Open a plan with rooms, press **Color rooms**, choose **Area** and write `10; 20`. **Expect:** three ranges and a legend with
   counts. Change a color, drag the legend, then choose **Not colored**.
4. Select a roof, press **Glass roof**. **Expect:** glass on bars on every slope, one bar on each ridge and hip. Repeat with a vault
   and a dome.
5. Select two outside walls that meet, press **Cladding**. **Expect:** panels in front of both that meet at the corner and leave the
   windows free. Change the distance in the properties, cut a section through the wall and look at the air space.

### 5.51 Shaping and reading the ground

1. Draw a terrain around a house with foundations or a basement, clear the selection and press **Excavate**. **Expect:** the plan shows
   the pit with its banks; the ground around the house looks as before; the properties list what is dug out and filled in again. Take
   **Filled up around the building** off: the pit is open in 3D.
2. Press **Road**, click three points across a slope, press Enter. **Expect:** a road with sidewalks, a rounded corner and banks; its
   properties list length, cut and fill. Halve the steepest slope: cut and fill grow.
3. Press **Ground map** four times in a plan. **Expect:** slope, height, direction, off, each with a legend. Do the same in 3D.
4. Link a scan of a site, press **From scan**. **Expect:** a terrain without the buildings and trees of the scan.

### 5.52 Following a link, clash upkeep and two versions

1. Save a project with two grid lines and two columns, link it into another project and choose **Follow link**. **Expect:** the
   grid lines and columns stand here as elements of their own.
2. Move a column in the first project, save, and reload the link. **Expect:** an issue in the Coordination panel names the column
   and how far it moved. **Take over** moves the column here and closes the issue.
3. Run a clash check with a pipe through two walls. **Expect:** the issues stand under the element they share. Accept one, move the
   pipe away and check again: the open ones close; the eye button shows them.
4. Save a copy, move a wall, delete another, add a third, and **Compare** with the copy. **Expect:** green, orange and red in the plan
   and in 3D, a list whose rows go to their elements, and no colors after the window is closed.

### 5.53 Light of the rooms and loads of the panels

1. Draw an office of 8 by 5 m, place a room called "Office" and one lamp in it, make a circuit with a panel, and open **Electrical**
   in the Services tab. **Expect:** the room is listed far below 500 lx with a warning and colored on the plan.
2. Click the room, then **Lay out lamps**. **Expect:** even rows of lamps, the room at 500 lx or a little more, the lamps on the same
   circuit; one undo brings the old lamp back. Set 300 lx and lay out again after deleting some lamps: fewer lamps.
3. Place a second panel, select both panels and make a circuit. Open **Panels**. **Expect:** the upper panel shows the demand of
   the lower one, and a single-line diagram on a sheet hangs the lower panel below the circuit that feeds it.
4. Make three circuits of sockets and press **Even out phases**. **Expect:** L1, L2 and L3 carry about the same.

### 5.54 Publishing a package, passwords and printing

1. In a project with two sheets and a schedule press Ctrl+P (or **Publish and Print** in the Exchange tab). Choose **Each Sheet**, DWG,
   IFC and schedules, and save the setup. **Expect:** **Publish Files** is active only once the setup is saved.
2. Publish into an empty folder. **Expect:** a PDF and a DWG for each sheet, one IFC file and a workbook for each schedule, named as
   the example under the pattern shows.
3. Tick the password, type one and publish again. **Expect:** a PDF reader asks for the password and opens the file with it. Close
   the window and publish a PDF from the ribbon: it opens without a password.
4. Choose a printer and print one sheet with **Fit to Paper** off. **Expect:** a wall of 10 m measures 100 mm at 1:100 on the paper.
   With it on, the whole border of the sheet is on the paper.

### 5.55 Tags, detached drawings, details and keynotes

1. Draw a wall with five doors close together and tag them all. **Expect:** no tag covers another. Drag two tags onto each other and
   press **Move Tags Apart** in the Annotate tab. **Expect:** both can be read again; one undo puts them back.
2. Open **Details** and press **Detach from Model** in a plan. **Expect:** a new drafting view in the project browser looks like the
   plan. Move a wall in the plan: the drawing stays, and **Compare with Source View** in it says that the plan has changed.
3. Choose **Strip Foundation** in **Details**, press **Place** and click in a drafting view. **Expect:** the outline follows the
   pointer, and the detail with its notes lands where you clicked. Select some lines, give a name and keep them: the new detail is
   in the list of another project too.
4. Add `07.21` with a text in **Keynotes** and place the key in a plan. Put the plan on a sheet, right-click the sheet in the project
   browser and add its keynotes. **Expect:** the list on the sheet shows 07.21 with its text, and no key that no view shows.

### 5.56 Turned and colored drawings on sheets

1. Open a sheet with a plan and right-click the plan in the sheet window. Press **Turn left**. **Expect:** the plan stands on its side,
   its title stays level under it, and the texts can be read. Set **Rotation** to 30. **Expect:** the plan turns by 30°, room names
   stay level, and the north arrow of the sheet turns with it. One undo goes one step back.
2. Set a true north angle in the project location and orient the plan to **True north** in the Properties panel. **Expect:** the plan
   on the sheet turns by that angle and the north arrow points straight up.
3. Place a 3D view on a sheet, right-click it and press **Colors**. **Expect:** its faces have their colors under the lines, also in
   the PDF. Switch on shadows in the display of that view. **Expect:** the sheet shows them.

### 5.57 Materials of stairs, structure, terrain and furniture

1. In the Materials panel give a material a texture, for example wood boards. Select a stair, choose that material at **Material** in
   the Properties panel. **Expect:** treads and sides show the boards, the railings stay dark. One undo takes them off.
2. Do the same for a column, a beam, a terrain and a piece of furniture. **Expect:** each shows the texture; with no material chosen
   it has its former color.
3. Rename the material. **Expect:** the elements keep it. Try to delete it. **Expect:** it is refused.
4. Export the model as OBJ and as GLB. **Expect:** PNG files stand beside the OBJ, and both files show the textures in a viewer.

### 5.58 Polygon crops, section lines and callouts of sections

1. In a plan, choose **Draw crop** on the View tab, click the six corners of an L around a part of the building and press Enter: only
   what lies in the L is drawn. **Remove crop** in the Visibility panel shows the whole plan again.
2. Draw a stepped section through the plan, then click its line. Drag the square at an end, the diamond on the step along the line,
   the diamond in the middle of a stretch across it, and the far one to change the depth. Open the section: the drawing follows. Undo
   takes each drag back.
3. Open the section, click a window and choose **Callout** in the Visibility panel. A new view opens or appears in the project browser
   at twice the scale; the section shows its frame and its name. The plans do not mark it.

### 5.59 What follows a door or a duct

1. Put a lintel over a door, then drag the door along its wall and change the height in its type: the lintel follows. One undo takes
   both back.
2. Split a layered wall with a door into its layers and drag the door: the holes of all layers follow. Delete the door: the holes
   go too.
3. Cut the openings of a duct through a wall, then move the duct sideways and make it wider: the opening follows. Move the duct away
   from the wall: the opening goes.

### 5.60 Families with parts and paths

1. Press Component: pictures of the families appear. Choose Furniture as the kind, hold the pointer over a table to read its size
   and click it. Place it, then give its top and its legs different materials in Properties: 3D and an exported GLB show both.
2. Press Body along path and click an L in the plan, then Enter. Change Width and Height in the family's type: the body follows.
3. Type `archbuilder.family.sweep round=true width=0.05 corner_radius=0.3 offset=0.9` and click a few points: a bent handrail.
4. Type `archbuilder.family.draw corner_radius=0.2 height=0.75` and draw a rectangle: its upright edges are round.

### 5.61 Detail components of the project

1. Draw a few detail lines and a region in a plan and select them. In the Details window type a name and press Keep selection as
   component. Open the component window: it is at the end of the list. Place it once, and once along a path.
2. Press Change…, click a free place, add a line, select it all and keep it under the same name: every place changes.
3. Select a placed one and a wall, press Follow element, then move and rotate the wall: the detail goes along. Undo restores both.

### 5.62 Reinforcement: laps, curved and sloped hosts, tags

1. Draw a 20 m beam of concrete and give it a cage: the bending schedule lists pieces of 12 m and a rest. Change Bar length and Lap
   of the set in Properties: the pieces change.
2. Give a curved wall and a sloped floor a mesh: the bars follow. Cut a section to see the cover.
3. Give a retaining wall a mesh: four sets appear, two in its stem.
4. Type `archbuilder.annotation.tag_all category=rebar` in a plan: tags with position numbers like those of the bending schedule.

### 5.63 Pressure losses, fan and pump, gas pipes

1. Draw a supply duct from an air handling unit with two diffusers at different distances. Press **Pressure** on the Calculations tab: one
   circuit appears with flow, pressure, shaft power and motor. The farther diffuser is the hardest way, the nearer one names the
   pressure a damper takes away.
2. Change Margin and Efficiency: pressure and power change. **Copy table** puts the ways on the clipboard.
3. Connect a boiler and a radiator with a supply and a return: the way counts both, and no lift.
4. Give a gas pipe from the boiler to the meter end the class gas and press **Size**: it takes the smallest pipe that loses at most
   100 Pa over the whole way.

### 5.64 Fire safety

1. Open a project of two storeys with rooms, a stair and an outside door. Press **Fire safety** beside **Escape routes**.
   Expected: **Ways out** lists every room with the length of its way, the longest first. A click selects the room.
2. Go to **Exits**. Expected: every storey with its people and exits, and every exit door and stair with its width and the width needed.
3. Raise **Door width per person**. Expected: doors that are too narrow get a warning sign.
4. Go to **Fire zones**, select two rooms, type `A`, press **Selected rooms into zone**; put the other rooms into `B`.
   Expected: both zones with area and people, and below them the walls and doors between them without a fire resistance.
5. Select such a wall and type `90` for **Fire resistance (min)** in the properties. Expected: it leaves the list.

### 5.65 Energy hour by hour

1. Open a house with rooms and windows, press **Performance** on the Calculations tab and note heating and cooling.
2. Press **Weather file…** and choose an EPW file of the place. Expected: its name appears, and two lines tell the highest heating
   and cooling with their day and hour.
3. Draw a tall wall close to the south windows. Expected: the cooling falls. Undo.
4. Open the settings, raise **Sun kept out by blinds** to 0.7 and **Colder at night by** to 3. Expected: less cooling, less heating.
5. Press **Copy hours** and paste into a spreadsheet: 8,760 rows. Press **Without weather file**: the monthly figures come back.

### 5.66 Lamp files and glare

1. Open a room with a lamp and the electric window, page of the light. Click the room. Expected: a line tells the glare and its limit.
2. Select the lamp and press **Lamp file…**, choose an IES or LDT file. Expected: the light of the room changes.
3. Make a photorealistic picture of the room at night. Expected: the light falls on the walls as the file says.
4. Press **Without file**. Expected: the light of before.

### 5.67 Layers, layouts and pictures of DWG and DXF files

1. Open **Publish** and unfold **Layers of DWG and DXF Files**. Give the walls the layer `Duvar` and the color 1.
2. Choose DWG and **All sheets in one DWG or DXF file**, keep the setup and publish it. Expected: one DWG file, and a
   PNG file for each picture of the sheets.
3. Open the DWG in a CAD program. Expected: a layout for each sheet with its number and name, the walls red on the layer
   `Duvar`, and the logo of the title block in its place.
4. Press **Usual Layers**. Expected: the walls are on `A-WALL` again.

### 5.68 Codes and requirements of the IFC file

1. Press **IFC Data** on the ribbon (or type `ifcdata`). On **Classification** type the system `Our Codes`, the code `21.1` and
   a title, choose **Walls** for **For** and press **Give Code**. Select one wall, choose **Selected elements** and give it `99`.
2. On **Requirements** choose walls, **A classification code**, the system `Our Codes` and the allowed values `21.1|21.2`, and press
   **Add Requirement**. Press **Check the Model**. Expected: an issue that names the wall with the code `99`.
3. Press **Save as IDS…**. Expected: the IDS file opens in another IDS checker with the same requirement.
4. Export the project as IFC. Expected: the walls carry the codes; masses, hangers and connections with several plates are in the file.

### 5.69 Pits, crossings and plants

1. Draw a terrain and a floor 3 m under it, press **Excavate**, select the pit and clear **Filled up around the building**. Give it a
   **Step height** of 1.5 and a **Step width** of 1. Expected: the banks go down in steps. Give it a **Ramp width** of 4: a ramp
   leads down at the longest side; **Side of the ramp** moves it.
2. Draw a **Road** with a **Walk width** of 1.5 across the site and a second one that ends on it. Expected: the crossing is one
   surface, its corners are round, the sidewalks go around them and the plan shows no line across the mouth.
3. Give a road a **Slope across** of 0.02. Expected: it falls from its middle to both sides, or to the right only.
4. Press **Planting** and click along the road, then Enter. Expected: a row of trees on the ground. Select a shrub, press
   **Planting** and close an outline: shrubs fill it and leave the road free.

### 5.70 Prices from a file and bills compared

1. Make a bill of quantities in the schedules and press **Price library** beside it, or type `prices`.
2. Press **Import Prices…** and take a `.csv`, `.txt` or `.xlsx` file with a heading such as code, description, unit and price.
   **Expect:** the list is named after the file and tells how many works it has.
3. Find a work, select it and press **Add to Bill**. **Expect:** it is a work item with the price of the list.
4. Type a name, press **Keep This Bill**, then change a price or add a wall. Open **Comparison**.
   **Expect:** the bill as it is, beside the kept one and the list, with totals and the difference in percent.
5. Change prices in the file and import it again, then press **Use These Prices**. **Expect:** the list stays one, and the work items have the
   new prices. Undo brings the old ones back.

### 5.71 Filters, single lines and trying a template

1. Open a plan, then **Visibility** and **New filter**. Choose Walls, add the condition Thickness is more than 0.15, then a group with
   two more conditions and choose **any**. Save it and give it a color. **Expect:** only those walls take the color.
2. Press **Linework**, choose **Hide** and click a line of a roof. Choose **Thick** and click another. **Expect:** only that stretch changes;
   the choice that takes a change back restores it.
3. Open the 3D view, **Visibility**, and give Walls a transparency of 60 %. **Expect:** the rooms show through the walls.
4. In a plan choose a template and press **Use for this view**. **Expect:** the view takes its look and a line says so; **End** brings the old
   look back.

### 5.72 Shadows, fading and outline in elevations

1. Open an elevation, then **Visibility** and **Presentation**. Turn on **Shadows**. **Expect:** the eaves and balconies throw a shadow to
   the lower right.
2. Choose the sun of the project. **Expect:** the shadow follows the time of day and the north of the project.
3. Give an outline weight and a fade. **Expect:** the building has a heavy edge, and what stands farther is lighter.
4. Put the view on a sheet and publish it. **Expect:** the PDF looks the same.

### 5.73 Permit drawings

1. Draw a property line around a house with rooms. Press **Permit Drawings** on the tab with **Publish**, or type `permit`.
2. Fill in town, map sheet, block and parcel and press **Save**, then **Make the sheets**. **Expect:** the steps are counted, then the browser
   has the sheets: `A-000` with the ratios, the areas by storey and the sheet list, the site plan, the plans, sections and elevations.
3. Press **Make the sheets** again. **Expect:** nothing is made twice. One undo takes the whole set back.
4. Delete the property line and look at the window. **Expect:** it says that there will be no site plan.

### 5.74 Building code check

1. Draw a flat with a bedroom 2 m wide, a hall 1 m wide and a door of 80 cm. Name the rooms. Press **Building code check** beside
   **Access check**. **Expect:** the issues name each one with the value found, the value asked for and the article.
2. Make the bedroom wider, delete its issue and run the check again. **Expect:** that finding does not come back.
3. Type `archbuilder.issue.from_code window=0.1`. **Expect:** rooms with little glass are listed as well.

### 5.75 Corners of three walls, walls through roofs

1. Draw three walls that meet in a point and step through the corner with the corner tool. **Expect:** besides the known ways, one wall runs
   through and the others stop at it one after the other; nothing overlaps.
2. Draw a wall across a house that is higher than its roof, select it and the roof and join them. **Expect:** the roof runs through the wall in
   section, and the wall goes on above it.
3. Run a duct through a wall on an arc and make the openings for runs. **Expect:** the opening follows the curve.

### 5.76 Sloped beams, ends of members, setting out of columns

1. Join a sloped beam with a wall or a column it runs through. **Expect:** the volume of the one that gives way falls by the shared part; **Swap**
   turns it around.
2. Select one beam and drag an end in plan, then one end in a section or in 3D. **Expect:** only that end moves. Drag the top of a column in
   3D: it grows, and near a level it stops at it.
3. Put grid lines, columns on two storeys and their reinforcement in the project. On a sheet choose **Setting out of columns**. **Expect:** a row
   for each storey, columns that are alike in one field, the section to scale with bars and ties, and the distances of its faces to the grid
   lines in centimeters. A width given to the item makes the table narrower and longer.

### 5.77 Kinked beams and the check of reinforcement

1. Select a beam and choose **Kink**, then a point on it and a height. **Expect:** the beam rises to that height there; its cages turn with it.
2. Open **Reinforcement check**. **Expect:** each column, beam, slab, wall and foundation has a row with what it has and what it needs; elements
   without bars are named first; a click on a row selects the element.
3. Draw a retaining wall and change the weight and the friction of the soil in the window. **Expect:** the safety against tipping and sliding and
   the pressure under the base change with it.
4. Give the material of a column a higher concrete class. **Expect:** the laps of its bars get shorter.

### 5.78 Profiles of roads and shoring

1. Create a road over sloped ground, choose **Road height**, click a point of the road and type a height. **Expect:** the road passes that height
   there, and its slopes meet in a curve. A larger **vertical curve radius** in the properties makes the curve longer.
2. Let two roads cross and choose **Mark heights**. **Expect:** the plan shows the height of the middle and of each corner of the crossing.
3. Open a sheet, choose **Add**, then **Road sections** and the road. **Expect:** a drawing of the ground and the road along it with a table of
   heights, and the cross sections under it.
4. Excavate a pit and choose **Shoring** with it selected. **Expect:** bored piles with capping beams and anchors stand around the pit.
   The sizes are a start and no design.

### 5.79 Branches, tapers and shared hangers

1. Draw a duct, a smaller one that starts at its end, and one that starts on its middle. **Expect:** a taper and a collar stand between them in 3D,
   and **Fabrication** lists them as Transition and Branch.
2. Draw two pipes beside each other, select both and choose **Shared hangers**. **Expect:** channels on two rods hold both.
3. Add the schedule **Hangers**. **Expect:** a row for equal hangers with the rod (M8 and up), its length, the channel and the load in kN.
4. Give a pipe that passes a floor a hanger spacing. **Expect:** a clamp stands on the floor around it.

### 5.80 Protection of the circuits

1. Open **Electrical** and choose **Protection**. **Expect:** each panel with its short-circuit current, and the circuits, those with
   something to put right first.
2. Click a circuit of sockets. **Expect:** its figures and, in words, that it needs a device for residual current.
3. Choose **Add 30 mA where needed**, then **Fit the conductors**. **Expect:** the list gets shorter; Undo takes each back in one step.
4. Under the settings, make the service cable longer. **Expect:** the short-circuit currents fall.

### 5.81 Price analysis and payments

1. Make a bill of quantities, open **Price Library** and choose **Unit price analysis**. Click a work, add labor and material with amounts and
   prices, set **Overhead and profit** and choose **Save**. **Expect:** the price of the work in the bill is the one of the analysis.
2. Set a new price for a resource under **What the whole bill needs**. **Expect:** every work that uses it has a new price.
3. Choose **Payments**, then **New Payment**, type what is done, add a deduction and save; make a second one. **Expect:** the second one counts
   what the first had as done before. A sheet item **Interim payment** shows the last one.

### 5.82 People and the handover file

1. Open **IFC and Handover Data**, choose **People**, add two and choose **Save as COBie…**. **Expect:** the spreadsheet has both on its first
   sheet, and sheets for zones, systems and drawings.

### 5.83 A drawing with several plans

1. Load a DXF or DWG with the plans of several storeys beside each other, each with a title such as "Ground floor plan". Choose the underlay
   and **Model from an underlay** in the assistance panel. **Expect:** **Every plan on its own storey** is offered with the storeys it found.
2. Apply the proposal. **Expect:** each plan stands on its storey, one above the other, with stairs and furniture.

### 5.84 The shared library

1. Choose **Shared Library** and give a folder. Select a few elements, type a name and choose **Keep the selection in the library**.
   **Expect:** the set is in the list.
2. Open another project, click the set and choose **Place the elements**. **Expect:** they come with their types, families and materials, and
   placing them twice makes no second copy of a type.
3. Put a project file in the folder, choose **Read again** and click it. Choose a family and a wall type, then **Bring the chosen ones**.
   **Expect:** both are in the project, the wall type with the materials of its layers.

### 5.85 Typical storeys

1. With two storeys, open **Typical Storeys** and make the upper one as the lower one. **Expect:** it asks before it replaces what stands there.
2. Move a wall on the lower storey. **Expect:** the wall above moves too, and Undo takes back both in one step.

### 5.86 The construction programme

1. Open **Construction Programme** and choose **Draft from the model**. **Expect:** tasks storey by storey with their days.
2. Drag the day or choose **Play** with a 3D view open. **Expect:** the building grows; **Show all** brings everything back.

### 5.87 Tiles

1. Open **Tiles**, choose a room, give the size and the joint and choose **Apply**. **Expect:** the plan shows the tiles, and the window counts
   whole and cut ones. **Even cuts at the walls** changes both.

### 5.88 Frames of roofs, walls and floors

1. Select a roof and choose **Frame**, then **Frame** in the window. **Expect:** rafters, purlins and posts stand under it in 3D. Make the roof
   steeper: they follow.
2. Do it with a wall that has a window. **Expect:** studs beside the window, a header over it. **Cut List** adds a schedule of the pieces.

### 5.89 Rain and waste

1. Open **Rain and Waste** with a roof that has gutters and choose **Make Downpipes**. **Expect:** pipes from the gutters to the ground.
2. Raise the rain and choose **Apply**. **Expect:** more downpipes are needed.

### 5.90 Damp and noise

1. Open **Damp and Noise** and choose the outer wall. **Expect:** U-value, sound reduction, and whether water condenses in it.

### 5.91 Solar panels

1. Open **Solar panels** and choose **On every roof**. **Expect:** panels on the sunny slopes and the electricity of the year.
2. Create a tall mass to the south. **Expect:** the shade in percent rises and the electricity falls.

### 5.92 Earthquake and wind

1. With columns, slabs and concrete walls, open **Earthquake and Wind**. **Expect:** the forces and movement of each floor.
2. Put a concrete wall at one edge only. **Expect:** the floor turns, said in words, with **Select What Hangs** where something begins in the air.

### 5.93 Editing in sections and elevations

1. Open a section, select a window and drag it up and to the side. **Expect:** it moves both ways in steps of 5 cm; one Undo takes both back.
2. Drag a level line up. **Expect:** the storey goes along.
3. Choose **Detail line** and click two corners of the drawing. **Expect:** the line snaps to them and stays in this view only.

### 5.94 Free forms

1. Draw a mass, open the 3D view and select it. **Expect:** small squares on its corners, the middles of its sides and its top.
2. Drag one outward, another up with Ctrl. **Expect:** a dashed preview with the distance; then the body bends around the place. One Undo takes one back.
3. Open **Free form**, choose **Diamonds** and **Lay panels**. **Expect:** panels all over the body and the count of kinds; warped panels are named, triangles are not.
4. Choose **Frame behind…** and then **Frame**. **Expect:** members under the joints that follow when the mass is pulled again.
5. Choose **Panel list**. **Expect:** a schedule with a line for every kind.

### 5.95 A model from a picture or a PDF page

1. Lay a PDF floor plan written by a drafting program with **Exchange > Underlay**, and give it its true size with **Align** and a known length.
2. Choose **To model**. **Expect:** the window says that the underlay is a picture. **Read the lines**. **Expect:** a second underlay with the lines of
   the page is chosen, with the layers or pens of the file. Say which layer holds the walls if none is named for it, and **Make the model**.
   **Expect:** a proposal as in T-5.34.1, with the names of the rooms.
3. Do the same with a scan or a photo from straight above. **Expect:** layers `walls` and `lines`; walls and doors are proposed, rooms have no names.

### 5.96 Several buildings at angles

1. In the assistant ask for "avlu etrafında 4 blok site, 3 katlı". **Expect:** the blocks look to a court; no two are closer than on the site of
   blocks in rows. Accept. **Expect:** rooms, structure, services and site stand with the blocks, and each block has its plans.
2. Ask for "20 derece dönük 2 katlı ofis" in a new project. **Expect:** the walls stand 20 degrees counterclockwise and the plan keeps north up.

### 5.97 Models, maps and heights from files

**Link** a glTF or OBJ file, then a GeoJSON map; **Terrain from File** with an ASC file that covers the place of the project. **Expect:** the
model stands upright at its true size (turn it in Properties if its file has another upright axis), the buildings of the map stand on their
outlines, and the terrain lies around the project. **Setting-out Points** writes a table with coordinates.

### 5.98 Fire water and low voltage

In an office with rooms open **Fire Water** and lay it out, then **Low Voltage**. **Expect:** heads and pipes in the rooms, cabinets near the
stairs, a flow, a pressure and a tank; outlets, access points and detectors with symbols on the electrical plan. A click on a line selects it.

### 5.99 Cables and trays

With circuits and trays in the project open **Cables**. **Expect:** a line for each tray with its fill; **Size Trays** widens a tray that is too
full, and the list has the length and the way of each cable.

### 5.100 Steel for the workshop

In a steel frame with end plates choose **Shop Files**. **Expect:** a zip with `list.csv`, `nc` and `dxf`; equal beams share a mark, and a beam is
shorter by its end plates.

### 5.101 Precast panels and the bending file

Select a straight wall and a flat floor, open **Precast**, type a width and choose **Divide**. **Expect:** the joints show in the plan and the
elevation and keep clear of the openings, the list has the marks and masses, and **Write Panel Files** makes a zip. **Cast in Place** takes the
panels away. **Bending File** writes an `.abs` file with a line for each position of the rebar schedule.

### 5.102 Comfort, wind and sun

Import a weather file in **Performance**, then open **Comfort**. **Expect:** the hours each room is too warm, how people feel by month, a wind rose
by season, and on the last tab the hours of sun as colors on the outside walls.

### 5.103 A picture all around and a page to send

1. Put a camera in a room, open **Picture**, choose **All around** and save. **Expect:** a picture twice as wide as high that a 360° viewer turns.
2. Write the presentation page and open it in a browser. **Expect:** the building turns while the pointer moves over it.

### 5.104 Upkeep and room sheets

1. Select a component with a room around it, open **Maintenance** and fill in the installation and an interval. **Expect:** the day it is due.
2. Choose the room sheet of a room. **Expect:** a sheet with plan, views, finishes and equipment.
3. Write the labels and print the page. **Expect:** a phone reads the mark, the serial number and the room from each QR code.

### 5.105 A building from a scan

Link a scan of a building seen from inside, open **Scan to Building** and choose **Find**. **Expect:** walls, columns and floors drawn over the points,
dashed where one side only was seen. Leave some out and make the rest. **Expect:** walls on the storeys at their heights; one undo removes all.

### 5.106 Comparing designs

1. Draw a closed property line, open **Compare Designs**, choose **Volumes for the Site** and **Find the Best**. **Expect:** ten volumes; the one
   under the pointer shows in the view.
2. Make three of them. **Expect:** a set of options; **Design Options** lists them with area and storeys, and a click shows another one.

### 5.107 Windows and doors made of panes

1. Select a window, open the type panel and go to **Panes**. Choose **Three, the middle one fixed**, make the type 2400 mm wide and
   apply. **Expect:** every window of the type shows three sashes in 3D and in the plan, and the leaves of the outer two.
2. Click the middle pane in the picture, give its column two rows and a row height of 400, and choose **Tilts in at the top**.
   **Expect:** the picture shows the triangle; apply and look in 3D. Undo takes it back in one step.
3. In a plan choose **Window legend** and click a free place. **Expect:** each window type to scale with its opening signs, pane widths,
   size, sill height and number. Do the same with **Door legend**.

### 5.108 Heat insulation by TS 825

1. Click **Damp and Noise** and go to the heat insulation part. Give the project an address with a province, or choose a zone.
   **Expect:** the zone, the U-value of each part beside its limit, and the yearly energy beside the limit of the use.
2. Press **Save report** and open the page in a browser. **Expect:** the same values in Turkish and English, ready to print.

### 5.109 Laying out a kitchen

1. Select a room with a door and a window and click **Kitchen**. **Expect:** the units stand in a small plan of the room with the sink
   under the window, away from the hob, and the refrigerator at an end. Change the shape and the appliances and watch it follow.
2. Press **Lay Out**. **Expect:** base units, wall units, worktop and appliances stand along the walls in the plan and in 3D, none before
   the door and no wall unit before the window. Lay out again: the old units are replaced. Undo takes each back in one step.
3. Press **Plan and Elevations**. **Expect:** a sheet with the plan, the elevations and the list of units.

### 5.110 Sheets in two languages

1. Click **Two Languages** beside publishing, choose English beside Turkish and save. **Expect:** titles, table headers and notes show both
   languages, such as "Pafta / Sheet"; what has no translation stays as it is.
2. Type an own translation for a view title. **Expect:** the sheet uses it. Choose **In its place**. **Expect:** the sheet is in one
   language again. Publish the set as PDF and look at the same texts.

### 5.111 Presentation views

1. Open a section that runs along x or y, open **View graphics** and press **Presentation view**. **Expect:** a new 3D view opens, cut open
   where the section runs and in perspective. A section that runs askew is refused with a message.
2. Do the same on an elevation. **Expect:** a 3D view that looks straight at that side, with sun and shadows.
3. Place both views on a sheet. **Expect:** they are in color, with a person in the larger rooms, a few before the building and trees beside
   and behind it. The viewport of the 3D view itself does not show them.
4. Save a photoreal picture of one of the views. **Expect:** people and trees are in it. Switch **People and trees** off in the display
   settings. **Expect:** they are gone from the sheet and the picture.

### 5.112 The measurement book

1. Open the unit price window with a few work items, choose the page **Measurements** and pick a work. **Expect:** the elements with their
   storey, count and sizes, and doors and windows taken off as negative entries; the sum times the factor is the quantity of the work.
2. Press **Save Measurement Book**. **Expect:** a spreadsheet with a sheet of all entries and a summary, with the same sums.

### 5.113 A stair of timber or steel

1. Select a stair and open **Stair Structure** on the Structure tab. Choose **Two beams under the treads**, a timber for the material and press
   **Apply**. **Expect:** beams, treads and risers in 3D; the percentages of each flight in the window.
2. Make the beams 6 cm deep. **Expect:** percentages over 100 and the note that the stair does not carry the load. Tick **No risers between the
   treads** and apply. **Expect:** the stair is open between its treads.
3. Choose **Cast slab** and apply, then press the button that places bars. **Expect:** bars in the flights and landings, and the note that the
   stair carries the load.

### 5.114 Panels of cross-laminated timber

Select a floor, open **Precast**, tick **Cross-laminated timber (CLT)**, choose `40-20-40-20-40` and press **Divide**. **Expect:** panels in
the list with the most used value first and the others in the hover text. Choose thinner lamellas and divide again. **Expect:** higher values
and a warning sign over 100 %.

### 5.115 Sky, clouds and hour in a picture

1. Open **Picture** in a 3D view, choose **Photorealistic, draft** as the rendering, set the clouds to 50 % and the hour to 18:00, and save. **Expect:**
   clouds in the sky and long, warm light. At 100 % clouds nothing throws a sharp shadow.
2. Choose a picture of the sky (`.hdr`, twice as wide as high) and save again. **Expect:** that sky behind the building and its light on it.

### 5.116 Landscape

1. Draw a region of the site and open **Landscape** on the Site tab. Tick the pavers and press the button that applies. **Expect:** the
   pattern on the region in plan and the count of whole and cut pavers. Tick the irrigation. **Expect:** sprinklers or drip lines, the
   pipe length and the zones.
2. Under the fence, set a gate 3 m wide and draw a line. **Expect:** a fence with posts that leaves the gate open and follows the terrain.
   Choose the garden wall. **Expect:** a wall in level steps.
3. Select a flat roof and make it green. **Expect:** new layers on top and the added load in the window.

### 5.117 Lightning protection

Open **Lightning** on a project with a roof. **Expect:** the height of each building, the strikes it takes and the level it needs. Press the
button that places the conductors. **Expect:** runs on the roof and down the sides, a ring in the ground, and rods. Press it again with another
level. **Expect:** the old conductors are replaced.

### 5.118 Building site

1. Open **Building Site** and place a tower crane beside the building. **Expect:** a circle in plan that shows its reach, and the part of the
   building within it. Place a second one near it. **Expect:** a warning that they can touch.
2. Draw a site fence, place an office, and press **Add to Construction Programme**. Open the programme and move the day to the end.
   **Expect:** crane, office and fence are there while work goes on and gone after the clearance.

### 5.119 Further checks of 0.2.33

Open **Measured Room**, **Floor Heating**, **Elevator Traffic**, **Vehicles**, **In a Photograph**, **Masonry Check** and **Room Acoustics**.
**Expect:** each opens a window that names what it needs when the project does not have it, and gives results when it does.

### 5.120 An apartment block by hand

1. In a new project press **Add Basement** on the Manage tab. **Expect:** a storey named "Basement" under the ground floor. Open its plan and
   draw walls, a floor and a stair.
2. Type `wall`, give one point, and type `floor`. **Expect:** the floor tool starts. Type `ZE`. **Expect:** the whole drawing, and the tool goes on.
3. Open the empty plan above. **Expect:** the walls of the basement show through. Draw the walls and press **All rooms**. **Expect:** the rooms
   are on this storey, each name in the middle of its room.
4. On the top level without walls start **Roof** and click inside the building. **Expect:** a roof on the walls of the storey below.
5. Press **+** beside Sheets. **Expect:** the new sheet opens. Drag two plans onto it.

### 5.121 Groups with floors, ceilings and stairs

Select the walls, floor, ceiling and stair of a flat and press **Group**. Place the group again beside it and on another storey.
**Expect:** all of them come along. Change the floor in one of them. **Expect:** the others follow.

### 5.122 Riser diagram

In a project with pipes through several storeys press **Riser Diagram**. **Expect:** a sheet with a line for every storey and an upright for
every riser with its sizes. Change the size of a riser and open the sheet again. **Expect:** the new size.

### 5.123 Gas

1. Place a boiler and a hob from the library, and a room around them. Open **Gas**. **Expect:** the appliances with their power and flow, and
   what is missing: vent, detector, flue.
2. Press the button that places what is missing. **Expect:** they stand in the plan and the list gets shorter. Draw gas pipes and press the
   isometric button. **Expect:** a sheet with the isometric of the pipes and their sizes.

### 5.124 Plant room

Select a room in the basement and open **Plant Room**. **Expect:** the size of the tank, the pumps and the boilers with the figures they
come from, and a small plan. Press the button that places them. **Expect:** the machines stand in the room, none in front of its door.

### 5.125 Thermal bridges

Open **Thermal Bridges** in a project with rooms and layered walls. **Expect:** the junctions with their length, loss and coldest surface, each
with a picture of the temperatures; a balcony without a break is at the top. Press the button that takes them into the energy figures.

### 5.126 Furnishing chosen rooms

Select a living room and a bedroom, open **Furnish** and press the button. **Expect:** furniture that leaves the doors free. Press for another
arrangement. **Expect:** the furniture stands in another way. Undo takes it back in one step.

### 5.127 Auditorium and stand

Open **Auditorium**, set 10 rows and look at the section. Move the point that is looked at down. **Expect:** the rows get steeper. Press **Draw
the first row** and click its two ends. **Expect:** the rows rise on the left of the line, with seats and aisles.

### 5.128 Letters and signs

1. Open **Letters and signs**, type a name, press **Place** and click beside a wall. **Expect:** solid letters on that side of the wall. Select
   them, type another text and press **Change the selected letters**. **Expect:** the text changes and its middle stays.
2. Choose an arrow and a board and place a sign. Press **Sign all rooms**. **Expect:** a sign with number and name beside each door.

### 5.129 Fireplace and pool

1. Open **Fireplace and pool**, press **Place the fireplace** and click inside a room beside a wall. **Expect:** a fireplace; in 3D its chimney
   goes through the floors and the roof and ends above the ridge.
2. Press **Draw the pool**, click the corners and press Enter. **Expect:** a basin with water. On a terrace the floor is cut around it.

### 5.130 Escape lighting

In a storey with a corridor and rooms open **Escape lighting**. **Expect:** the exits, turns and stretches without light or sign. Press **Hang
what is missing**. **Expect:** signs over the exits, lights along the corridor, and "Nothing is missing".

### 5.131 Arches, surrounds, cabinets, STEP and choices from IFC

1. Type `arcade`, choose three round arches with a roof of 3 m and press **Place in the Plan**; click two points 9 m apart. Expected:
   four columns, three arches, and a roof on the left of the line. Give it pointed arches with **Change the Selected One**.
2. Select a window and press **Put Around the Selected** with a pediment and a keystone. Expected: the surround stands out on the outside
   in 3D and shows its jambs in the plan. Move the window: the surround goes with it. One Ctrl+Z takes each step back.
3. Type `cabinets`, divide the front, place it at a wall and save the cut list. Expected: the table opens in a spreadsheet, and every panel
   has a place on a board.
4. Export the model as `.step` and as `.usda` and open both in other programs. Expected: the size, the names and the colors are right.
5. Type `ifcchoose` and pick an IFC file. Expected: its storeys and classes with their counts. Leave a storey out and import: only the others
   come.

### 5.132 Arched tops, edges, curved rows and services of 0.2.36

1. Type `arcade`, open **Arched Top of Doors and Windows**, select a window and press **Arch the Selected**. **Expect:** half a circle on top,
   with the same height. Select it in an elevation and drag its right and its upper edge. **Expect:** width and height follow.
2. In the same window set the curve radius to 6, five arches, and click two points 9 m apart. **Expect:** the columns stand on a circle.
   In **Auditorium** set a curve radius of 12 and draw a first row of 20 m. **Expect:** curved rows, seats that face the middle.
3. Open **Kitchen** and choose **Island in the middle** in a wide room. **Expect:** an island with a way around it.
4. In a project with downpipes and stacks open **Drainage**, press **Lead to the Sewer** and click outside. **Expect:** two rings of pipes with
   manholes that end beside each other.
5. Name a large room "Car park", open **Ventilation**, **Car Parks**, and press **Place fans and detectors**. **Expect:** fans at both ends.
6. Place a plant room. **Expect:** pipes between the machines, none through a machine.
7. Open the construction programme, add the holidays and press **Put on a sheet**. **Expect:** a bar chart on a sheet; tasks skip the holidays.
8. Open **Targets**. **Expect:** stalls and shelter that are needed and drawn.

### 5.133 Clash rules, door hardware, tunnels and services of 0.2.37

1. Open **Clash Rules**, make a rule of walls against columns with a clearance of 0.05 and look for clashes. **Expect:** only pairs of these
   kinds. Make an issue, give it a person, a due date and a remark in **Issues**, and export a BCF file. **Expect:** another viewer shows
   the remark and the picture.
2. Link a second project or a scan and draw a wall along it. **Expect:** the pointer snaps to its corners; a section shows the scan.
3. Open **Door Hardware** and press the button that drafts the sets. **Expect:** every door has a set and doors with a fire rating a closer.
   Put the table on a sheet.
4. In **Auditorium** choose a stand of 18 rows and 30 m with 2 exit tunnels, and draw the first row. **Expect:** two openings at aisles, stairs
   at both sides, guards around them and a covered way to the back.
5. Lay out a plant room on the ground storey. **Expect:** valves and pumps in the pipes, thicker pipes for heat, and a chimney on an outer
   wall to a meter over the roof.
6. Lay out a **Kitchen** with the duct of the hood. **Expect:** a duct over the cabinets through an outer wall, clear of the windows. Lay it
   out again. **Expect:** one duct.
7. Lead the drains outside to the sewer and put their long section on a sheet. **Expect:** ground, pipe, levels, depths and falls.
8. In **Vehicle Turning and Ramps** draw a way that backs into a bay. **Expect:** the way forward past the bay and the way back in another line.
9. Draw a fence with a sliding gate. **Expect:** a leaf beside its opening.

### 5.134 A renovation from beginning to end

1. Draw a small flat with walls and doors. Select a door and an inner wall, right-click and choose
   **Demolish** (or type `demolish`). **Expect:** both are dashed, the opening of the door is closed, and
   the walls beside the demolished wall end square.
2. Place a wider door where the old one was, and a new wall. **Expect:** both are allowed.
3. Open the **Phases and options** panel and press **Make existing, demolition and new plans**.
   **Expect:** the storey has three more plans. The existing plan shows the old door in its opening and
   nothing new. The demolition plan dashes what comes down. The new plan greys the existing work and
   shows the new work dark. Pressing again makes no more plans.
4. Make a wall schedule. **Expect:** the demolished wall is not counted. Add the column **Status**.
   **Expect:** the demolished wall is listed as Demolished.

### 5.135 Views, sheets, materials and tools of 0.2.38

1. Open two plans, the 3D view and a section. **Expect:** four tabs over the drawing. Zoom in one, go to another and back. **Expect:** it is
   as you left it. Close one. **Expect:** its neighbor shows.
2. In the bar under the drawing choose 1:75, then **Custom** and type 30. **Expect:** 1:30 is in the list of every view, also after saving
   and opening. In 3D switch sun and shadows off and on.
3. Drag a plan onto a sheet, then onto a second sheet. **Expect:** a question; after **Duplicate and place** a copy lies on the second sheet, and one undo takes
   both back. The square before the plan is filled. Drag a schedule onto the sheet.
4. Put a PNG, a page of a PDF and a DXF onto the sheet; move, size, turn and crop them, and publish the PDF. **Expect:** the page as on screen.
5. Open the sheet in the drawing area and drag a view onto it.
6. Move a plan to a group of your own and rename the group. Duplicate the default 3D view.
7. Set the range of a plan (cut 2.4 m, bottom at the level below). **Expect:** the drawing follows; one undo brings it back. Choose the next
   storey as underlay. **Expect:** it is faint and cannot be picked.
8. Set the work plane by a sloped roof face and show it. **Expect:** a tinted grid; the pointer snaps to it.
9. Open **Materials**, take oak from the library, change its color, export it and import it into another project.
10. Choose the style **Realistic**. **Expect:** metal, glass and wood look like themselves. Press **Render**.
11. Start the wall tool. **Expect:** Properties says **New walls**; change the height there and draw. Choose the plan in the list at the top.
    **Expect:** the settings of the plan. Try each shape of the tab.
12. Press **Edit Type**, open the layers, add one, go **Back to the Type** and press **Apply**. **Expect:** all walls of the type change; one undo.

### 5.136 An element made in place

1. Press **In-Place Element**, type a name and choose **Walls**. **Expect:** the model is faded and a window offers the forms.
2. Draw an extrusion, lean it with the taper, then cut an opening with a void. **Expect:** a preview while drawing; undo takes back one form.
3. Press **Finish**. **Expect:** one wall that bounds the room; one undo removes it. Double-click it, change a height and press **Cancel**.
   **Expect:** nothing changed.
4. Make a bench from a start and turn it into a family. **Expect:** it can be placed again as a component.

### 5.137 Usage data

Needs a build with `ARCHBUILDER_USAGE_RECEIVER`; without it no question comes and the settings have no section for it.

1. Start with an empty data folder. **Expect:** a question with two empty boxes; the second one can be ticked only with the first. Close it
   with Escape and start again. **Expect:** no question, both parts off in **Settings > Usage data**.
2. Turn both on, draw a wall, close and start again on the next day. **Expect:** **Show What Was Sent** lists the day with
   `archbuilder.wall.create` and no name of your project.
3. End the program in the task manager and start it again. **Expect:** the next summary has `unclean` 1.
4. Press **Delete My Data**. **Expect:** both parts are off and nothing is listed.

## 6. The CLI

Run `archbuilder-cli` from `target/debug` (or `cargo run -p archbuilder-cli --`). Every answer is
one line of JSON. Paths given to `run`, `play` and `batch` must be absolute and inside a root:
`--read-root <dir>` and `--write-root <dir>` (repeatable); `--allow-edit` lets a command edit,
`--save` writes the package, `--create` makes an empty package at a new path.
`export-ifc`, `export-mesh`, `import-ifc` and `family` take plain paths and no roots. The examples
use `$D` for an absolute working folder. Exit codes: 0 done, 2 usage, 3 a refused command or package.

**T-6.1 Help and discovery.**

```sh
archbuilder-cli help
archbuilder-cli commands                                   # 166 commands as JSON
archbuilder-cli describe archbuilder.room.place            # parameters, exposure
archbuilder-cli validate-params archbuilder.room.place --params '{"points":[[3,2]]}'
```

**Expect:** the usage text; the list; `{"valid":true,"violations":[]}`. Other subcommands:
`play`, `batch` (a macro over one or many packages), `serve --stdio` (the automation protocol)
and `mcp` (the Model Context Protocol), both on standard input and output.

**T-6.2 Build a project headlessly.**

```sh
R="--save --allow-edit --read-root $D --write-root $D"
archbuilder-cli run $D/duplex.archb $R --create --command archbuilder.project.new --params '{}'
archbuilder-cli run $D/duplex.archb $R --command archbuilder.wall.create --params '{"start":[0,0],"end":[6,0],"height":2.8}'
# ... the other three walls: [6,0]-[6,4], [6,4]-[0,4], [0,4]-[0,0]
archbuilder-cli run $D/duplex.archb $R --command archbuilder.room.place --params '{"points":[[3,2]]}'
archbuilder-cli validate $D/duplex.archb
archbuilder-cli inspect $D/duplex.archb --read-root $D --check
```

**Expect:** each run answers `command`, `revision`, a `summary` (created, deleted, modified
identifiers) and a `value`; the room has area `22.04` and number `101`; `validate` and
`--check` answer `{"findings":[]}`. `inspect` lists `walls`, `doors`, `windows`, `floors`, `rooms`,
`stairs`, `curtain_walls`, `types`, `selection_sets`, `statistics` and the `journal`. Open the
file in the window: the same walls and room.

**T-6.3 Model reports.** Run `archbuilder.model.statistics`, `.schedule`, `.audit` and
`.performance` with `--params '{}'` and no `--save`. **Expect:** statistics by kind, storey and
type; a schedule row per element (areas, volumes, height); the audit `"clean":true`; per kind cost
in microseconds. These are headless-only reports.

**T-6.4 Groups headlessly.** After T-6.2, add storeys with `archbuilder.storey.add`
(`{"elevation":3.0,"name":"First Floor"}`; the answer names the storey identifier), create the
definition with `archbuilder.group.create` (`{"ids":[<wall ids>],"name":"Unit","origin":[0,0]}`;
**Expect:** `members: 4`), and place it with `archbuilder.group.place`
(`{"group":"Unit","origin":[10,0],"storey":"<storey identifier>"}`; the storey is an identifier,
not a name). **Expect:** `members: 4`; `inspect` shows a `group_instance` and four walls on the
First Floor; `--check` still clean.

**T-6.5 Families.** Copy a starter, for example
`crates/archbuilder-model/src/family/templates/door.txt`, to `$D/door.txt`.

```sh
archbuilder-cli family publish --out $D/door.archbfam --name test-door --version 1.0.0 --family $D/door.txt=1.0.0
archbuilder-cli family check $D/door.archbfam
archbuilder-cli run $D/duplex.archb $R --command archbuilder.family.load --params "{\"path\":\"$D/door.archbfam\"}"
```

**Expect:** publish answers the package name, version and the checksum of the family; check
answers `"ok":true,"refusals":[]` (exit 3 and a refusal list when the package is refused, for
example when a dependency named with `--available name@version` is missing); the load creates the
family records.

**T-6.6 The fixture through the CLI.** `cargo xtask fixture` (T-4.1) is thirty `run` calls; read
`xtask/src/fixture.rs` for a longer example.

## 7. IFC and mesh round trips

### 7.1 Export

**T-7.1.1** `archbuilder-cli export-ifc $D/duplex.archb $D/duplex.ifc [--timestamp 2026-01-01T00:00:00]`.
**Expect:** `"valid":true`, the number of elements, a `summary` (mapped, approximated, dropped,
failed) and `items` for every loss. The file is IFC4; the same command in the window is
Exchange > IFC > **Export IFC** (a notice gives the name, the element count and the loss count).
The command `archbuilder.file.export_ifc` takes a `schema` of `ifc4` (default), `ifc4x3` or
`ifc2x3`.

**T-7.1.2 Independent validation.** From the `arc-core` repository, run
`python3 -I tools/ifc-oracle/validate.py <folder with the .ifc files>`. **Expect:**
`"issues": 0`. Or open the file in any IFC viewer: storeys, walls with layers, doors and windows
in their walls, spaces for rooms, a grid.

### 7.2 What to look for in a viewer

Walls, doors, windows (hosted by void and fill), slabs, roofs, stairs, ramps, railings, curtain
walls, spaces with quantities, grids, groups for selection sets and group instances, project
information, property sets and `Qto` quantity sets. Every item the export approximated or dropped
must be in the loss report; nothing is exported as a proxy without being listed.

### 7.3 Import and round trip

**T-7.3.1** Export the model as IFC4 (the default schema), import it into a new package, and
check the package:

```sh
archbuilder-cli export-ifc $D/duplex.archb $D/duplex.ifc --timestamp 2026-01-01T00:00:00
archbuilder-cli import-ifc $D/copy.archb $D/duplex.ifc
archbuilder-cli inspect $D/copy.archb --check
```

**Expect:** the export answers `"valid":true`. The import answers `"schema":"IFC4"`, `native: 5`
(four walls and one space), `foreign: 0`, `lost: 0`, and its `report` lists
`ab.io.ifc.import_schema_fallback`: the file was read through the IFC4X3 tables, because a build
from git has no generated IFC4 tables. A build that has them reads the file with them and lists no
such item. Records that the IFC4X3 layout does not map are listed beside it (`io.ifc.fallback_*`);
this model has none. `inspect` shows the four walls and the room, and `--check` answers
`{"findings":[]}`. The window path is Import > **Import IFC**, one undo step. A file that is not IFC
is refused and changes nothing.

*Recorded on this build (arc-core 47ace3c, no generated IFC4 tables):* export `valid: true`, 5
elements, 20 mapped; import `schema: IFC4`, `native: 5`, `foreign: 0`, `lost: 0`, one
`ab.io.ifc.import_schema_fallback` item and no `io.ifc.fallback_*` item; `inspect --check`
`findings: []`; the oracle reports `issues: 0` for the exported file.

**T-7.3.5 IFC2X3 files.** The writer needs the generated IFC2X3 tables, so a build from git refuses the
`archbuilder.file.export_ifc` command with `schema: ifc2x3` (`io.ifc.write_schema_unavailable`) and
writes nothing. To test the reader, import an IFC2X3 file written by another tool, with
`import-ifc`. **Expect:** `"schema":"IFC2X3"`; the project's site, building and storeys are read
(`buildings` and `storeys` count them, and the storeys appear in the project browser);
`ab.io.ifc.import_schema_fallback` is listed. Each record whose layout differs from IFC4X3 is not
read: it is listed as not mapped (`io.ifc.fallback_*`, with its entity and count) and kept as a
generic record. A product whose layout matches is imported like any other: a native kind becomes
its element, any other becomes a foreign element. Nothing is read at a position that may be wrong.
Covered headlessly by `an_ifc2x3_structure_is_imported_through_the_ifc4x3_tables` in
`crates/archbuilder-io/tests/import.rs`, a file of the structure and one proxy (read as a foreign
element).

**T-7.3.2 Identity.** Exports write each element's identifier as its `GlobalId`, and an import of
an exported file maps the products back to the same identifiers; importing the same file again
does not duplicate anything (`ab.io.ifc.import_matched`). Check with a text search of the files.

**T-7.3.3 Grid identity.** Create four grid lines (two per direction: A and B along y, 1 and 2
along x), export with `ifc4x3` to `g1.ifc`, import `g1.ifc` into a new project with `import-ifc`,
export that with `ifc4x3` to `g2.ifc`. **Expect:** `grep -o "IFCGRID('[^']*'" g1.ifc g2.ifc`
prints the same `GlobalId` twice; importing `g1.ifc` into that project again leaves four grid lines.
An axis has no `GlobalId` of its own, so each line keeps its grid's `GlobalId` and its tag; a
file whose axis with the same grid and tag lies elsewhere is reported
(`ab.io.ifc.import_grid_moved`) and the document's line stays.

**T-7.3.4 Sample files.** The import test runs over a folder of `.ifc` files you name:

```sh
ARC_IFC_SAMPLES=<folder of .ifc files> ARC_IFC_OUT=<empty output folder> \
  cargo test -p archbuilder-io --test import samples_round_trip -- --nocapture
python3 -I <arc-core>/tools/ifc-oracle/validate.py <output folder>
```

Use the sample files that the IFC standard's maintainers (buildingSMART) publish, IFC4X3 files
first. **Expect:** the test passes (no exported entity fails), `round-trip.txt` in the output
folder lists, per file, products read, mapped, kept as foreign, lost, and the same after the
round trip, and the oracle reports 0 issues. Everything that is not a native kind comes back as
an Imported element (Properties: IFC class, Predefined type, Object type, Tag, Source schema, Plan
extent) written again with its class, data and mesh. Do not commit sample files.

### 7.4 Mesh export

`archbuilder-cli export-mesh $D/duplex.archb $D/duplex.obj` (or `.stl`, `.gltf`, `.glb`, `.step`, `.usda`;
`--format F`, `--unit m|cm|mm|ft|in`, `--element ID` repeated, `--merge`, `--no-materials`).
**Expect:** `bounds` of the model, a byte count, `elements: 4`, and loss items (for example
`ab-io-loss-mesh-curves`, parameters and relations not in a mesh). An OBJ writes a `.mtl` beside
it. Open in a mesh viewer and compare with the window.

## 8. Known limitations

Do not file these as defects; add a comment to the open issue if you hit one in a new way.

- **No separate family document.** The family editor edits canonical text in a panel; there is no
  separate document of definition records yet.
- **Hosted family bodies are not drawn in the viewport**, and not written to a mesh (the loss
  report counts them, `ab-io-loss-mesh-hosted-family`); their openings are cut in the walls and
  they are in IFC.
- **Curved family forms** (blend, revolve, sweep) wait for `arc-brep`.
- **Groups:** nested groups and group packages are not built; roofs, shafts and family inserts are
  refused as members; the floors of a group do not follow its walls.
- **Hosts other than walls** for doors and windows are specifications only.
- **Rafters** are not elements; only the rafter cut at the eave exists.
- **IFC4 and IFC2X3 files are read through the IFC4X3 tables** in a build without their own
  (every build from git). The import says so (`ab.io.ifc.import_schema_fallback`) and lists each
  record whose layout IFC4X3 does not declare (`io.ifc.fallback_*`); those records are not read.
  Writing IFC2X3 needs the generated tables and is refused without them.
- **IFC export is faceted:** arcs are written as chords within 2 mm, and the window or casement
  operation, the issue date, reference planes and work planes, selection-set members that are not
  exported, and a grid of one direction are in the loss report, not in the file.
- **Import approximations (each is listed):** flat roof slabs become floors; the swing side of a
  door or window is assumed; the body of a door or window is the model's own; a further building
  of a file is merged into the one building; aggregates are flattened; a door or window that does
  not fit its wall is kept as an Imported element.
- **A grid line renamed after an import** no longer matches its axis tag on a re-import; it is
  imported as a new line.
- **One building per project** for the tools; fixture A (two buildings, eight storeys) is not
  built.
- **The acceptance `build` scenario is flaky** (T-4.2).
- **Sheets and PDF:** a view goes on one sheet only (a second one gets a copy) and is clipped by its own crop, there is one PDF for all sheets or one sheet, no title block
  types. Annotations are dimensions of walls and points, text notes and door and
  window tags: angular, radial and spot dimensions and rich text are not built.
- Not built: space program comparison, writing DWG.

## 9. Recording results and filing issues

Record one row per test, in this table (copy it into the issue):

| Test | Date | Commit | System | Result | What I saw | Issue |
|---|---|---|---|---|---|---|
| T-5.5.1 | | | Windows 11 | PASS / FAIL / BLOCKED | one sentence | #n |

- **Result.** PASS means every Expect and Check held. FAIL means one did not. BLOCKED means the
  step could not be run (name why).
- **Commit.** The output of `git rev-parse --short HEAD` of the build that ran.
- **Filing.** One issue per defect, after a search for a duplicate. Give: the test number, the
  numbered step that failed, what you expected and what happened, the project (attach the `.archb`)
  and the newest file in `logs/` (section 2). A crash, a lost change or a wrong undo has the
  highest priority. Link the results issue
  ([#50](https://github.com/ACKaraca/archbuilder/issues/50)) and the area of the failing feature.
- **Never** attach a file that holds a client's data, or another product's sample files.
