# Getting started

This guide draws a small two-storey house from an empty project in the ArchBuilder window and
publishes its drawings as a PDF and a DXF. Every button, tab and typed word below is the one the
window has today; labels are the English ones (`locales/en-US`). Lengths are in meters in a new
project.

The house is a 9 m by 6 m box with a door and two windows on the ground floor, the same box on the
first floor, a roof, one section, a door schedule and one sheet.

## 1. Build and start

The toolchain is pinned by `rust-toolchain.toml`; `rustup` installs it on the first build. The first
build fetches the `arc-core` foundation and takes several minutes. There are no release builds yet,
so ArchBuilder is run from source. The window needs a display and a GPU (or a software Vulkan
driver).

```sh
cargo run -p archbuilder --release
```

The start screen lists New, Open, Design a Building and the recent projects. Choose **New** (or
`Ctrl+N`). A new, untitled project opens with a site, one building and three storeys: Ground Floor (0 m),
Floor 1 (3 m) and Floor 2 (6 m). This guide uses the first two and leaves Floor 2 empty. Skip the
start screen with a project file by giving its path: `cargo run -p archbuilder --release -- house.archb`.

## 2. The window

- **Command tabs** across the top: Architecture, Modify, View, Annotate, Manage and Exchange. A
  Selection tab appears while something is selected.
- **Project browser** (top left): the Views (3D and one plan per storey), the Sheets with a
  **New sheet** button, the Schedules, and below them the tree of the project (site, building,
  storeys and what they hold).
- **Properties** (bottom left): the fields of what is selected.
- **Viewport** (middle): the plan or the 3D view; its header names it, for example
  `Plan: Ground Floor (1:100, medium detail)`.
- **Command line, Warnings and Schedules** (tabs at the bottom). Every tool asks its questions in the
  Command line. A button does what typing its command does.

Answer a prompt by clicking in the viewport or by typing: `x,y` for a point, a number for a length,
`Enter` to finish, `Escape` to cancel. Any command can be typed by its identifier, and some by a
two-letter word (`WA` wall, `DR` door, `WN` window, `FL` floor, `RF` roof, `RM` room). `Ctrl+Z` and
`Ctrl+Y` undo and redo.

## 3. Open the plan

In the Project browser click **Ground Floor** under Views. The viewport shows the plan with a grid.
The same plan opens with View tab, Navigate group, **Plan**; **3D** goes back to the 3D view.

Tools put new elements on the storey of the plan that is open, and the status line shows it
(`Storey: Ground Floor`). With the 3D view open they use the storey you have selected in the
project tree, else the lowest storey. The prompt names the storey (`Wall on Ground Floor: ...`):
read it before drawing.

## 4. Walls

Architecture tab, Build group, **Wall** (or type `WA`). The prompt reads `Wall on Ground Floor:
specify the start point (thickness 0.2 m, height 3 m, line center)`.

By clicks: click the corners; `Enter` ends the chain.

By typed lengths: type `0,0` and `Enter`. Move the pointer in the direction of the next wall
and type its length, for example `9` and `Enter`: the wall runs that far toward the pointer. Do it
for `6` (pointer up), `9` (pointer left), then type `close` and `Enter`: the last wall returns to the
start and the chain ends (`Done: Wall`). Typed points work as well: `0,0`, `9,0`, `9,6`, `0,6`,
`close`. A relative point is `@dx,dy` and a polar one `@length<angle`. The buttons under the prompt
(Thickness, Height, Location line, Flip, Arc) ask for a value first.

## 5. Doors and windows

Architecture tab, Build group, **Door**; then click a wall near the place where the door goes. The
door is placed where you click and the tool stays on, so the next click or typed distance places
another one. Type a distance along the wall instead of clicking to place by
measure; a door that overlaps another is refused in red. `Escape` ends the tool. **Window** works
the same way. Typed: `DR`, `WN`. The prompt shows the size (`0.9 m x 2.1 m` for a door, `1.2 m x
1.5 m` for a window); the Width and Height buttons change it.

For the house: one door and one window on the south wall (the wall along `0,0` to `9,0`) and one
window on the north wall.

## 6. Floor and roof

Architecture tab, Floors and roofs group, **Floor**: click inside the closed loop of walls. The
command makes a floor from the inner faces of the walls and the Command line answers `Done: Floor`.
Typed: `FL`.

**Roof**: click inside a closed loop of walls (the prompt offers slope 15 degrees and overhang 0.5 m;
the Slope and Overhang buttons change them) and the roof is placed on the storey of the walls
(`Done: Roof`). Typed: `RF`.

## 7. Rooms

