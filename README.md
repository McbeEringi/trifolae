# Trifolae

This project is developed with OpenAI Codex.

The name nods to *trifolati*, an Italian style of cooking, and to form.

Renders SDF scenes with wgpu and WGSL ray marching. Both Rhai scripts and the original S-expression format are supported; both feed the same scene evaluator and mesh exporter.

`scene.rhai`または`scene.sdf`の位置、半径、ボックス半サイズ、smooth-union幅はmmとして扱います。単位変換は行わず、これはシーン記述上の約束です。起動時は現在の形状の最大寸法を基準にビューを合わせ、少なくとも一辺50mmの立方体が画面内に収まる距離を確保します。

設計判断やメッシュ生成の詳細は[設計方針と実装要点](DESIGN.md)を参照してください。

```sh
cargo run --release
```

Press the logical `E` key in the viewer to create `scene.obj` and `scene.stl` using dual contouring at resolution 64. For a headless export, use `cargo run --release -- --export 96`; the optional resolution accepts values from 8 to 160. Higher resolution captures finer details at the cost of longer export time and larger files. Run `cargo run --release -- --validate-shader` to validate the generated WGSL.

Edit the active scene file and save it while the app is running to update the preview. `scene.rhai` is used by default when present; otherwise `scene.sdf` is used. Set `SDF_SCENE=scene.sdf` to select the original S-expression implementation while keeping both files. Changes are checked every 200 ms and the old/new distance fields morph over 0.1 seconds. Invalid input is reported in the terminal and the last valid shape remains visible. Large topology changes can cause the intermediate shape to pinch or split as the fields blend.

The Rhai prototype uses numeric millimeter arguments and returns a shape expression:

```rhai
let blue = sphere(50.0)
    .translate([-50.0, 0.0, 0.0])
    .color(0.20, 0.62, 0.98)
    .opacity(0.10);
let orange = cube([100.0, 100.0, 100.0])
    .translate([50.0, 0.0, 0.0])
    .color(0.96, 0.38, 0.16)
    .opacity(0.80);

union(50.0, [blue.translate([-50.0, 0.0, 0.0]), orange])
```

Available Rhai constructors are `sphere(radius)`, `cube([x, y, z])`, and `cylinder(height, radius)`. Shapes accept `.translate([x, y, z])`, `.scale([x, y, z])`, `.rotate([x, y, z])` in degrees, `.offset(distance)`, and primitive modifiers `.color(r, g, b)` / `.opacity(alpha)`. `union(smoothness, [shapes])`, `difference(smoothness, [shapes])`, and `intersection(smoothness, [shapes])` take an array of 2 or more shapes; `hull([shapes])` and `minkowski([shapes])` also take arrays. Hull currently uses an automatically sized smooth union approximation to a true convex hull. Minkowski is currently approximated by the intersection of 26 support planes, which convexifies its inputs. The S-expression file and parser remain available.

```lisp
(smooth-union 0.24
  (sphere (-0.55 0 0) 0.65 (color 0.20 0.62 0.98) (opacity 0.78))
  (box (0.55 0 0) (0.58 0.58 0.58) (color 0.96 0.38 0.16) (opacity 0.92)))
```

Supported forms:

- `(sphere (x y z) radius)`
- `(box (x y z) (half-x half-y half-z))`
- Optional primitive properties: `(color red green blue)` and `(opacity alpha)`; values range from 0 to 1.
- `(smooth-union k shape shape)`
- `;` starts a line comment

## View controls

- Drag with the left mouse button to orbit the camera.
- Drag with the right mouse button to pan the look-at point.
- The orbit continues briefly with damping when the mouse drag ends.
- Use the mouse wheel or trackpad vertical scroll to zoom; horizontal trackpad scroll orbits. Pinch zoom and two-finger rotation are also used when the window system reports those gestures.
- Press the `[` / `]` characters to narrow or widen the perspective field of view. Press `O` to toggle orthographic projection; macOS trackpad double-tap also toggles it. The panel has a separate orthographic checkbox, and disables the field-of-view slider while orthographic projection is active.
- Arrow keys or WASD rotate the view; `-` and `+` zoom. Camera pitch reaches exact top and bottom views, and distance ranges from 0.5 to 5000 scene units. Letter and symbol shortcuts follow the active keyboard layout.
- The FPS row includes the wgpu SDF-render FPS, an FPS limit slider (0 means unlimited), camera reset, field-of-view, orthographic projection, and grid/axis visibility controls. The counter samples SDF render passes independently at about 4 Hz; egui overlay passes are excluded. Near and far fades use the same 20-degree-equivalent distance span. The egui camera gizmo shows circular tips for positive and negative X, Y, and Z; click a tip to align the view with that direction.
- The ground grid is translucent and lies in the XZ plane. It draws only its lines and overlays the model only when the grid plane is in front of it. X is red and Z is blue.
- Grid spacing follows the zoom with a 1–10–100… mm series; numeric X and Z labels use 1–2–10–20… mm intervals and lie in the grid plane at a fixed size relative to the grid. Adjacent scales crossfade smoothly during zoom. Labels come from font glyphs rasterized once into a small GPU texture. Y has a green axis and no labels or grid. On Linux, the monospace Japanese font match is loaded first, followed by fontconfig fallback fonts for missing characters.
- Rays continue through transparent SDF surfaces and composite later surfaces behind them. Smooth unions blend primitive color and opacity through their transition region.
- The bottom egui pane shows selectable FPS and event logs. Japanese glyphs are loaded from fontconfig on Linux or common system font locations on macOS and Windows; set `SDF_JAPANESE_FONT` to choose a specific font file.

The coordinate glyph texture is exported to `glyph_atlas.png` at startup. Regenerate it without opening the GUI with `cargo run --release -- --export-glyph-atlas`.
