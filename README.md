# The Forge — 3D Minecraft World & Voxel Model Studio

**The Forge** is a standalone, hardware-accelerated Rust desktop application combining WorldPainter-style world sculpting with Blender-style 3D model editing — rendered natively with crisp cubic Minecraft blocks and real Minecraft textures for **Minecraft Java Edition 1.20.4 – 1.21+**.

## Key Features

- **Authentic Cubic Minecraft Voxel Viewport & Textures**
  - Renders true `1×1×1` face-culled Minecraft blocks in `16×16` chunks with Minecraft-style corner Ambient Occlusion, per-face top/side/bottom textures (grass overhangs, log rings, cobblestone mortar, bricks), and translucent blocky water.
  - Ships with a crisp `GL_NEAREST` 16×16 pixel-art atlas and **automatically loads authentic vanilla textures** from your installed `%APPDATA%\.minecraft\versions\*\*.jar` — or load any Resource Pack `.zip` live from **Textures**.
- **WorldPainter-Style Flat Y=64 Startup & Auto-Ocean**
  - Starts on a clean **Flat Grass World at `Y = 64`** with **Auto-Ocean** enabled (`Y = 62` by default) — lowering terrain below sea level automatically fills it with ocean water and sandy/gravel seabed.
  - Configure world size (`128×128`, `256×256`, `512×512`), sea level, auto-ocean toggle, starting biome, and terrain templates from **New World**.
- **Smart Winding Path & Bridge Maker**
  - Click waypoints across the 3D terrain to preview and build natural roads using curated community-inspired palettes (*Medieval Cobblestone*, *Countryside Dirt Road*, *Royal Stone Brick Causeway*, *Desert Sandstone*, *Woodland Boardwalk*, *Deepslate Alpine*).
  - **Automatic Mountain Switchbacks**: Steep climbs automatically bend into S-curve winding switchbacks with stone retaining walls.
  - **Automatic Bridges**: Water crossings and steep ravines automatically generate parabolic arched bridges (*Stone Arch*, *Timber Truss*, *Deepslate Viaduct*, *Sandstone Bridge*) with parapets, lanterns, and support piers down to the seabed.
- **Atmospheric Minecraft Biome Brush**
  - Paint 20 Minecraft biomes (*Plains, Meadow, Forest, Taiga, Snowy Peaks, Cherry Grove, Desert, Badlands, Jungle, Swamp, Warm Ocean, Dark Forest*, etc.) with live biome grass/foliage/water colormaps, dynamic sky & horizon fog, and 3D weather previews (**Rain**, **Snow**, **Cherry Petals**).
- **Blender-Style 3D Model & Schematic Studio (Object Mode + Edit Mode)**
  - Import **`.obj` (+ `.mtl`)**, **`.glb` / `.gltf`**, **`.stl`**, **`.schem`**, **`.schematic`**, and **`.bo2`** files from disk or the web, automatically voxelized into matching Minecraft blocks.
  - **Object Mode**: Manage placed models in the **Scene Outliner**, move/rotate (Pitch/Yaw/Roll)/scale (`0.1×`–`10×`)/mirror them non-destructively with a 3D RGB Transform Gizmo, remap block materials live, or bake them into terrain.
  - **Edit Mode (`Tab`)**: Directly **Add**, **Carve/Delete**, **Repaint**, or **Flood-Replace** individual Minecraft blocks on any selected 3D model right inside the world (with optional X-Mirror Symmetry and Eyedropper).
- **Multithreaded Minecraft Java Export**
  - Export playable **Anvil `.mca` + `level.dat`** worlds directly into `%APPDATA%\.minecraft\saves`, a folder, or a `.zip` archive, plus **WorldEdit/FAWE `.schem`** schematics and `.png` heightmaps.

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
| `Left Click / Drag` | Sculpt terrain, paint blocks/biomes, place path waypoints, drag 3D gizmo arrows/rings, select/place 3D models, or edit voxels in Edit Mode |
| `Shift + Left Drag / Click` | Invert tool (Lower terrain into Ocean, erase block overrides, delete voxels in Edit Mode) |
| `G` / `R` / `S` (Object Mode) | Grab/Move, Rotate, or Scale selected 3D model live with mouse (`X` / `Y` / `Z` locks axis, `Shift` fine precision, `LMB`/`Enter` confirms, `Esc`/`RMB` cancels) |
| `Shift + D` (Object Mode) | Duplicate selected 3D model and move immediately |
| `Tab` | Toggle **Object Mode** ↔ **Voxel Edit Mode** on the selected 3D model |
| `Alt + Left Click` (Edit Mode) | Eyedropper — sample any block on the selected model |
| `Delete` (Object Mode) | Remove selected 3D model from scene |
| `Right Drag` or `Alt + Left Drag` | Orbit 3D camera |
| `Middle Drag` or `Shift + Right Drag` | Pan camera |
| `Scroll Wheel` | Zoom camera |
| `[` / `]` | Decrease / Increase brush radius |
| `Ctrl + Z` / `Ctrl + Y` | Undo / Redo |