Type `RM` (or use the **Room** button in the Rooms group of the Architecture tab; in a narrow window
scroll the tab with the scroll bar under it) and click inside the walls. The room is named `Room`,
numbered 101 and its area is shown in the plan (for the house, 51.04 m²). `Escape` ends the tool.

## 8. The first floor

In the Project browser click **Floor 1** under Views to open its plan. Choose the Architecture
tab, click **Wall** and check that the prompt says `Wall on Floor 1`. Draw the same four walls and
add a roof as in sections 4 and 6. The ground floor shows in grey under them.

## 9. Dimension, tag and note

Annotations belong to the plan that is open: click **Ground Floor** in Views first.

- **Dimension** (Annotate tab, Dimension group): click two points, then where the dimension line goes.
- **Wall Dimension**: click a wall; one chain runs through its doors, windows and crossing walls and
  shows the lengths between them.
- **Tag** (Text and tags group): click a door or window; the tag shows its mark and type (`Door 1`,
  `Single 900 × 2100`). **Tag All** tags every door and window that has none.
- **Text Note**: click where the text starts, then type the text and press `Enter`.

Typed: `archbuilder.annotation.wall_dimension`, `archbuilder.annotation.tag`,
`archbuilder.annotation.text`.

## 10. A section

View tab, Views group, **Section**: click or type the start of the cut line (`-1,3`), then its end
(`10,3`); the section looks to the left of the line. A marker appears in the plan and **Section 1**
joins the Views in the Project browser; click it to open it.

## 11. A door schedule

Open the **Schedules** tab at the bottom and press **Door Schedule**. The table lists each door with
its Mark, Type, Width and Height in a window you can move and resize (the **Table** button of the tab shows it again after it was closed), and the schedule joins the Project browser under Schedules. The
same tab has Window Schedule, Room Schedule and Wall Schedule. Typed:
`archbuilder.schedule.create`.

## 12. A sheet

1. In the Project browser press **New sheet**. The sheet `A-101` appears under Sheets.
2. Right-click a view (for example **Ground Floor**), choose **Place on sheet** and then `A-101`.
   The view is placed at its own scale (`1:100`). A view can be on one sheet only; repeat for the
   other plans and, on a second sheet, for the section.
3. Right-click the sheet, choose **Place schedule** and then **Door Schedule**. The same menu has
   **Add north arrow** and **Add scale bar**.
4. Double-click the sheet, or choose **Show sheet**, to open the sheet window. It shows the paper as
   the PDF will print it: the placed plan with its detail number and title, the schedule at the top
   left and the title block at the bottom right.
5. Drag a view or the schedule in the sheet window: an outline follows the pointer and the part moves
   when you let go. `Ctrl+Z` undoes the move.

## 13. Publish a PDF and a DXF

Right-click the sheet and choose **Publish this sheet as PDF…** or **Publish this sheet as DXF…**
(File menu, Export submenu, **DXF…** publishes the open plan view). Each opens a file dialog. Where no dialog opens,
or to publish without one, type the command with a `path=`:

```text
archbuilder.file.publish_pdf path=house.pdf
archbuilder.file.publish_dxf path=house.dxf
```

A relative path is taken in the folder of the saved project (else the documents folder); the command
answers `Published <path>.` The typed PDF holds every sheet, one page and one bookmark per sheet, at
true scale. The typed DXF holds the plan view that is open, in model space in meters, with layers
by element category; the sheet entry of the context menu writes one sheet in paper space in
millimeters.

## 14. Save and reopen

`Ctrl+S` (or **Save** in the quick access bar) saves; the first save asks for a name. Typed:
`app.file.save_as path=house.archb`. Reopen with **Open** (`Ctrl+O`) or by starting the program with
the file: `cargo run -p archbuilder --release -- house.archb`.

## Without the window

`archbuilder-cli` runs the same commands in a terminal (`cargo run -p archbuilder-cli -- help`), and
`archbuilder-cli publish-pdf <file.archb> <out.pdf>` and `publish-dxf` publish a saved project.
`cargo xtask acceptance mvp` builds a house like this one from an empty project through the commands
alone, publishes its PDF and checks the result; the project and the PDF are left in
`target/fixtures/`.

## Where to go next

- [The manual test guide](../engineering/manual-test-guide.md): every feature area in the window, the
  CLI and the IFC round trips, with known limitations.
- [Implementation status](../status.md): what is built and what is not.
- [Views and documentation](../architecture/views-and-documentation.md): how plans, sections,
  schedules and sheets are derived from the model.
- [Capability index](../product/capabilities/README.md) and [roadmap](../roadmap.md).
