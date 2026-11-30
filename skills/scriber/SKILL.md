---
name: scriber
description: Draw and edit laser-cutter designs in Scriber, the 2D CAD program, through its MCP tools (scriber server). Use when the person asks to draw, change, check or prepare something for their laser cutter in Scriber, to follow their review comments on the canvas, or to set up machines and materials.
---

# Working in Scriber

Scriber is a 2D CAD program for laser cutters. A person sits in front of the Scriber window while you
edit the same document over MCP: every change you make shows up live on their screen, and they can
undo it. Work like a careful colleague at their desk: look first, change in small steps, show the result.

The server's own instructions list the tools and their arguments. This skill is about working well
with them.

## The drawing model

- **Units and coordinates**: millimetres. The origin is the top-left corner of the material, x grows
  right, y grows **down** (as in SVG). Angles are degrees, positive = **clockwise** on screen
  (0° = right, 90° = down).
- **Layers carry the laser operation**, as in xTool Studio. Every item sits on one layer, and the
  layer's op says what the laser does:
  - `cut`: cuts through along the line (red);
  - `score`: marks a thin line (blue);
  - `engrave`: burns the whole **area** inside closed paths, text and images (black); an open path on
    an engrave layer is scored;
  - `no_output`: notes, dimensions and helpers for people, never lasered (grey).
- To change what happens to an item, move it to another layer (`update_item` with `layer`, or `op`
  for the first layer with that op). To change a whole group of items at once, change the layer's op
  with `update_layer`.
- A layer can carry its own power/speed/passes; otherwise the material library's preset for its op
  is used. Two engrave layers with different settings give two engraving depths.
- **One shape, one op.** To engrave a face and cut the part out, add two items with the same shape:
  one on an engrave layer, one on a cut layer.
- **Compound paths**: a path can hold several contours; the inner ones are holes that stay empty when
  engraved. Build one with `combine_items` (or `boolean` difference), split it with `break_apart`.
- Guide lines (add_items kinds `xline`, `ray`, `centerline`, `centermark`) and dimensions help with
  placing things and are never lasered.

## A drawing session

1. **Look first.** Call `get_document`: material size, layers, the person's current selection and the
   items. On a big document it returns a summary; ask for the geometry of the ids you need.
2. **Build with `add_items`.** Prefer the simple kinds (`rect`, `circle`, `arc`, `polygon`, `line`,
   `polyline`, `text`) over hand-made paths with bulges; use `curve` for Bézier curves and
   `import_svg` with data for SVG path strings (`import_dxf` for a DXF file from a CAD program).
   Send related items in one call: it is one undo step for the person. For a very large batch, write the items to a JSON file and pass its path.
3. **Shape it with the CAD tools** (`fillet`, `offset`, `boolean`, `array_polar`, `trim`, …) rather
   than recomputing coordinates yourself.
4. **Lock the sizes the person cares about.** When they give a size ("40 mm wide", "holes 3 mm"),
   add a dimensional constraint (`add_dimensional_constraint`) so it stays true while other things
   change, and name it after its meaning (`set_parameter` can rename `d1` to `width`). Use expressions
   for relations (`d2 = d1 / 2`). Run `auto_constrain` on a shape first when it should keep its form
   (horizontal, vertical, parallel sides) as a size changes. A change that breaks a constraint is
   refused and names the conflict: read it, do not force your way around it.
5. **Look at the result often.** `export_png` without a path returns an image you can see (each layer in its colour, as on the canvas). Check after
   every meaningful step, not only at the end; coordinates in your head and pixels on the screen
   disagree more often than you expect (remember: y grows down).
6. **Measure, do not guess.** `measure` gives sizes, areas, distances and the laser path length.

### Keep replies small

Tools that change items reply compactly (id, name, layer, op, kind, bounding box, counts). Ask for
`verbose: true` or call `get_document` with ids only when you need the actual geometry. Use
`get_document` with `geometry: false` for an overview.

## Respect the person

- **Their selection is theirs.** Your edits leave it alone; items you add are not selected. Only
  `select`, `select_similar`, `quick_select` and `add_items` with `select: true` change it: use them
  when the person asked you to select something or to show them what you mean.
- Tools that take ids use the person's selection when the ids are empty. That is how "this one"
  and "these" reach you: read the selection from `get_document` and confirm what it holds before you
  change it.
- **Several documents.** The person may have several documents open in tabs. Tools work on the
  active tab unless you pass the optional `document` argument; keep working on the document you
  started on, and do not switch the person's active tab unless they ask.
- **Undo is shared.** `undo` takes back the last change, whoever made it, the person's included.
  Only undo your own step, right after you made it; if the person edited in between, fix your change
  with a new edit instead.
