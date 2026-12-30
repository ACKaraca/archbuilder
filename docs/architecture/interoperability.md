# Interoperability

This document lists every exchange format by direction and fidelity, the mapping principles, how
exports are validated, how losses are reported, and which formats are deliberately unsupported.
Fidelity levels follow the suite policy: **view** (geometry and appearance), **data** (semantics,
properties, relationships) and **edit** (native, parametric editing after import).

## Formats

| Format | Direction | Fidelity | Notes | Capabilities |
|---|---|---|---|---|
| `.archb` (Arc document package) | Read, write | Edit | Native; every older version opens; newer minor read-only | AB-IO-001, AB-IO-002 |
| `.archbfam` (family package) | Read, write | Edit | Family libraries; see [families.md](families.md) | AB-FAM-031 |
| IFC 4.3 | Write | Data | Reference and design transfer exports | AB-IO-003, AB-IO-005 |
| IFC 4.3, IFC 4, IFC 2x3 | Read | Edit for supported entities, data for the rest | Conversion to native elements or reference links | AB-IO-007, AB-LINK-004 |
| IFC 4, IFC 2x3 | Write | Data | For older consumers, with reported losses | AB-IO-004 |
| IDS | Read, write | Data | Validation specifications; the rules the project keeps are written as one specification each | AB-IO-009 |
| BCF 3.0 (file and API) | Read, write | Data | Issues with viewpoints | AB-LINK-013 |
| COBie (spreadsheet) | Write | Data | Handover | AB-IO-010 |
| DWG, DXF | Read | Edit (drafting) | Drafting views and links | AB-IO-011, AB-LINK-005 |
| DWG, DXF | Write | View (sheets, views); view (3D) | Layer mapping tables | AB-SHEET-012, AB-IO-012 |
| PDF | Write | View | Vector sheets at true scale | AB-SHEET-011 |
| PDF, PNG, JPEG | Read | View | Underlays | AB-LINK-007 |
| PNG, JPEG, TIFF | Write | View | Image export | AB-SHEET-013 |
| glTF, OBJ, STL, OpenUSD (`.usda`), STEP (planar faces) | Write | View | Meshes with materials and element node names (`archbuilder.file.export_mesh`) | AB-IO-013 |
| glTF, OBJ | Read | View | Context links and generic elements | AB-LINK-008 |
| OpenUSD | Write | View with element metadata | Aligned with the Arc Scene contract | AB-IO-014 |
| Arc Scene | Write (stream) | View | To RenderBuilder | AB-VIS-009 |
| STEP | Read, write | Edit for family geometry (exact solids); view for elements | Through `arc-brep` | AB-IO-015 |
| LAS, LAZ, E57 | Read | View | Point clouds | AB-LINK-006 |
| LAS, LAZ, E57 | Write | View | Cropped and thinned point clouds | AB-IO-026 |
| LandXML | Read | Data | Terrain surfaces | AB-SITE-001, AB-SITE-013 |
| LandXML, GeoJSON, CSV (points) | Write | Data | Terrain, property lines, site components, survey points | AB-IO-027 |
| CSV (points) | Read | Data | Terrain points | AB-SITE-001 |
| GIS vector and raster (via `arc-io-geo`) | Read | View | Underlays and context | AB-SITE-011, AB-SITE-012 |
| gbXML | Write | Data | Energy model | AB-IO-016 |
| CSV, XLSX | Read, write | Data | Schedules by stable ID | AB-SCHED-016 |
| Parameter library, keynote table, classification table | Read | Data | Open text formats | AB-PARAM-004, AB-ANNO-011, AB-PARAM-016 |
| Arc exchange package | Read, write | Data; edit where the connector declares it | Open container used by connectors in other applications | AB-IO-020, AB-CONNECT-001, AB-CONNECT-002 |
| 3DM and other formats with a permissively licensed open reader or a published specification | Read | View or data, per format | Native readers behind `arc-io-*` crates | AB-CONNECT-019 |
| Formats converted by a user-licensed library | Read, write | Per library | Separate process, never distributed with Arc | AB-CONNECT-018 |

