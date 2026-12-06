# Trifolae

This project is developed with OpenAI Codex.

The name nods to *trifolati*, an Italian style of cooking, and to form.

Renders SDF scenes with wgpu and WESL shaders compiled to WGSL. Rhai scripts define the shapes used by the preview and mesh exporter.

`scene.rhai`の位置、半径、ボックス半サイズ、smooth-union幅はmmとして扱います。単位変換は行わず、これはシーン記述上の約束です。起動時は現在の形状の最大寸法を基準にビューを合わせ、少なくとも一辺50mmの立方体が画面内に収まる距離を確保します。

The model uses a right-handed XYZ coordinate system with +Z up. The ground plane is XY; the initial camera looks from the +X, −Y, +Z side.

設計判断やメッシュ生成の詳細は[設計方針と実装要点](DESIGN.md)を参照してください。

```sh
cargo run --release
```

Choose OBJ or binary STL in the viewer panel, then press logical `E` to export the selected format. Binary STL is the default. For a headless export, use `cargo run --release -- --export stl 0.3` or `cargo run --release -- --export obj 0.3`; the optional cell edge is in millimeters and defaults to 0.3. The legacy form `--export 0.3` exports binary STL. Smaller cells capture finer details at the cost of longer export time and larger files. Capture the wgpu viewport headlessly with `cargo run --release -- --capture capture.png 1280 720`; the output path and dimensions are optional. This uses the default fitted camera, not a live GUI camera session. Run `cargo run --release -- --validate-shader` to validate the generated WGSL.

Edit the active scene file and save it while the app is running to update the preview. `scene.rhai` is used by default. Set `SDF_SCENE` to load another Rhai script. Changes are checked every 200 ms and the old/new distance fields morph over 0.1 seconds. Invalid input is reported in the terminal and the last valid shape remains visible. Large topology changes can cause the intermediate shape to pinch or split as the fields blend.

The Rhai prototype uses numeric millimeter arguments and returns a shape expression:

```rhai
let blue = sphere(50.0)
    .translate([-50.0, 0.0, 0.0])
    .color([0.20, 0.62, 0.98])
    .opacity(0.10);
let orange = cube([100.0, 100.0, 100.0])
    .translate([50.0, 0.0, 0.0])
    .color(rgb("#F56129"))
    .opacity(0.80);

union(50.0, [blue.translate([-50.0, 0.0, 0.0]), orange])
```

Available Rhai constructors are `sphere(radius)`, `cube([x, y, z])`, and `cylinder(height, radius)`. The `rgb("#RRGGBB")` helper converts `#RGB` or `#RRGGBB` into normalized `[r, g, b]` values. Shapes accept `.translate([x, y, z])`, `.scale([x, y, z])`, `.rotate([x, y, z])` in degrees, `.offset(distance)`, and primitive modifiers `.color([r, g, b])` / `.opacity(alpha)`. `union(smoothness, [shapes])`, `difference(smoothness, [shapes])`, and `intersection(smoothness, [shapes])` take an array of 2 or more shapes; `hull([shapes])` and `minkowski([shapes])` also take arrays. Hull currently uses an automatically sized smooth union approximation to a true convex hull. Minkowski is currently approximated by the intersection of 26 support planes, which convexifies its inputs.

## View controls

- Drag with the left mouse button to orbit the camera.
- Drag with the right mouse button to pan the look-at point.
- The orbit continues briefly with damping when the mouse drag ends.
- Use the mouse wheel or trackpad vertical scroll to zoom; horizontal trackpad scroll orbits. Pinch zoom and two-finger rotation are also used when the window system reports those gestures.
- Press the `[` / `]` characters to narrow or widen the perspective field of view. Press `O` to toggle orthographic projection; macOS trackpad double-tap also toggles it. The panel has a separate orthographic checkbox, and disables the field-of-view slider while orthographic projection is active.
- Arrow keys or WASD rotate the view; `-` and `+` zoom. Camera pitch reaches exact top and bottom views, and distance ranges from 0.5 to 5000 scene units. Letter and symbol shortcuts follow the active keyboard layout.
- The FPS row includes the wgpu SDF-render FPS, an FPS limit slider (0 means unlimited), camera reset, field-of-view, orthographic projection, and grid/axis visibility controls. The counter samples SDF render passes independently at about 4 Hz; egui overlay passes are excluded. Near and far fades use the same 20-degree-equivalent distance span. The egui camera gizmo shows circular tips for positive and negative X, Y, and Z; click a tip to align the view with that direction.
- The ground grid is translucent and lies in the XY plane. It draws only its lines and overlays the model only when the grid plane is in front of it. X is red, Y is green, and Z is blue.
- Grid spacing follows the zoom with a 1–10–100… mm series; numeric X and Y labels use 1–2–10–20… mm intervals and lie in the grid plane with their size scaled to the viewport at the camera target. Adjacent scales crossfade smoothly during zoom. Labels come from font glyphs rasterized once into a small GPU texture. Z has a blue axis and no labels or grid. On Linux, the monospace Japanese font match is loaded first, followed by fontconfig fallback fonts for missing characters.
- Rays continue through transparent SDF surfaces and composite later surfaces behind them. Smooth unions blend primitive color and opacity through their transition region.
- The bottom egui pane shows selectable FPS and event logs. Japanese glyphs are loaded from fontconfig on Linux or common system font locations on macOS and Windows; set `SDF_JAPANESE_FONT` to choose a specific font file.

The coordinate glyph texture is exported to `glyph_atlas.png` at startup. Regenerate it without opening the GUI with `cargo run --release -- --export-glyph-atlas`.
