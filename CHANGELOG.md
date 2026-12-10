# Changelog

All notable changes to Scriber are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.0] - 2026-12-10

### Changed

- The editor's MCP port is now 7821 (was 47821). With WSL's mirrored networking, 47821 could fall in
  the block of ports WSL holds back on Windows, and then the editor could not serve MCP. Run
  `scriber agents add` (or **Connect** in the agents window) again so agents get the new address.

## [0.6.2] - 2026-12-10

### Fixed

- `scriber mcp` no longer opens one more editor window for every agent request when Scriber is open
  but does not answer (its port taken by another program); it tells the agent why instead.

## [0.6.1] - 2026-12-09

### Fixed

- On Windows, the editor started by an agent's `scriber mcp` no longer closes when that agent's
  session ends (WSL and the Claude app run it in a job that took the editor down with it).

## [0.6.0] - 2026-11-30

### Added

- 3D assembly: make parts from the drawing, join them with mates, check them for interference and
  floating parts, and export them as STL.
- 3D view: navigation cube, shaded view with shadows, part opacity, floor, explode, sections,
  labels, a context menu, and Edges and White (background) toggles.
- Laser-cut walls of wood and plywood/MDF parts are drawn charred, as they come off the laser.
- Material textures for the 3D view and the 2D preview: a picture of the surface, a bump map for
  grain, and an edge picture for the cut walls, repeating or mirrored. Engraving and scores darken
  them. Textures travel with library files, library zips and library repositories.
- Export the 3D view as a PNG at a chosen size, or as a turntable GIF (size, frame rate, length,
  turn, explode out and back); while the export window is open the view shows the frame it takes.
- Double-sided parts: back-side engrave and score layers (parts turned over in their holes, or the
  whole sheet turned over) show on the parts' bottom faces, and **Back side job** opens the back's
  laser job with the front's cut lines as guides.
- The Check window and `preflight_check` estimate the laser time per operation.
- 1:1 real-size zoom preset.
- After an export, open the file or its folder; export names follow the project file.
- Scriber looks for a new release at start and links to it (can be turned off in Settings).
- MCP: `export_3d_png`, `export_3d_gif`, `back_side_job`, `set_material_texture`; `update_item`
  takes `ids`, and `import_svg` takes `tabs`.

### Changed

- The 3D view is much faster, especially close up, and Fit zooms tightly around the parts.
- The laser preview shows pieces cut free inside pieces in turns of shade instead of black holes.
- Back-side layers are left out of the front job's exports, preview and check.
- `add_part` takes shapes on hidden layers; a section in `export_3d_png` is framed as a close-up.

### Fixed

- Faces no longer vanish when the 3D view is zoomed in close.
- Holes cut through engraved areas stay open in 3D.
- Ctrl +/−/0 zoom the drawing or the 3D view, not the whole window.

## [0.5.0] - 2026-11-29

### Added

- Tabs on cut paths, kept in xTool Studio (`.xs`) import and export.

## [0.4.1] - 2026-11-27

### Fixed

- Images go under cut and score lines in `.xs` exports.
- The Windows installer replaces `scriber.exe` while an older copy is still running.

## [0.4.0] - 2026-11-27

### Added

- An image mode (greyscale or a dither) per engrave layer.

## [0.3.0] - 2026-11-27

### Added

- The Scriber logo as window, program, launcher and docs icon.

### Fixed

- Images show without a white box and burn like engraving in the preview.

## [0.2.0] - 2026-11-27

### Added

- Preview opacity per material setting and a burn colour per material; the preview's burn follows
  the laser energy.

### Fixed

- A panicking MCP tool returns an error instead of closing the editor, and locks survive a panic.
- An offset that shrinks a stem to nothing no longer panics.
- The plain PNG export draws each layer in its own colour.

## [0.1.0] - 2026-11-27

### Added

- First release: 2D CAD for laser cutters with layers for cut, score, engrave and no output,
  constraints and parameters, CAD operations, text and images.
- Several documents in tabs, copy, cut and paste, themes (Omarchy, light, dark), settings.
- SVG, DXF, PNG and xTool Studio (`.xs`) export; SVG, DXF and `.xs` import.
- Machine and material library with xTool machines, material import from xTool Studio, `.scrlib`
  files and library sources from GitHub repositories.
- Laser preview and pre-flight check.
- MCP server for AI agents, review comments, and installing Scriber's skill for agents.
- Install scripts for Linux, macOS and Windows.

[Unreleased]: https://github.com/ExeQue/scriber/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/ExeQue/scriber/compare/v0.6.2...v0.7.0
[0.6.2]: https://github.com/ExeQue/scriber/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/ExeQue/scriber/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/ExeQue/scriber/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/ExeQue/scriber/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/ExeQue/scriber/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/ExeQue/scriber/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/ExeQue/scriber/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ExeQue/scriber/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ExeQue/scriber/releases/tag/v0.1.0