Structural analysis exchange and steel fabrication formats are listed in the capability files [23-analytical-model.md](../product/capabilities/23-analytical-model.md) and
[22-steel-detailing.md](../product/capabilities/22-steel-detailing.md) and follow the same principles.

## Exchange with other applications

Native project and family files that have no published specification are exchanged by connectors:
add-ins that run inside the user's own licensed copy of the other application, use only its official
public API, and read or write the Arc exchange package (suite
[ADR-0017](https://github.com/ACKaraca/arc-suite/blob/main/docs/adr/0017-exchange-connectors-and-licensed-bridges.md)).
The package is specified in
[`interchange.md`](https://github.com/ACKaraca/arc-core/blob/main/docs/architecture/interchange.md)
in `arc-core`. The mapping principles below apply unchanged, with these additions.

1. **Exchange identifiers.** Each exchanged element carries an exchange identifier that does not
   depend on the other application's session, worksharing or file-copy identifiers; it is recorded
   in the identity map next to the GlobalId (AB-CONNECT-010, [ADR 0007](../adr/0007-exchange-identifiers.md)).
2. **Change detection.** A re-import compares per-entry content hashes with the last exchanged state
   and applies added, removed and modified entries after review; entries edited on both sides keep
   both states (AB-CONNECT-012, AB-CONNECT-013).
3. **Fidelity is declared.** A connector states the level (view, data, edit) per element kind and
   direction before an exchange runs (AB-CONNECT-015). Parameters and content that only one side
   understands are preserved as foreign data and written back.
4. **Mapping tables.** Categories, families, types, parameters, materials and levels are mapped by
   editable tables stored in the document (AB-CONNECT-014).
5. **Licensed bridges and open readers.** A conversion library licensed to the user runs as a
   separate process and is never required for a core workflow; formats with an open reader are read
   natively.
6. **Still excluded.** Reverse engineering undocumented formats or binaries and running the compiled
   or protected scripts of other applications are not provided, for legal reasons.

## Mapping principles

1. **The product owns the mapping.** `arc-io-*` crates produce neutral models of each format;
   `archbuilder-io` maps between them and the domain model. Mapping tables are data, editable by
   users and versioned with the document (AB-IO-006).
2. **IFC is the exchange vocabulary of the model.** Every category, system family and element kind
   has a default IFC entity and predefined type. Spatial structure maps to project, site, building
   and storey; walls, slabs, roofs, coverings, stairs, ramps, railings, doors, windows, columns,
   beams, furnishings and transport elements map to their native entities with type objects and
   type relations; layered types map to material layer sets with usage; openings map to opening
   elements with void and fill relations; rooms map to spaces; zones and groups to their IFC
   counterparts; quantities to element quantity sets computed by the same quantity rules as
   schedules.
3. **No silent proxies.** An element without a specific mapping is reported in the loss report. A
   generic proxy entity is used only when the user's mapping says so or when the element is a
   generic element by category, and every such use is listed.
4. **Stable identity.** GlobalIds derive from element identifiers and are recorded in the identity
   map; a re-export produces the same GlobalIds, and re-import updates elements in place (AB-IO-008).
5. **Preserve and report on import.** Imports keep the original file as a document asset, convert
   what has a native counterpart, keep everything else as preserved foreign data attached to the
   element or document, and produce a loss report. Converted elements record source identifiers.
6. **Geometry is honest.** Swept and extruded geometry is exported parametrically where the schema
   allows in design transfer exports; otherwise as exact boundary or tessellated geometry with the
   tessellation tolerance recorded. Curves are never silently straightened beyond the stated
   tolerance.
7. **One revision per export.** Exports run against a frozen revision on a worker.
8. **Coordinates are explicit.** Every export names its coordinate basis (internal, project or
   survey and map); IFC exports write map conversion and projected CRS from the coordinate record.

### IFC4 export as implemented

| Model kind | IFC4 | Notes |
|---|---|---|
| Stair | `IfcStair` aggregating `IfcStairFlight`, `IfcSlab` `LANDING`, `IfcRailing` | Predefined type from the shape; `Qto_StairFlightBaseQuantities` |
| Ramp | `IfcRamp` aggregating `IfcRampFlight`, `IfcSlab` `LANDING`, `IfcRailing` | `Qto_RampFlightBaseQuantities` |
| Railing | `IfcRailing` (`GUARDRAIL` on a stair or ramp, else `BALUSTRADE`) | `Qto_RailingBaseQuantities` |
| Curtain wall | `IfcCurtainWall` aggregating `IfcPlate` (`CURTAIN_PANEL`) and `IfcMember` (`MULLION`), types `IfcCurtainWallType`, `IfcPlateType`, `IfcMemberType` | `Pset_CurtainWallCommon`, `Pset_PlateCommon`, `Pset_MemberCommon`, `Qto_CurtainWallQuantities`, `Qto_PlateBaseQuantities`, `Qto_MemberBaseQuantities`; door and window panels fill openings in the wall (reported as approximated) |
| Arc, slanted, tapered, profiled and banded wall | `IfcWall` like any wall: the body is the faceted B-rep of the layers (an arc within 2 mm of the chord, a slant or taper as the planar sides, a profile with its openings, the bands united with their layer); doors and windows of an arc wall fill an `IfcOpeningElement` on the tangent frame, deepened by the arc's sagitta and by the bands' projection so the void clears them; a stacked wall is an `IfcWall` whose body shows each segment's layers at its heights, typed by an `IfcWallType` with the variable segment's layers, and lists its segments in `ArchBuilder_StackedWall`; a curved curtain wall is an `IfcCurtainWall` whose flat panels are `IfcPlate` and whose bars along the arc are `IfcMember` pieces, each flat within 10 mm | `Qto_WallBaseQuantities` from the same derivation (the length of an arc wall is along the arc); verified for volume against the tessellation by an independent reader |
| Painted region of a wall's side | `IfcCovering` `CLADDING`, one for each region with a material of which something shows, named after the material; `IfcRelCoversBldgElements` from the wall, `IfcRelAssociatesMaterial` to the `IfcMaterial` of that name; contained in the wall's storey | The `GlobalId` is the encoding of the region's identifier. The body is what shows of the region, 2 mm proud of the face (one solid for each facet of an arc wall, in one representation). `Qto_CoveringBaseQuantities.NetArea` is the area the takeoff counts. The wall is written as without regions: the area of its own finish on that side is not reduced (reported, `ab.io.ifc.face_region_finish_not_reduced`). A region without a material or of which nothing shows is not written; a region of another element, of a wall that is left out, written as a curtain wall or leaning, and of the top or an end of a wall is reported (`ab.io.ifc.face_region_not_written`). The covering has the phase status of its wall (`Status`). A covering whose record or whose wall's is not found when the relations are added is reported (`ab.io.ifc.covering_not_related`). The two relations are added to the file after the writer, which has neither |
| Grid | one `IfcGrid` per building with U and V `IfcGridAxis` | Labels are the axis tags. When every line an import made came from one grid, that grid's `GlobalId` is written again; else it derives from the building |
| Reference plane, work plane, selection set | not exported | Reported (`IFCANNOTATION`, `IFCGROUP`) |

Standard property sets are written only with the value types the writer supports; a property whose
definition asks for a count, positive length, plane angle or identifier is left out.

### Underlays as implemented

`archbuilder.underlay.add` (Exchange tab, Underlay group) reads a DXF, DWG, PNG, JPEG or PDF file and lays it
under the plans of one storey or of all. A drawing is mapped to drafting objects in a document of its own, and the
polylines these draw, within 2 mm of their curves, are stored in one record with the layer names and
the content hash of the file; of a picture the record keeps the file itself, at most 100 million pixels. The project keeps no reference that must resolve: it opens without the
file, and `archbuilder.underlay.reload` reads the file again when asked, keeping the placement and the
hidden layers.

| Aspect | Rule |
|---|---|
| Unit | The unit the file states, else the one given, else a guess from the size of the drawing that the result marks (`unit_guessed`) |
| Origin | The origin of the file; a drawing more than 1 km away from it is brought to the origin of the project |
| Color | The colors of the file, faded toward the background |
| Fills | Outlines without holes are filled; a fill with holes is drawn as its outlines |
| Texts | Drawn with the built-in stroke font and kept with the drawing, so they can be read |
| Left out | Images; the result counts them (`dropped`) |
| Placement | Position, rotation and scale; `archbuilder.underlay.align` takes two points of the underlay and where they go, or two points and the true length between them |
| Picture | Drawn at 60 % under the lines and over the fills of floors and rooms, cut to the crop of the view, 20 m wide until it is aligned or a width is given; a click on it selects what is drawn over it, its edge selects the picture |
| PDF | One page is drawn as a picture at 200 pixels per inch, at most 8000 pixels a side, and taken to be at 1:100 until it is aligned or a width is given; `reload` chooses another page |
| Pictures in a view | A picture that is mostly white is a drawing on paper: its paper is transparent and black is a middle gray, so the lines of the model stay readable in a dark and a light theme. Other pictures keep their colors |
| Sheets | A published PDF or SVG shows underlays; a DXF file leaves pictures out and its loss report counts them (`ab.io.dxf.picture`) |
| Export | An underlay is not written to IFC or a mesh; the IFC loss report lists it |

`archbuilder.underlay.trace` reads the lines a picture or page shows into an underlay of lines of its own at the
same place, which the next section makes a model from:

| Aspect | Rule |
|---|---|
| Page drawn by a program | Its own lines, fills and texts from the file it was laid from; the layers of the file, else one layer a pen (`0.35 mm #000000`) or fill; white fills are left out; lines are cut at sharp corners |
| Picture, scanned page, or no file | Its pixels (`trace.rs`): ink is what is darker than two thirds of the paper around it; parts at least 6 cm and 5 pixels thick are outlined on the layer `walls`, the rest becomes lines along its middle on `lines`, arcs true arcs; pieces under 45 cm are letters and left out |
| Straightening | Lines nearly square to the main direction are brought to one line each; a page that is not quite straight keeps its turn |
| Texts | Those of a PDF page, unseen ones of a scan too; writing in pixels is not read |

**To model** (`archbuilder.view.trace`, the assistance panel) proposes elements from the lines of a DXF
or DWG underlay on one storey. `archbuilder-model/src/recognize.rs` reads the lines and texts and
changes nothing: walls are pairs of parallel lines whose layers are joined, doors and windows are what
interrupts them, with a door's swing taken from its arc, columns are small closed outlines, and names
of rooms come from texts. `archbuilder-assist/src/agent/traced.rs` turns the result into the same
commands a person runs, in a proposal that names every guess, refused element and unused layer.

| Aspect | Rule |
|---|---|
| Layers | A name tells walls, doors, windows, columns, room names or lines to leave out, in English and Turkish; a choice in the window goes before the name; without a wall layer the one whose lines make the longest walls is taken and named in the answer |
| Wall | Faces 6.5 to 62 cm apart; collinear pieces with a gap up to 3.2 m that a jamb closes are one wall with a passage |
| Unsure | Windows without a layer and passages are counted in the answer |
| Heights | Not in a plan: the usual ones of the storey |

Scans are read as a stream by `cloud` in `archbuilder-io`; packed LAS by `laz` (Apache-2.0) and E57 by `e57` (MIT), both only there.
A file that makes one of them panic is refused as unreadable.

PDF pages are drawn by `hayro` (Rust, no `unsafe`, Apache-2.0 or MIT), called only in
`archbuilder-io/src/pdf_page.rs`, which also reads the lines and texts of a page. The technology baseline of `arc-core` names PDFium, which runs in
`arc-worker` and is not built yet; when it is, that file is the one to change.

### DXF publishing as implemented

`archbuilder.file.publish_dxf` (File > Export > DXF…, the sheet list's context menu,
`archbuilder-cli publish-dxf <file.archb> <out.dxf> (--sheet NUMBER | --view NAME)`) writes one DXF
file (version 2018, written by `arc-io-dxf`) from one frozen revision and records a publication like the PDF
does. The drawing is the one the PDF draws: the same sheet layout, view drawings and annotations,
so the two never disagree.

| Target | Space and unit | Content |
|---|---|---|
| A sheet (`sheet`) | Paper space, millimeters (`$INSUNITS` 4), true scale: a 10 m wall of a 1:100 viewport is 100 mm | Border, title block, viewport titles and the view drawings with their annotations, bound into the sheet as entities |
| Several sheets (`set`: the name of a sheet set, or an empty text for every sheet) | Paper space, millimeters, a layout for each sheet named after its number and name | As one sheet |
| A plan view (`view`, or the plan view the window shows when neither is given) | Model space, meters (`$INSUNITS` 6), 1:1: a 10 m wall is 10 000 mm | The view drawing with its annotations |

Entities are on the layer of the element category that produced them, with the line weight of the
sheet (nearest weight the format allows) and color by layer; a line or fill with a hue of its own, such as
the color of a system, keeps it as its own color. `archbuilder.cad_layers.set` puts a part on a layer of another
name and color for the whole project (text field `project.cad_layers`, only what differs). The usual layers:

| Part | Layer | Part | Layer |
|---|---|---|---|
| `wall` | `A-WALL` | `framing` (beams, trusses) | `S-BEAM` |
| `floor` | `A-FLOOR` | `connection` | `S-CONN` |
| `roof` | `A-ROOF` | `foundation` | `S-FNDN` |
| `ceiling` | `A-CLNG` | `rebar` | `S-RBAR` |
| `door` | `A-DOOR` | `duct` | `M-DUCT` |
| `window` | `A-WINDOW` | `pipe` | `P-PIPE` |
| `stair` | `A-STAIR` | `electrical` (trays, conduits, circuits) | `E-ELEC` |
| `ramp` | `A-RAMP` | `site` (terrain, pads, property lines) | `C-SITE` |
| `railing` | `A-RAIL` | `grid` | `A-GRID` |
| `opening` | `A-OPEN` | `annotation` (dimensions, notes, tags) | `A-ANNO` |
| `room` | `A-ROOM` | `sheet` (border, title block, viewport titles) | `A-TITLE` |
| `component` | `A-COMP` | `other` | `A-OTHER` |
| `column` | `S-COLS` | | |

Pictures (the logo of a title block, a picture under a plan, the colors of a 3D view) are `IMAGE` entities that
name PNG files written beside the drawing as `<file>-1.png` and so on; the drawing has to travel with them.

Only the layers in use are written, with layer `0`. Lines, arcs, circles and polylines are `LINE`,
`ARC`, `CIRCLE` and `LWPOLYLINE`; a filled region is a solid `HATCH` in its tone; a dashed line is
written as separate solid pieces. Texts are `TEXT` entities (`MTEXT` for several lines) in the style
`Noto Sans`, the bundled font, with their alignment and rotation; the characters are stored as
written, so Turkish text survives. The dimensions of plan annotations are the lines and texts the
view draws for them, not `DIMENSION` entities.

The loss report is the writer's own items plus one item per kind of loss: curves flattened (ellipses,
splines, arcs in fill outlines), rays and infinite lines dropped, dashed lines split, lines in a
tone other than black written in the layer color, texts written as entities whose layout is the
reader's, viewports bound into the sheet, viewports left out because their view draws nothing, and
the model data of the elements (properties, types, parameters, identifiers) that a drawing does not
carry (`ab.io.dxf.*`).

### IFC import as implemented

`archbuilder.file.import_ifc` (File > Import > IFC, the Exchange tab, `archbuilder-cli import-ifc`)
reads IFC2X3, IFC4 and IFC4X3 files and maps them in one transaction, so one undo step takes the whole
import back. It reads a file through the schema tables of its own schema when the build has them.
A build without the generated IFC2X3 and IFC4 tables (every build from git) reads those files
through the IFC4X3 tables, which stand in for them: a record is read only where its layout is the
one IFC4X3 declares, the import reports the fallback (`ab.io.ifc.import_schema_fallback`) and lists
the records it could not map (the reader's `io.ifc.fallback_*` items), and the others stay generic
records, becoming foreign elements or dropped items as elsewhere. `ab.io.import_tables_missing` is
reported only for a schema with no tables in the build at all. The export's self-check adds the
conformance findings only against the tables of its own schema. Lengths are read in the project's
length unit and stored in meters.

| IFC | Model | Notes |
|---|---|---|
| `IfcProject`, `IfcSite`, `IfcBuilding`, `IfcBuildingStorey` | the document's project, site and building; a level with a storey and a plan view for each storey | An open project keeps its own values: only fields it has empty are filled (long name, description, phase, georeference). The first building of the file is the document's building; a further building is merged into it with its storeys (reported), because the export writes one. A storey's elevation is `Elevation`, else its placement. A building without storeys gets one. |
| `IfcMapConversion` and `IfcProjectedCRS` (or the `ePSet_` pair of IFC2X3) | project location: reference system, eastings, northings, height, true north, scale | Only when the project has no reference system yet. |
| `IfcWall`, `IfcWallStandardCase` | wall | A vertical prism whose footprint is a strip: two parallel long sides with an end across each. The baseline runs between the middles of the ends and the thickness is the distance between the sides. A square end is not joined, a slanted end is a miter that the model's joins make again. The layers of `IfcMaterialLayerSetUsage` give a wall type (the first layer is the exterior face; the usage's direction and sense decide which side of the baseline that is); layers that do not add up to the body give a one-layer type, reported. Any other body is a foreign element. |
| `IfcDoor`, `IfcWindow` | door, window | Hosted by the wall that the file's `IfcRelFillsElement` and `IfcRelVoidsElement` name, never by position. Distance, width, height and sill come from the body, else from `OverallWidth` and `OverallHeight`; the operation from the type's operation or partitioning. The body is the model's own frame and leaf, and the swing side is not read (both reported). A door or window whose wall was not mapped, or that the model refuses in its wall (an overlap, a reach past the wall's ends or top), is a foreign element under its own identifier (reported). |
| `IfcSlab` | floor | A horizontal prism with holes. A flat roof slab also becomes a floor (reported): a roof of the model has sloped edges. Layers run top first. |
| `IfcCovering` `CEILING` | ceiling | A horizontal prism. |
| `IfcCovering` of another predefined type | foreign element | Kept as it is, with its mesh: a cladding is not made a region of a wall's side. A file of our own that is restored from its records has its painted regions as regions again, and the coverings written for them are not read. |
| `IfcSpace` | room | At the centroid of its footprint, with the number and the long name. |
| `IfcGrid` | grid lines of the building | One line per axis. An axis is not an `IfcRoot` and has no `GlobalId`, so each line keeps its grid's `GlobalId` and its tag in the source map, and a re-import matches an axis by that pair, not by label. A matched line stays as the document has it; one that lies elsewhere is reported. |
| `IfcGroup`, `IfcZone`, `IfcSystem` | selection set | Members that became elements of the model. |
| `IfcOpeningElement` | carried by the door or window that fills it | An opening without a filling is not carried (reported). |
| every other `IfcElement` (columns, beams, stairs, ramps, railings, roofs, furniture, equipment, proxies, ...) | foreign element | The class in the schema's spelling, the predefined type, object type, tag and description, and the mesh of the foundation's geometry evaluation (openings subtracted) in project coordinates. |
| any other product (annotations, ports, spatial zones) | not carried | Listed in the loss report as dropped. |

Everything an element has beyond its model fields (property sets with the type's merged in, quantity
sets, classification references, the material, the type's class and name, the groups) is kept as a
foreign data row of the element (`ifc_element`), and the original file and the loss report are
document-level foreign rows (`ifc_source_file`, `ifc_import_report`; a file over 64 MiB is not
kept). Property values keep their types; lengths, areas and volumes are in meters.

**Identity.** The identifier of an element made from a product is the 128 bits its `GlobalId`
encodes, so the export writes the same `GlobalId` again (IFC `GlobalId`s are the encoding of the
element identifier, see the domain model); a `GlobalId` that is malformed, repeated in the file or
taken by another object gets a new identifier. The source map of the document (`arc_doc::source_map`,
format `ifc`) binds each `GlobalId` to its object (ADR 0007). A product whose `GlobalId` the document
already holds, as an identifier or in the source map, is matched and not made again. A copy or paste
of an imported element is a new element with its own identifier, so it is written with its own `GlobalId`.

**Export of imported content.** Foreign elements are written as their source class: the stand-in the
writer has (a member with the mesh as a faceted B-rep) is rewritten through the reader's edit API
with the source class, predefined type, object type and description; a class the output schema lacks
is written as a building element proxy and reported. Kept property sets and quantity sets are merged
into the element's own; a value the writer has no type for (list, bounded and table values) is
reported. An imported room that no loop of walls encloses is written as a space without a body. The
file is read back and checked, including the conformance rules of the schema when the build has its
tables.

## Validation

| Format | Validation in CI |
|---|---|
| IFC | Schema and rule validation by an independent IFC toolkit; IDS checks; re-import by GlobalId; object and relationship counts against fixture expectations |
| DWG, DXF | Opened by an independent reader; entity counts, layers, blocks, text and dimension values checked |
| PDF | Page sizes, embedded fonts, text extraction including Turkish characters, measured scale on a reference line |
| glTF | Validated by a glTF validator; bounds, units and node names checked |
| BCF | Round trip through an independent BCF library; viewpoints compared |
| COBie | Required sheets and columns present; values cross-checked with the model |
| Exchange package | Schema validation by an independent reader; export, re-import and change detection reproduce the identity map and report no change on an unchanged model |

Exports also self-validate before reporting success (AB-IO-019). Fixtures are synthetic documents
built by scripts, held in the suite's corpus repositories with owner, license and checksum; no vendor
sample files are used. A format profile is not declared complete until its independent validation
passes on the housing fixtures.

## Loss reporting

Every import and export returns a structured report (AB-IO-017):

| Field | Content |
|---|---|
| Source and target | Format, schema version, file checksums, document revision |
| Engine | Product and crate versions |
| Status | Success, partial, failed, cancelled |
| Preserved | Counts and lists of mapped items |
| Approximated | Items changed in representation (tessellated, flattened, simplified) with tolerance |
| Unsupported | Items not carried, with reason |
| Identity map | Native identifiers to target or source identifiers |
| Validation | Results of self-validation and, in CI, independent validation |

Status is *success* only when everything the format profile requires was preserved. Reports are
shown in the interface, written as JSON by the CLI, and stored with the document for imports.

## Deliberately unsupported

| Format or exchange | Reason | How it is exchanged instead |
|---|---|---|
| Native project and family files read by reverse engineering or by decoding unpublished binaries | Excluded for legal reasons | Connectors inside the other application, IFC 4.3, DWG for drawings, STEP or glTF for geometry |
| DGN versions without a published specification or open reader | No permissively licensed implementation | DWG or DXF, IFC |
| SKP | No published specification under a compatible license | OBJ, glTF, STEP, IFC, or a connector |
| NWC, NWD and similar proprietary coordination caches | Proprietary | IFC and BCF; federation in Arc Review |
| Proprietary fabrication databases | Proprietary | Open fabrication formats listed in the reserved fabrication and steel files |
