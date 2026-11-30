# 3D assembly

Most laser projects are flat parts that become something solid: a box, a lamp, a stand. The 3D
view shows them put together, so you can check that the sides meet, the slots line up and the
engraving faces the right way before you cut anything.

![A windmill of 36 laser-cut parts in the 3D view, with one wall panel selected and its settings in the parts panel](/screenshots/3d-assembly.webp)

The drawing stays the place where you design. A **part** in 3D is made of shapes from the drawing:
its cut outline, with the holes inside it, becomes a solid as thick as the material, and its
engraving and scored lines show on its top face. Change the shapes in 2D and the part follows.

## Make a part

1. Select the shapes of one part on the canvas: its cut outline, holes, engraving and text.
2. Choose **Add part** (3D tab, or the parts panel in the 3D view).

The part appears in the 3D view, lying flat on the floor beside the other parts. Its thickness is
the material's (Laser tab), or 3 mm when no material is chosen; give a part its own thickness in the
panel. The same shapes can make several parts: the two equal sides of a box are one drawing used
twice (or press **Duplicate**).

Only cut shapes make the solid. When none of the selected shapes are on a cut layer, every closed
shape is used instead, even on the No output layer or a hidden layer. Images are not shown in 3D.

On wood and on plywood & MDF (the material's category), the laser chars the walls it cuts through,
so the 3D view draws a part's edges in the material's burn colour (else a dark shade of its colour),
as they come out of the machine. Other materials, such as acrylic, keep plain edges.

### Double-sided parts

A part can be engraved on both sides. The sheet it is cut from is the jig for the second side: cut
and engrave the front, turn the parts over left to right, put them back in their holes and engrave
the back. Either way works:

- **Back: parts turned**: each part is turned over in its own hole. Draw its back over the part's
  own place on the sheet. A part must be the same on both sides of its upright middle line to fit.
- **Back: sheet turned**: the whole sheet is turned over with the parts in it. Draw a part's back
  where the part lies on the turned sheet: its place mirrored about the sheet's upright middle line.
  Any shape fits.

1. Add an engrave (or score) layer for the back (more than one is fine, e.g. two depths) and set it
   to **Back: parts turned** or **Back: sheet turned** in the Layers panel. All back-side layers
   must be turned the same way: the back is one job.
2. Draw the back on it as the laser engraves it with the parts turned over. The layer is that job as
   it is: nothing is mirrored when it is exported.
3. Include its shapes in the parts, as the front's engraving.

In 3D the back-side shapes are on the parts' bottom faces, so they read the right way when you look at
the back.

A part sits a little loose in its hole: the kerf (about 0.1–0.2 mm) and placing it by hand give some
0.2–0.4 mm of play, and with the whole sheet turned, how the sheet lines up adds to it. So on the
back, let engraving and scores that must reach the edge run about 0.5 mm past the cut line (0.5–1 mm
for a turned sheet), for example an outward **Offset** of the outline. Keep text and motifs inside
the part about 1 mm from the edge. The 3D view trims what runs past the part.

**Back side job** (Laser tab, **Export**; there only when a layer is set to Back) opens the second job
in a new tab: the back-side layers on top, and the front's cut lines on a No output layer, *Front
cuts (guide)*, to line the sheet up with (mirrored when the whole sheet is turned over). Front
engraving and the 3D parts are left out. Its file is meant as `<name>-back.scrbr` next to the
project; export it to the laser from there. Keep the back-side layers shown: the project's own
exports, preview and check are the front job and leave them out by themselves, and the 3D view only
shows layers that are shown.

**Bought parts** such as a dowel are drawn as helpers: a Ø8 mm circle on the No output layer (or a
hidden layer), made a part with its own thickness set to the dowel's length (140 mm, say). It is never
lasered, but it shows in 3D, and an **Insert** mate puts it through its holes.

### Axles

An axle is a bought part like the dowel: a round rod that other parts turn on or are fixed to, such as
the shaft that carries a windmill's sails.

1. Draw the rod's end as a circle on the No output layer (Ø8 mm for an 8 mm dowel) and make it a part
   with its own thickness set to the rod's length.
2. Draw the holes in the parts it goes through. A hole the size of the rod (8.0 mm) holds tight once
   the laser's kerf is gone; for a part that must turn, make the hole 0.3–0.5 mm larger.
3. Add an **Insert** mate from the hole of a part that stays (a wall, the cap) to the end of the rod.
   The rod lines up with the hole.
4. Add an **Insert** mate from the rod to every part on it (sail arms, spacer rings, an end cap).
   The **Offset** sets how far along the rod each part sits, measured from the rod's end, so the
   parts keep their places when the rod gets longer or shorter.
5. Spacer rings (a washer: a circle with the rod's hole in it) keep turning parts apart; an end cap
   with a tight hole, glued on, holds them on the rod.

Turn on **Interference** to check it: a rod in holes of its own size touches, but does not overlap.
An overlap means the hole is too small or the rod is placed off its axis.

## The 3D view

**3D view** (3D tab, or View tab) shows the assembly in place of the canvas; press it again to go
back to the drawing. The drawing and the assembly are saved together in the `.scrbr` file.

| To | Do |
|---|---|
| Turn the view | Drag |
| Pan | Right-drag or middle-drag |
| Zoom | Mouse wheel, or <kbd>Ctrl</kbd>+<kbd>+</kbd> and <kbd>Ctrl</kbd>+<kbd>−</kbd> |
| Show every part | **Fit** or <kbd>Z</kbd> (or double-click the middle button) |
| Look from a side | **Look from**: Iso, Front, Top, Right, Left, Back |
| Look from a side, edge or corner | Click the navigation cube (top-right): a face looks straight at that side, an edge or a corner looks from between its sides. Drag the cube to turn the view; the house beside it goes back to the starting view. |
| No perspective | **Parallel**: edges that are parallel stay parallel, good for checking fits |
| Select a part | Click it (Shift+click adds or removes), or click it in the parts list |
| Move a part | Drag a selected part: over the floor, or with the screen when you look from the side. Shift+drag moves it up and down. Moves go in whole millimetres. |
| Edit its shapes | Double-click the part, or **Edit in 2D** |
| Remove a part | <kbd>Del</kbd>; its shapes stay in the drawing |
| Undo | <kbd>Ctrl</kbd>+<kbd>Z</kbd>, as in 2D: parts share the drawing's undo |
| More | Right-click a part: opacity, grounded, turn, lay flat, on floor, duplicate, edit in 2D, delete. Right-click empty space: fit, shaded, floor, labels, explode, interference. |

![Right-clicking a wall panel: its opacity, grounded, turn, lay flat, on floor, duplicate, edit in 2D and delete](/screenshots/3d-context-menu.webp)

The floor grid has 10 mm squares, with a darker line every 100 mm. The axes in the corner show
which way X (red), Y (green) and Z (blue, up) point.

The navigation cube in the top-right corner turns with the view. Its faces are named as the
**Look from** views: Front looks along +Y, Right along −X, Top straight down (Z is up). The part
under the pointer lights up, so you can see whether a click takes a face, an edge or a corner.

## Place a part exactly

Select one part to change it in the panel on the right:

- **Position**: where the part's corner is, in mm. Z is the height above the floor.
- **Rotation**: degrees about X, then Y, then Z. A part starts lying flat as it looks on the canvas
  from above, with its corner at the bottom left of its outline. Rotation X 90° stands it up
  facing the front.
- **Turn 90°**: turns the part a quarter about the world X, Y or Z axis, around its own middle
  (the 3D tab's **Turn and place** buttons do the same for every selected part).
- **Lay flat** puts it back on the floor flat; **On floor** lowers or raises it until it stands on
  the floor.
- **Colour**: the material's colour, or one of its own to tell parts apart.
- **Use 2D selection** makes the part of the shapes selected in the drawing instead.

## Put parts together with mates

Placing parts with numbers works, but it is quicker to say which faces meet, as with constraints in
Inventor or mates in SolidWorks. A **mate** keeps holding when you move a part or change its shapes
in 2D.

1. Choose **Mate**, **Flush**, **Angle** or **Insert** (3D tab, **Constrain**, or the **Mates**
   section of the panel).
2. Click the face that stays. The face under the pointer is outlined, with an arrow showing which
   way it faces. Near the edge of a part, the thin wall there is taken, so edges are easy to hit;
   <kbd>Tab</kbd> steps to the face behind (the bottom under the top, say).
3. Click the face of the part to move. It turns and moves into place at once.

![Picking a face for a Mate: the wall panel under the pointer is outlined in blue, with an arrow out of its face; the panel lists the windmill's mates, each with a tick when it holds](/screenshots/3d-mates.webp)

| Mate | What it does |
|---|---|
| **Mate** | The faces touch, facing each other: a panel's edge standing on the base. |
| **Flush** | The faces lie in one plane and face the same way: a panel's outside even with the base's edge. |
| **Angle** | The faces stand at an angle (set it before you click, or change it in the list). |
| **Insert** | Two round holes or outlines share an axis and meet: a peg in a hole. Click on the material next to the hole. |

**Offset** leaves a gap between the faces (negative pushes one into the other). Usually three mates
fix a panel: its bottom edge on the base's top (Mate), its outside even with the base's front edge
(Flush), and its end even with the base's end (Flush).

The first part is **grounded**: mates never move it. Tick **Grounded** in the part's panel for others
that should stay put. A mate that cannot hold together with the others is refused; the status bar
says why. The **Mates** list shows each mate with ✔ when it holds; change its offset or angle there,
or remove it with ✕ (the parts stay where they are). <kbd>Esc</kbd> cancels picking faces.

## Inspect the assembly

- **Interference** (3D tab, **Inspect**, or **Check** in the panel) turns parts that cut into each
  other red and draws a red box around each overlap, so a finger that is too long for its slot or two
  panels in the same place show up before you cut. The panel lists the overlaps with their volume,
  and parts that float in the air or go below the floor.
  ![Interference on the windmill: the base ring and the wall panels are red where the panels' tabs press into their slots, and the Check panel lists each overlap](/screenshots/3d-interference.webp)

  Slots drawn a little narrower than the material, for a tight glued fit, show up here too: the
  overlap is the fit, not a mistake.
- **Labels** writes each part's number and name on it.
- **Explode** moves the parts apart, sideways from the middle and up from the floor, to see how they go together; set the amount
  under **Show** in the panel.
- **Section** (under **Show**) cuts the assembly open at a plane square to X, Y or Z, to see a tab
  sitting in its slot.

## Pictures for instructions

- **Shaded** (3D tab, **View**) shows the piece as it will look: lit by a sun above and to the
  left of you, with shadows on the floor and soft edges. The sun follows the view, so the side you
  look at is lit. **Floor** shows or hides the floor (the grid, or the floor the shadows fall on).
- **Textures** (3D tab, **View**, or right-click empty space) shows or hides the materials'
  textures: a picture of the surface and its grain, set per material in
  [Machines & materials](./machines-and-materials#materials).
- **Edges** (3D tab, **View**, or right-click empty space) shows or hides the parts' outline
  edges; a selected part keeps them. **White** puts a white background behind the parts, also in pictures and GIFs saved
  from the view.
- **Opacity** in a part's panel makes it see-through (0.05 to 1): fade the parts already in place
  and leave the new one solid, step by step. See-through parts cast no shadow.
- **Explode** glides the parts apart and back together; set how far under **Show** in the panel.

![The windmill shaded, from the front with the sails' shadows on the walls, and from behind with the engraved name plate](/screenshots/3d-shaded.webp)

![Pictures for an assembly guide: the body faded so the cap and sails stand out, and the windmill exploded](/screenshots/3d-instructions.webp)

**Export PNG** (3D tab, **Inspect**, or right-click empty space ▸ **Save picture…**) opens a window
for the picture's size in pixels (**As the view**: the view's size twice over, as sharp as the
screen; **Turn 90°** swaps width and height, for portrait or landscape). While it is open the view shows the frame the picture takes, the rest dimmed: what is in the
frame is what is saved, as you see it, without the selection's colour. A fitted view fits the parts
in the frame; **Fit** zooms and centres the view so the frame holds every part.

Agents make the same pictures with `export_3d_png` (`shaded`, `floor`, and `ghost` with
`ghost_opacity` to fade parts in one picture without changing them).

**Export GIF** (3D tab, **Inspect**) saves the view turning round as an animated GIF, for showing
a model off. It starts from the view as you see it (shaded, see-through parts, explode, section) and
turns about the upright axis through the middle of the assembly. As for PNG, the view shows the
frame it takes: that is the first frame. **Fit** zooms and centres the view so the frame holds every
part all the way round (and exploded, when it explodes). The window sets:

- **Size** in pixels (16 to 2048 each way); **As the view**: the view's size twice over; **Turn
  90°** swaps width and height.
- **Frame rate**: 1 to 50 fps. A GIF keeps frame times in hundredths of a second, so 100 / n fps
  (50, 33.3, 25, 20, 16.7, …, 10, …, 1) play exactly; for other rates the window shows the rate the GIF plays at.
  With **Auto** (on until you type a rate) it takes the highest rate the length and size allow
  (within the 200 million pixel cap below) that the GIF plays exactly: 50, 33.3, 25, 20, 16.7, …
- **Length** in seconds, and how far it **turns** in that time (360° = once round; **Other way**
  turns it clockwise).
- **Explode out and back in**: the parts glide apart and back once per loop.
- **Play once**: stop at the end instead of looping.

The window shows the number of frames. A GIF has 256 colours per frame, and frames × width × height
is capped at 200 million pixels. The GIF is made in the background; the status bar gives its size when
it is saved. Agents use `export_3d_gif`, with the same options as `export_3d_png` plus `fps`,
`frames` or `seconds`, `degrees`, `explode_cycle` and `once`.

## Export

**Export STL** (3D tab, **Inspect**) saves the assembly as an STL file in millimetres, for 3D
printing or another CAD program. Engraving is left out; agents use `export_stl`.

## With an agent

Agents can build the assembly too (`add_part`, `update_part`, `list_parts`, `delete_parts`, mates
with `add_mate`), check it (`check_assembly`, `measure_faces`) and look at it with `export_3d_png`
(with labels, exploded, cut open or with interference in red), so you can ask: "Make a box of these
five panels, check that the fingers fit and show it to me from the front." See
[the MCP tool reference](../agents/mcp-tools).
