# The Forge — Assisted 3D Minecraft World & Voxel Studio

**The Forge** is a standalone, hardware-accelerated Rust desktop studio combining assisted, non-destructive Minecraft world creation with Blender-style 3D voxel model editing — rendered natively with crisp cubic Minecraft blocks and real Minecraft textures for **Minecraft Java Edition 1.20.4 – 1.21+**.

## Key Features

- **Assisted Non-Destructive Layer Stack & Live 3D Ghost Previews**
  - Stack, toggle visibility, reorder, adjust strength, tune live parametric sliders, or flatten world layers cleanly — with full Undo/Redo (`Ctrl+Z`/`Ctrl+Y`) and `.forge` project saving.
  - Translucent **3D Ghost Previews** display splines, rivers, bridges, feathered build pads, and architectural silhouettes in real time before committing.
  - Includes starter templates (**Flat Grass Y=64 + Auto-Ocean**, **Alpine Valley**, **Terraced Coastline**, **Fantasy Highlands**, **Alpine Mountains**, **Volcanic Island**, **Canyon Mesas**) and a non-destructive **Auto-Polish** pass that smooths artifacts and scatters natural rocks and biome foliage.
  - Minimal bottom **Contextual Control Hint Bar** adapts live to the active tool.
- **Interactive Tension Spline Engine — Rivers, Paths & Auto-Bridges**
  - Click to place waypoints, drag control points to move, drag curve segments to bend, scroll while hovering a control point to tune bend sharpness (`tension`), and press `Enter` to commit as a live layer.
  - **Spline-Carved Rivers**: Click source-to-mouth with `Width`, `Depth`, `Bank Feather`, and `Water Recess` sliders to carve downhill channels with natural banks, gravel/sand/clay beds, water fill, and `minecraft:river` biome.
  - **Context-Aware Pathmaker**: Widths `1–9`, automatic cliff/tree obstacle routing, winding mountain switchbacks, directional stairs (`*_stairs`) & slabs on slopes, weathered block palettes, roadside props with a **Shuffle** seed button, and 4 automatic bridge styles (**Arched Stone**, **Timber Planks**, **Garden Bridge**, **Stepping Stones**).
- **Parametric World Layers, 3D SDF Landforms & Site Flattening Pads**
  - **Contour-Following Fields & Terraces**: `Rice Terraces %`, `Wheat Fields %`, and `Flowers %` sliders that step hillsides into water-filled paddy terraces, sweep golden farmland across gentle slopes, and paint drifting wildflower meadows.
  - **3D SDF Macro Geological Landforms**: `Outcrops`, `Monoliths`, `Overhanging Cliffs`, and `Natural Arches` generated via true 3D signed distance fields with real open air beneath arches and cliff overhangs.
  - **Parametric Site Flattening Pads**: Circular or square build plateaus with `Radius`, `Auto-Y` local elevation snapping, and smooth cosine-feathered edge transitions.
- **Drag-and-Drop Asset & Grove Library (`.schem` / `.bp` / `.bo2`)**
  - Drag and drop `.schem`, `.schematic`, `.bp`, `.bo2`, `.obj`, `.glb`, `.stl`, or `.png` files directly onto the window.
  - Grouped by category (**Oak**, **Spruce**, **Birch**, **Cherry**, **Rocks**, **Custom**) with interactive rotating **3D isometric voxel previews**, height/footprint readouts, and a non-destructive **Grove Scatter** layer.
- **Architectural Massing Brush & Style-Driven Detail Solver**
  - Paint coarse 3D building silhouettes (`Floor / Room`, `Covered Porch`, `Pitched Roof`, `Entrance Stairs`, `Watch Tower`) with `Auto-Y` terrain snapping and multi-story stacking.
  - Style presets (**Medieval Timber & Plaster**, **Alpine Spruce Chalet**, **Fortified Stone Keep**) automatically generate grounded stone plinths, corner timber framing, framed windows with shutters, entrance doors, lanterns, chimneys, and overhanging pitched roofs — plus **Convert to Editable 3D Object** for `Tab` block-by-block fine-tuning.
- **Authentic Cubic Minecraft Voxel Viewport, Biomes & Blender-Style 3D Model Editor**
  - Crisp `1×1×1` face-culled `16×16` chunks with corner Ambient Occlusion, translucent water, built-in 16×16 pixel atlas, and automatic vanilla texture loading from installed `.minecraft/versions/*/*.jar` (or any Resource Pack `.zip`).
  - Paint 20 Minecraft biomes with live grass/foliage/water colormaps, sky/fog shifts, and 3D weather (**Rain**, **Snow**, **Cherry Petals**).
  - Import UV-textured `.obj`/`.glb`/`.stl` 3D models, transform with `G`/`R`/`S` (`+ X/Y/Z`) or interactive 3D RGB gizmos, remap block materials, or press `Tab` for **Voxel Edit Mode**.
- **Multithreaded Minecraft Java Export**
  - Every layer, river, stair/slab path, bridge, 3D SDF arch/overhang, rice terrace, grove, and medieval building exports seamlessly into playable **Anvil `.mca` + `level.dat`** worlds, **WorldEdit/FAWE `.schem`** schematics, and `.png` heightmaps.

---

## Building & Running on Windows

1. Install Rust via [rustup.rs](https://rustup.rs) (default `x86_64-pc-windows-msvc` toolchain).
2. Open PowerShell in `The-Forge` and run:

```powershell
# Run in release mode
cargo run --release

# Or build a standalone TheForge.exe + ZIP package:
.\build-windows.ps1
```

---

## Controls

| Input | Action |
|---|---|
| `Left Click / Drag` | Sculpt terrain, paint blocks/biomes, place spline points, stamp site pads, paint building volumes, drag 3D gizmos, or edit voxels in Edit Mode |
| `Drag Segment` (River / Path) | Insert & pull a curve bend point interactively |
| `Scroll on Point` (River / Path) | Adjust spline bend sharpness (`tension`) |
| `Enter` / `Backspace` / `Esc` | Apply active spline/massing draft as a layer / Undo last point or volume / Clear draft |
| `R` (Building Massing) | Rotate active volume facing direction (North / East / South / West) |
| `Shift + Left Drag / Click` | Invert tool (Lower terrain into Ocean, erase block overrides, delete voxels in Edit Mode) |
| `G` / `R` / `S` (Object Mode) | Grab/Move, Rotate, or Scale selected 3D model live with mouse (`X` / `Y` / `Z` locks axis, `Shift` fine precision, `LMB`/`Enter` confirms, `Esc`/`RMB` cancels) |
| `Shift + D` (Object Mode) | Duplicate selected 3D model and move immediately |
| `Tab` | Toggle **Object Mode** ↔ **Voxel Edit Mode** on the selected 3D model |
| `Alt + Left Click` (Edit Mode) | Eyedropper — sample any block on the selected model |
| `Delete` (Object Mode) | Remove selected 3D model from scene |
| `Right Drag` or `Alt + Left Drag` | Orbit 3D camera |
| `Middle Drag` or `Shift + Right Drag` | Pan camera |
| `Scroll Wheel` | Zoom camera (or tune tension when hovering a spline control point) |
| `[` / `]` | Decrease / Increase brush or Site Pad radius |
| `Ctrl + Z` / `Ctrl + Y` | Undo / Redo |