- `open` and `new_document` open a new tab and leave the person's active tab as it is (`activate`
  defaults to false; pass `activate: true` only when they want to see it). `save` writes their file
  and `close_document` refuses unsaved changes unless told to discard them: do these only when asked,
  and never discard changes without asking.
- Leave layers the person locked or hid as they are.

## Review comments

The person can pin comments on the canvas, on a spot or on shapes, to tell you what to change. You
can leave notes for them the same way (`add_annotation`). Comments are never lasered, exported or
undone.

To follow a review:

1. `list_annotations` with `status: open` shows what is waiting; keep the `revision` it returns.
2. Loop on `wait_for_annotations`, passing the revision from its last reply. It blocks until the
   person adds, replies to, resolves or reopens a comment (or times out with `timed_out: true`;
   then just call it again). Your own changes never wake it.
3. For each comment: look at the items it points at, make the change, check it with `export_png`.
4. Answer with `reply_annotation`: `resolve: true` when done, saying in one or two sentences what you
   changed. When the comment is unclear, ask in a reply and leave it open instead of guessing.
5. Go back to step 2 until the person says the review is over.

## Getting ready to laser

1. Machine, laser module and material: `list_machines`, `list_materials`, then `set_laser_setup`
   (`use_work_area: true` also sizes the canvas to the machine's work area).
2. Settings: `get_laser_setup` and `list_layers` show the power/speed/passes each layer will use.
   Give a layer its own numbers with `update_layer` (settings), or store them for the material with
   `set_material_setting`. Engrave line spacing is `line_interval` in mm; people think in lines per
   cm, so `line_interval = 10 / lines per cm`. `update_layer` takes it as `lines_per_cm` directly.
   Images on an engrave layer are engraved in greyscale unless the layer picks another image mode
   (a dither): `update_layer` with `image_mode`, an id from the machine's `image_modes` in
   `list_machines` (e.g. `bayer`); `""` goes back to the machine's default.
3. Kerf: for parts that must fit, `offset` the outline by half the kerf and cut the copy.
   Tabs: give cut paths `tabs` in `add_items` or `update_item` (e.g. `{"size": 0.2, "mode":
   "distance", "distance": 20}` = a 0.2 mm uncut piece every 20 mm, or `"mode": "count", "count": 2`;
   `null` in `update_item` removes them) so parts stay in the sheet and are not blown under the
   laser. A whole sheet in one call: `update_item` with `ids`, or `tabs` on `import_svg` (every cut
   path it brings in). They go into the `.xs` export; SVG and DXF draw the full line.
4. Run `preflight_check` and fix what it reports (open shapes set to cut, double lines, shapes
   outside the material, details smaller than the beam, ops without settings). Its `time` is the
   beam-on time in seconds per operation and in total (lengths and engraved area / line interval at
   each layer's speed and passes; travel and overscan not counted, so the job takes longer).
5. Look at `export_png` with `preview: true`: it shows what the laser makes (burned areas, cut-out
   pieces with their holes; engraved areas and scores are darker the more energy their settings
   give: power × passes / speed, × lines per cm for engrave, or the setting's `preview_opacity`). Show it to the person before they laser.
6. `export_svg` (or `export_dxf` for CAD programs) writes a file for other laser software, if they want one. Scriber does not run the
   laser; the person sends the job from their laser software.

## Materials

- `search_xtool_materials` searches xTool Studio's local cache (only materials the person opened
  there); `import_xtool_materials` copies the ones they pick into their Scriber library for one of
  their machines. `import_xtool_project` takes the settings of an `.xs` project; `import_xs` opens
  the whole project (shapes, text, images, layers with their settings, groups) as a new document.
- `export_library` and `import_library` write and merge `.scrlib` files (or library zips, `.zip`)
  to share machines and materials with other Scriber users.
- **Library sources**: people can subscribe to machine and material libraries published in public
  GitHub repositories with `subscribe_library` (`owner/repo`, `owner/repo@v1.2` or a link; a `track`
  follows a branch, a tag, the latest release or one commit). Their items are read-only; saving one
  with `save_machine`/`save_material` under the same id makes the person's own copy, which wins.
  The editor syncs sources at start at most once a day; `sync_library_sources` syncs now and says
  what changed. `list_library_sources` shows them, `set_library_source` changes the track or turns
  one off, `unsubscribe_library` removes one (ask first).
- To publish their own machines and materials, `export_library_repository` writes them into a
  folder (new, or an existing git repository updated in place); the person commits and pushes.
- Add or correct a material with `save_material` and `set_material_setting`. Ask before changing
  numbers the person already tuned.
- How the 3D view looks: `set_material_texture` gives a material a picture of its surface (`image`)
  and/or a bump map (`bump`, greyscale, light = high) covering `size` [w, h] mm of the sheet,
  repeating (`tiling: "mirror"` mirrors every other copy, no seams); engraving and scores darken it.
  `side` is a photo of a cut edge for the walls (top face at the top, height = thickness, repeating
  every `side_length` mm). `export_3d_png`/`export_3d_gif` `textures: false` leave
  them out; `edges: false` hides outline edges, `background: [255, 255, 255]` gives a white background.
- How the preview looks: `save_material` `burn_colour` is the colour a full burn leaves (dark brown
  on kraft, silver on black metal card; `[]` = a darker shade of the sheet). A setting's
  `preview_opacity` (0-1, `set_material_setting`) says how dark it burns; without it the preview
  works it out from power, speed, passes and lines per cm. A layer with its own numbers uses the
  worked-out value.
- Remove with `delete_material`, `delete_material_setting` (one profile; no name = the default one)
  and `delete_machine` (refused while materials have settings for it, unless `force`). Deleting
  cannot be undone: ask the person first, then say what was removed. Source items are read-only. A
  deleted built-in machine comes back with `restore_machine`.

## 3D assembly

The flat parts of a project can be put together in 3D, so the person sees the finished box or lamp
before cutting. The drawing stays the source: a part refers to items, and editing them changes it.

- `add_part` makes a part of items (empty = the selection): the cut outline with its holes becomes a
  solid of the material's thickness (or `thickness`), engraving and scored lines show on its top
  face. The same items may make several parts (two equal box sides).
- **Frame**: a part starts lying flat as it looks on the canvas from above: x right, y **up** the
  screen (2D y is flipped), origin at the bottom-left corner of its outline's bounding box, from
  z = 0 to z = thickness. `rotation` [rx, ry, rz] turns it (degrees about X, then Y, then Z,
  right-handed) around that origin, then `position` [x, y, z] moves it. World Z is up; the floor is
  z = 0; the front is the -Y side.
- `rotation: [90, 0, 0]` stands a panel up facing the front, its thickness toward -Y;
  `[90, 0, 90]` stands it up facing the side (+X), its thickness toward +X.
- **Make parts meet with numbers, not by eye**: `list_parts` (and every reply) gives each part's
  `size` [w, h, thickness] and world `bounds` {min, max}; place the next part against those.
- **Look at it**: `export_3d_png` (view `iso`, `front`, `top`, …; `ortho: true` for a parallel
  projection that shows whether edges line up; `highlight` tints parts). Check from two views.
- **Mates instead of numbers** (Inventor constraints / SolidWorks mates): `list_part_faces` names
  faces: `{kind: top}` (the lasered side), `bottom`, `{kind: side, item, contour, segment}` (the wall
  along straight segment k of a cut item, numbered as in 2D), `{kind: circle, item, contour}` (a
  round hole or outline), each with world `point` and outward `normal`. `add_mate` with `a` (stays)
  and `b` (its part moves): `mate` faces touch opposed, `flush` same plane same direction, `angle`
  normals `angle` degrees apart, `insert` two circles coaxial (peg in hole). `offset` is a gap along
  a's normal (negative = into it). The first part is grounded (`grounded` on add/update_part).
  Three mates fix a panel standing on a base: its bottom edge `mate` the base's top, its outer face
  `flush` with the base's front edge, its end `flush` with the base's end. A conflicting mate is
  refused and nothing changes. Mates keep holding when parts or 2D shapes change; `list_mates`
  reports any that do not (`holds`, `problem`).
- **Inspect**: `check_assembly` after building: `interference` (overlap volume and region; finger
  joints too long, two panels in one place), `contacts`, `floating`, below the floor,
  mates that do not hold. `measure_faces` gives the angle and distance between two faces.
  `export_3d_png` with `labels: true` (ids and names on parts), `clashes: true` (interference in
  red), `explode: 0.5`, `section: {axis: "x", at: 50}` (cut open to see inside, e.g. a tab in its slot; the picture
  is framed on what is left, so `{axis: "z", at: 80}` is a close-up of the bottom 80 mm). Wood and
  plywood/MDF parts show charred cut walls, as they come off the laser.
- **Double-sided parts** (engraving on both faces, e.g. a leg or a fin seen from both sides): the
  sheet the parts are cut from is the jig for the back. The person cuts and engraves the front,
  turns the parts over left to right, puts them back in their holes and engraves the back. Put the
  back on its own engrave/score layers (several are fine) with `back` in `update_layer`: `part`
  (each part turned over in its own hole: draw its back over the part's own place; the part must be
  symmetric about its upright middle line, check and say so if not) or `sheet` (the whole sheet
  turned over: draw it where the part lies on the turned sheet, its place mirrored about x =
  width / 2; any shape fits). All back layers turn the same way. Draw as the laser engraves it on
  the turned parts: the layer is that job as it is, never mirrored for export. Include the items in
  the parts (`add_part`/`update_part`); 3D puts them on the bottom faces so they read right on the
  back. `back_side_job` opens the second job as a new document: the back layers on top and the
  front cut lines as a no_output guide layer (mirrored for `sheet`); its file is meant as
  `<name>-back.scrbr`. Keep the back layers shown: the front job (exports, preview,
  `preflight_check`, laser time) leaves them out by itself, and 3D only shows shown layers.
  A part sits a little loose in the jig (the kerf, about 0.1–0.2 mm, and placing it by hand: 0.2–0.4
  mm of play; with `sheet`, also how the sheet lines up against its stop). So on the back, let
  fills and bands that must reach the edge run about 0.5 mm past the cut line (0.5–1 mm for
  `sheet`), e.g. `offset` a copy of the outline outward; keep text and motifs inside the part about
  1 mm from the edge. 3D trims what runs past the part, so it still looks right.
- **Bought parts** (a dowel, a rod): draw the cross-section on a no_output or hidden layer (a Ø8 circle) and
  `add_part` it with `thickness` = its length; it is never lasered but shows in 3D and takes mates.
- **Instruction pictures**: `export_3d_png` with `shaded: true` (sun, shadows, floor), `floor: false`,
  `ghost: [ids]` with a ghost opacity (fade parts in one picture); a part's own `opacity` is set with
  `update_part`.
- **Turntable**: `export_3d_gif` (path required) renders an animated GIF of the assembly turning
  round, with every `export_3d_png` option for the first frame (`view`/`yaw`/`pitch`, `shaded`,
  `explode`, `section`, …) plus `fps` (1 to 50; exact only for 100 / n: 50, 33.3, 25, 20, …; leave it
  out with `seconds` to get the highest exact rate the length and size allow),
  `frames` or `seconds`, `degrees` (360 default, negative = the other way), `explode_cycle` (out and
  back once per loop) and `once`. Default 640 × 480; a tall model reads better in a portrait size.
- `export_stl` writes the assembly (or `parts`) as binary STL in mm.
- Parts and mates are part of the shared undo, like items. Ask before deleting parts the person made.

## Recipes

Coordinates below assume a material of at least 100 × 100 mm; adjust to `get_document`.

**Coaster with an engraved face**: the same circle twice, on two layers.

```json
{"items": [
  {"shape": {"kind": "circle", "cx": 50, "cy": 50, "r": 45}, "op": "engrave", "name": "face"},
  {"shape": {"kind": "circle", "cx": 50, "cy": 50, "r": 45}, "op": "cut", "name": "outline"}
]}
```

To engrave only a ring, make the face a compound path: add a smaller circle and `combine_items` it
with the engraved one (the inner circle becomes a hole).

**Text to engrave**: kind `text`, (x, y) is the start of the baseline, `size` is the font size in mm.
Text goes on an engrave layer by default and is lasered as glyph outlines. `list_fonts` lists the
installed families (`sans-serif`, `serif`, `monospace` always work).

```json
{"items": [{"shape": {"kind": "text", "x": 20, "y": 55, "size": 10, "text": "Hello", "font": "serif"}}]}
```

The reply's bounding box tells you where the text really landed; centre it with `transform_items`
(dx/dy) or `align`.

**Ring of holes**: one hole, then `array_polar` round the centre.

```json
{"items": [{"shape": {"kind": "circle", "cx": 50, "cy": 20, "r": 1.5}, "op": "cut", "name": "hole"}]}
```

then `array_polar` with the hole's id, `count: 6`, `centre: [50, 50]` (count includes the original;
`angle` defaults to 360, evenly round). For a grid use `array_rectangular`.

**A plate of fixed width**: a `rect` on a cut layer, `auto_constrain` on it so it stays a rectangle,
then `add_dimensional_constraint` with type `linear` on its top edge (`{kind: segment, item, segment: 0}`
for a rectangle without corner radius) and name `width`. Later `set_parameter` with name `width`
resizes it, and everything constrained to it follows.

**A box in 3D** (100 × 60 mm and 53 mm high, 3 mm sheet, the sides between front and back): draw the
panels (bottom 100 × 60, front/back 100 × 50, sides 54 × 50), then

```json
{"items": [<bottom>], "position": [0, 0, 0]}
{"items": [<front>], "rotation": [90, 0, 0], "position": [0, 3, 3]}
{"items": [<front>], "rotation": [90, 0, 0], "position": [0, 60, 3], "name": "back"}
{"items": [<side>], "rotation": [90, 0, 90], "position": [0, 3, 3]}
{"items": [<side>], "rotation": [90, 0, 90], "position": [97, 3, 3]}
```

as five `add_part` calls, then `export_3d_png` to look.
