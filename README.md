# Arcana 3D

Low-poly 3D editor with pixel-art painting, written in Rust (egui + wgpu).
Model with simple shapes, join the pieces cleanly and paint pixel by pixel
directly on the model or on the texture. It also works with tiles: pick a
piece of the texture and "stamp" quads into 3D space.

![Example scene](docs/exemplo.png)

## Download

Ready-made builds for Windows, macOS and Linux are on the
[Releases page](https://github.com/sqzee1/arcana3d/releases/latest):

| System | File | How to open |
| --- | --- | --- |
| Windows 10/11 | `arcana3d-windows-x86_64.exe` | run it; there is nothing to install |
| macOS 11+ (Apple Silicon and Intel) | `arcana3d-macos-universal.zip` | unzip and drag **Arcana 3D** to Applications |
| Linux (x86_64) | `arcana3d-linux-x86_64.tar.gz` | extract and run `./arcana3d` |

The builds are not signed. On Windows, SmartScreen may ask for confirmation:
click *More info → Run anyway*. On macOS, the first time, right-click the app,
choose *Open* and confirm (or run `xattr -cr "/Applications/Arcana 3D.app"`).

## Building from source

```sh
cargo run --release
```

The executable ends up in `target/release/arcana3d` (`arcana3d.exe` on Windows).
It runs on Windows (DirectX 12/Vulkan), macOS (Metal) and Linux (Vulkan/OpenGL).
Pushing a `v*` tag makes GitHub Actions build all three systems and publish a release.

On Linux, to install it into the application menu (binary in `~/.local/bin`, icon and
`.desktop` launcher in `~/.local/share`):

```sh
./install.sh
```

## What you can do

- **Shapes**: cube, plane, wedge, pyramid, cylinder, cone, sphere, torus and stairs
  (*Add* menu, with size and number of sides).
- **Mesh editing**: select by object, face, edge or vertex; move, rotate and
  scale with a gizmo and grid snapping; extrude faces and edges, inset,
  subdivide, triangulate, extrude with scaling at the tip (taper or widen), split edge, connect vertices, create face,
  merge vertices, flip normals, mirror, separate and duplicate.
- **Joining**: *Join objects* truly fuses solids that touch or intersect
  (whatever ends up inside disappears), welds the seams, merges neighbouring
  faces that lie in the same plane and discards leftover vertices — carrying the
  painting along. *Optimize* does that cleanup on any mesh, *Mirror copy* creates
  the other half of a model, and the booleans (*Union*, *Subtract*, *Intersect*)
  are still available separately.
- **Locked pixel size**: when stretching or scaling, the face gains new pixels
  (in its predominant color) instead of stretching the painting; the default is
  set in *Texture*, "Pixels per unit" (16 px per unit). It can be turned off with
  "Keep pixel size".
- **Pixel art**: brush, eraser (a transparent pixel becomes a cutout), bucket and
  eyedropper, both on the 3D model and in the texture editor. Shift+click
  draws a straight line from the last pixel (like in Aseprite), the X/Y/Z mirror
  paints both sides of the model at once, and the color panel shows a ramp of
  shadows and highlights for the chosen color, neighbouring hues and the most
  recently used colors. Every new face gets its own rectangle in the atlas, the
  texture grows on its own when needed, and art painted by hand in the atlas is
  never overwritten.
- **Tiles**: import a PNG tileset (*Texture → Import PNG*), drag on the
  texture to pick the tile and click on the work plane to place quads,
  or use *Tile on face* to apply the tile to existing faces.
- **Files**: `.a3d` project (mesh + texture), export to OBJ + PNG and
  binary glTF (`.glb`, with nearest filtering and alpha cutout), OBJ import.

## Connected AI (MCP)

Arcana 3D has a built-in [MCP](https://modelcontextprotocol.io) server, so
an AI can model and paint directly in the editor while you watch (everything goes
into the history, Ctrl+Z undoes it). The server only accepts connections from this
computer and listens on `http://127.0.0.1:7340/mcp`. To change the port, use
`ARCANA_MCP_PORT`.

- **Claude Code**: `claude mcp add arcana3d -- ~/.local/bin/arcana3d mcp`.
  The `arcana3d mcp` command bridges over stdio and opens the editor if it
  is closed.
- **Streamable HTTP clients**: point them at `http://127.0.0.1:7340/mcp`.
- **Configuration file**: `{"mcpServers": {"arcana3d": {"command": "arcana3d", "args": ["mcp"]}}}`.

Available tools:

| Group | Tools |
| --- | --- |
| Scene | `get_scene`, `new_scene` |
| Modeling | `add_shape`, `create_mesh`, `transform`, `extrude` (with tip scale), `mesh_op`, `boolean`, `join`, `mirror_copy`, `object_op` |
| Painting | `face_info`, `paint_faces`, `paint_pixels` (pixel art as lines of text with a palette) |
| Checking and other | `screenshot` (image of the viewport), `settings`, `history`, `file` |

The same server shows up in *Help → Connect an AI (MCP)* and in the
"AI connectable" indicator in the corner of the menu bar.

## Themes and interface

*View → Theme* (or the selector in the corner of the menu bar) offers five dark
themes: **Blender Dark** (default), **Blender Graphite**, **Midnight**,
**Arcana** and **Forest**. *View → Interface size* adjusts the scale. The
interface has a tool strip with icons, panels in collapsible cards and floating
bars in the viewport. Theme, scale, fly speed, language and other preferences
are saved in `~/.config/arcana3d/settings.json` (`%APPDATA%\arcana3d\settings.json` on Windows).

The interface is in English by default. Brazilian Portuguese can be chosen in
*View → Language* (*Português (Brasil)*); the change applies immediately and is
remembered.

## Shortcuts

| Group | Keys |
| --- | --- |
| Camera | W A S D fly · Q / E down / up · Shift slow · right button looks around (and the wheel changes the speed) · Alt+right orbits · middle (or Shift+right) pans the view · wheel zooms · F frames the selection |
| Tools | C select · G move · R rotate · L scale (or Ctrl+1 to 4, like in Roblox Studio) · B brush · O eraser · K bucket · I eyedropper · T tile · U tile on face |
| Selection | 1 object · 2 face · 3 edge · 4 vertex · Shift adds · drag = box · Ctrl+A all · Esc clears |
| Move | arrows: one grid step · PgUp/PgDn up/down · Ctrl+R rotates 90° · Ctrl+T tips over 90° · Ctrl+D duplicates |
| Mesh | Ctrl+E extrude · Ctrl+Shift+E extrude and scale · Ctrl+F create face · M merge · J connect · N flip · P separate · Ctrl+J join · Ctrl+M optimize · Del delete |
| Painting | Shift+click straight line · Alt+click picks the color · X swaps the colors · [ ] brush size · , and . darker / lighter shade |
| Tiles | Z rotates · V mirrors · Tab changes the plane axis · PgUp/PgDn moves the plane · Alt+click brings the plane to the face · Ctrl+click deletes |
| General | Ctrl+Z undo · Ctrl+Shift+Z redo · Ctrl+S save · Ctrl+O open · Ctrl+N new |

## Development

```sh
cargo test --release  # mesh, booleans, UV, pixel lock, optimized join, painting, files
```

To check the interface without using the mouse, the app accepts a script
through environment variables and saves a screenshot at the end:

```sh
ARCANA_SHOT=/tmp/tela.png ARCANA_SCRIPT="demo,tool:b" ./target/release/arcana3d
```

`ARCANA_SCRIPT` runs actions at startup (`demo`, `add:cube`, `mode:face`,
`op:extrude`…) and `ARCANA_INPUT` injects events, one per frame
(`m:x,y` moves the pointer, `d`/`u` presses/releases, `k:G` key, `kd:W`/`ku:W`
holds/releases a key, `mod:ctrl`, `s:op:join` runs a script action).

## Code layout

| File | Contents |
| --- | --- |
| `src/mesh.rs` | polygon mesh and operations (extrusion, welding, subdivision…) |
| `src/csg.rs` | BSP-tree booleans, with preserved UVs |
| `src/primitives.rs` | generators for the basic shapes |
| `src/texture.rs` | atlas image, painting tools, atlas occupancy |
| `src/doc.rs` | document, automatic UVs, pixel size lock, mesh optimization, selection and history |
| `src/color.rs` | shadow/highlight ramp and neighbouring hues |
| `src/io.rs` | `.a3d` project, OBJ and glTF |
| `src/render.rs` | wgpu renderer (offscreen, MSAA) |
| `src/viewport.rs` | 3D viewport: camera, gizmos, 3D painting, tiles |
| `src/texedit.rs` | 2D texture editor |
| `src/app.rs`, `src/ops.rs` | window, menus, panels, shortcuts and commands |
| `src/theme.rs`, `src/ui.rs` | themes, saved preferences, interface cards and icons |
| `src/i18n.rs` | interface language (English / Brazilian Portuguese) |
| `src/mcp.rs`, `src/tools.rs` | MCP server (HTTP and stdio bridge) and the AI tools |
