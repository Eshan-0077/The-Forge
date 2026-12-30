# TerraForge — 3D Minecraft Terrain Sculptor & 1-Click Web Asset Studio

**TerraForge** is a standalone, hardware-accelerated Rust desktop application designed as a next-generation alternative to WorldPainter for **Minecraft Java Edition 1.20.4 – 1.21+**.

## Why TerraForge Beats WorldPainter

- **Real-Time 3D Sculpting & Painting Viewport** — Sculpt mountains, carve rivers, paint blocks/biomes, and scatter 3D objects directly in an interactive OpenGL 3.3 3D viewport with dynamic sunlight, animated water, live projected 3D brush rings, and 16×16 chunk grid overlay (plus a 1-click Top-Down 2D camera preset).
- **1-Click Web Asset Hub** — Source assets directly from the web without leaving the app:
  - **Live Real-World Earth Elevation (DEM)**: Pull real satellite elevation from AWS Open Data Mapzen Terrarium tiles for iconic landmarks (Mount Fuji, Grand Canyon, Matterhorn, Yosemite, Mount Everest, Santorini, Geirangerfjord, Kauai) or **search any mountain, island, or valley on Earth** via OpenStreetMap and import it as a full Minecraft world or 3D Stamp Brush in 1 click.
  - **Live GitHub Schematic & Asset Pack Scanner**: Search public GitHub repositories for `.schem`, `.schematic`, `.bo2`, `.zip` packs, and heightmap brushes, inspect their contents, and 1-click import them directly onto your 3D Object Scatter Brush.
  - **Universal 1-Click URL Importer**: Paste any link (GitHub `blob` URLs are automatically converted to raw downloads) to import `.schem` (Sponge v2/v3), legacy `.schematic`, `.bo2`, `.png`/`.jpg`/`.webp` brushes/heightmaps, `.json` palettes, or `.zip` packs with automatic local disk caching.
  - **Curated Biome & Material Palettes**: Switch the entire look of your world (Alpine Peaks, Volcanic Caldera, Red Rock Canyons, Cherry Blossom Valley, Tropical Archipelago) in 1 click.
- **Rule-Based Auto-Texturing Engine** — Automatic block & biome assignment driven by **altitude**, **slope angle (°)**, **ridge/valley curvature**, **water depth**, and **organic noise masks**, with weighted block mixes (e.g., 52% stone + 28% andesite + 12% tuff + 8% cobblestone) rendered live in 3D and exported identically to Minecraft.
- **Physical Hydraulic & Thermal Erosion** — Carve natural rain gullies, river networks, and talus scree slopes globally or right under your 3D brush.
- **Multithreaded Minecraft Java 1.20.4 / 1.21+ Export** — Export directly to `%APPDATA%\.minecraft\saves\<WorldName>` on Windows, any folder, a playable `.zip` archive (full Anvil `.mca` chunks + `level.dat` + heightmaps + biomes + stamped 3D schematics), WorldEdit/FAWE **Sponge Schematic (`.schem`)**, or grayscale `.png` heightmap.

---

## Building & Running on Windows

1. Install Rust via [rustup.rs](https://rustup.rs) (select the default `x86_64-pc-windows-msvc` toolchain).
2. Open PowerShell in the `terraforge` directory and run:

```powershell
# Run immediately in release mode (recommended for 60 FPS sculpting & fast chunk export)
cargo run --release

# Or build a standalone distributable TerraForge.exe + ZIP bundle:
.\build-windows.ps1
```

### Headless CLI Demo Export

You can also generate and export a sample Minecraft Java 1.21.1 world + `.schem` from the command line:

```powershell
cargo run --release -- --export-demo ./demo_output
```

---

## Controls

| Input | Action |
|---|---|
| `Left Click / Drag` | Sculpt, paint, stamp brush, or scatter 3D objects |
| `Shift + Left Drag` | Invert tool (Lower terrain, erase painted blocks back to auto-texture, erase placed 3D objects) |
| `Right Drag` or `Alt + Left Drag` | Orbit 3D camera |
| `Middle Drag` or `Shift + Right Drag` | Pan camera |
| `Scroll Wheel` | Zoom camera |
| `[` / `]` | Decrease / Increase brush radius |
| `Ctrl + Z` / `Ctrl + Y` | Undo / Redo |
