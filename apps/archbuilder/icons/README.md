# ArchBuilder icons

Vector icons for the command tabs, project browser and panels of the ArchBuilder application.

- Origin: every icon in this folder is drawn for this project, from scratch, as original work, from
  the object itself and from drafting convention. No icon library, third-party set or other
  product's artwork was copied, traced or used as a model.
- License: the repository license (Apache License 2.0, see `LICENSE` at the repository root).
- Format: one SVG per icon, 24 x 24 view box, single color (`#000`, recolored by theme tokens when
  drawn), 1.5 stroke with round caps and joins, geometry at least 2 units inside the box. Plain
  `path`, `rect` and `circle` elements only, no transforms, identifiers or metadata. The file name
  is the icon name that `arc_ui::icons::IconAtlas` is given.
- Pixel grid: straight strokes lie on 0.75 + 1.5 n (0.75, 2.25, 3.75 ...), so they fall on whole
  pixels at 16 and 32 pixels.
- Two tones: the subject is drawn at full strength, its context (the wall a door stands in, hatches,
  axes, the element before the change) at `opacity=".5"`, faces and areas as
  lighter fills (`opacity` .2 to .75). Small solid details are filled where a stroke would clog.
- Corners: building elements are sharp, documents, panels and other interface objects have a
  radius of 1.5.
- Families: related commands share the base shape and carry a modifier in the lower right corner:
  plus (create), minus (delete), pencil (edit, sketch), check (verify, issue), arrow right (export),
  arrow left (import), arrow down (load, place).
- Each file stays under the 16 KiB limit of the atlas.
