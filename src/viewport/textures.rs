use crate::world::blocks::block_color;
use image::imageops::FilterType;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Atlas grid dimensions: 16x16 tiles (256 slots), each 16x16 pixels = 256x256 RGBA texture.
pub const ATLAS_TILES: usize = 16;
pub const TILE_SIZE: usize = 16;
pub const ATLAS_PX: usize = ATLAS_TILES * TILE_SIZE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TintKind {
    None,
    GrassBiome,
    FoliageBiome,
    WaterBiome,
}

#[derive(Debug, Clone, Copy)]
pub struct BlockFaceMapping {
    pub top: u16,
    pub side: u16,
    pub bottom: u16,
    pub tint_top: TintKind,
    pub tint_side: TintKind,
    pub is_liquid: bool,
}

/// Complete Minecraft 16x16 pixel-art texture atlas, supporting both crisp built-in textures
/// and loading real vanilla Minecraft `.jar` or custom Resource Pack `.zip` textures!
pub struct MinecraftTextureAtlas {
    pub rgba: Vec<u8>,
    pub source_label: String,
    pub tile_names: Vec<String>,
    name_to_slot: HashMap<String, u16>,
    block_mappings: HashMap<String, BlockFaceMapping>,
    pub revision: u64,
}

impl MinecraftTextureAtlas {
    /// Create the atlas populated with crisp built-in 16x16 Minecraft-style pixel art.
    pub fn new_builtin() -> Self {
        let mut atlas = Self {
            rgba: vec![255u8; ATLAS_PX * ATLAS_PX * 4],
            source_label: "Built-in 16x16 Pixel Atlas".to_string(),
            tile_names: Vec::new(),
            name_to_slot: HashMap::new(),
            block_mappings: HashMap::new(),
            revision: 1,
        };
        atlas.build_builtin_tiles();
        atlas.register_block_mappings();
        atlas
    }

    /// Auto-detect installed Minecraft client `.jar` on Windows/macOS/Linux and load real vanilla textures!
    pub fn try_load_installed_minecraft(&mut self) -> Result<usize, String> {
        let jars = detect_minecraft_version_jars();
        if let Some(jar_path) = jars.first() {
            self.load_from_zip_or_jar(jar_path)
        } else {
            Err("No local Minecraft .minecraft/versions/*.jar found. Use 'Load Texture Pack' to pick any Minecraft .jar or resource pack .zip.".into())
        }
    }

    /// Restore the crisp built-in 16×16 procedural Minecraft pixel-art atlas.
    pub fn reset_to_builtin(&mut self) {
        self.rgba.fill(255);
        self.build_builtin_tiles();
        self.source_label = "Built-in 16x16 Pixel Atlas".to_string();
        self.revision += 1;
    }

    /// Load a Minecraft Resource Pack from either a `.zip`/`.jar` archive or an unzipped folder.
    pub fn load_resource_pack(&mut self, path: &Path) -> Result<usize, String> {
        if path.is_dir() {
            self.load_from_directory(path)
        } else {
            self.load_from_zip_or_jar(path)
        }
    }

    /// Extract a single 16×16 RGBA tile (1024 bytes) by tile name for UI texture previews.
    pub fn extract_tile_rgba(&self, tile_name: &str) -> Option<Vec<u8>> {
        let &slot = self.name_to_slot.get(tile_name)?;
        let tx = (slot as usize) % ATLAS_TILES;
        let ty = (slot as usize) / ATLAS_TILES;
        let ox = tx * TILE_SIZE;
        let oy = ty * TILE_SIZE;
        let mut out = vec![0u8; TILE_SIZE * TILE_SIZE * 4];
        for y in 0..TILE_SIZE {
            let src_start = ((oy + y) * ATLAS_PX + ox) * 4;
            let dst_start = y * TILE_SIZE * 4;
            out[dst_start..dst_start + TILE_SIZE * 4]
                .copy_from_slice(&self.rgba[src_start..src_start + TILE_SIZE * 4]);
        }
        Some(out)
    }

    fn decode_tile_png(bytes: &[u8]) -> Option<Vec<u8>> {
        let img = image::load_from_memory(bytes).ok()?;
        // Animated textures (like water_still) are tall strips -> take top square frame
        let (iw, ih) = (img.width(), img.height());
        let cropped = if ih > iw {
            img.crop_imm(0, 0, iw, iw)
        } else {
            img
        };
        let resized = cropped
            .resize_exact(TILE_SIZE as u32, TILE_SIZE as u32, FilterType::Nearest)
            .to_rgba8();
        Some(resized.into_raw())
    }

    /// Load real `assets/minecraft/textures/block/*.png` from a Minecraft client `.jar` or Resource Pack `.zip`.
    /// Supports both root-level packs and packs wrapped inside a top-level folder inside the `.zip`.
    pub fn load_from_zip_or_jar(&mut self, path: &Path) -> Result<usize, String> {
        let file = File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
        let mut archive =
            ZipArchive::new(file).map_err(|e| format!("Invalid .jar/.zip archive: {e}"))?;

        let mut decoded: Vec<(u16, Vec<u8>)> = Vec::new();
        for i in 0..archive.len() {
            let mut entry = match archive.by_index(i) {
                Ok(e) => e,
                Err(_) => continue,
            };
            let normalized = entry.name().replace('\\', "/");
            let rest = normalized
                .find("assets/minecraft/textures/block/")
                .map(|idx| &normalized[idx + "assets/minecraft/textures/block/".len()..])
                .or_else(|| {
                    normalized
                        .find("assets/minecraft/textures/blocks/")
                        .map(|idx| &normalized[idx + "assets/minecraft/textures/blocks/".len()..])
                });
            if let Some(rest) = rest {
                if !rest.contains('/') {
                    if let Some(stem) = rest.strip_suffix(".png") {
                        if let Some(&slot) = self.name_to_slot.get(stem) {
                            let mut bytes = Vec::new();
                            if entry.read_to_end(&mut bytes).is_ok() {
                                if let Some(rgba) = Self::decode_tile_png(&bytes) {
                                    decoded.push((slot, rgba));
                                }
                            }
                        }
                    }
                }
            }
        }

        if decoded.is_empty() {
            return Err(
                "No matching assets/minecraft/textures/block/*.png files found inside archive."
                    .into(),
            );
        }

        // Rebuild defaults first so leftover tiles from any previous pack do not bleed through
        self.rgba.fill(255);
        self.build_builtin_tiles();
        let loaded = decoded.len();
        for (slot, rgba) in decoded {
            self.blit_tile(slot, &rgba);
        }

        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Resource Pack");
        self.source_label = format!("Resource Pack: {fname} ({loaded} textures)");
        self.revision += 1;
        Ok(loaded)
    }

    /// Load an unzipped Minecraft Resource Pack folder directly (supports root pack folder or `block/` folder).
    pub fn load_from_directory(&mut self, dir: &Path) -> Result<usize, String> {
        let candidates = [
            dir.join("assets").join("minecraft").join("textures").join("block"),
            dir.join("assets").join("minecraft").join("textures").join("blocks"),
            dir.to_path_buf(),
        ];
        let mut block_dir = candidates.into_iter().find(|p| p.is_dir());

        // Also check one level down if user selected a wrapper directory containing the pack folder
        if block_dir.as_deref() == Some(dir) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let sub = entry.path();
                    if sub.is_dir() {
                        let nested = sub.join("assets").join("minecraft").join("textures").join("block");
                        if nested.is_dir() {
                            block_dir = Some(nested);
                            break;
                        }
                    }
                }
            }
        }

        let block_dir = block_dir.ok_or_else(|| {
            format!(
                "Could not find assets/minecraft/textures/block/ inside {}",
                dir.display()
            )
        })?;

        let entries = std::fs::read_dir(&block_dir)
            .map_err(|e| format!("Failed to read {}: {e}", block_dir.display()))?;
        let mut decoded: Vec<(u16, Vec<u8>)> = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if let Some(&slot) = self.name_to_slot.get(stem) {
                        if let Ok(bytes) = std::fs::read(&p) {
                            if let Some(rgba) = Self::decode_tile_png(&bytes) {
                                decoded.push((slot, rgba));
                            }
                        }
                    }
                }
            }
        }

        if decoded.is_empty() {
            return Err(format!(
                "No matching Minecraft block .png files found in {}",
                block_dir.display()
            ));
        }

        self.rgba.fill(255);
        self.build_builtin_tiles();
        let loaded = decoded.len();
        for (slot, rgba) in decoded {
            self.blit_tile(slot, &rgba);
        }

        let fname = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom Pack");
        self.source_label = format!("Resource Pack: {fname} ({loaded} textures)");
        self.revision += 1;
        Ok(loaded)
    }

    pub fn lookup_block(&self, raw_id: &str) -> BlockFaceMapping {
        let base = raw_id.split('[').next().unwrap_or(raw_id);
        let short = base.strip_prefix("minecraft:").unwrap_or(base);
        if let Some(&m) = self.block_mappings.get(short) {
            return m;
        }
        // Fallback: try direct tile name match or neutral stone slot
        let slot = self
            .name_to_slot
            .get(short)
            .copied()
            .unwrap_or_else(|| self.slot("stone"));
        BlockFaceMapping {
            top: slot,
            side: slot,
            bottom: slot,
            tint_top: TintKind::None,
            tint_side: TintKind::None,
            is_liquid: short == "water" || short == "lava",
        }
    }

    /// Return UV `(u0, v0, u1, v1)` inset slightly to avoid bleeding at tile edges.
    #[inline]
    pub fn tile_uv(slot: u16) -> [f32; 4] {
        let tx = (slot as usize) % ATLAS_TILES;
        let ty = (slot as usize) / ATLAS_TILES;
        let step = 1.0 / ATLAS_TILES as f32;
        let pad = 0.0008;
        let u0 = tx as f32 * step + pad;
        let v0 = ty as f32 * step + pad;
        let u1 = (tx + 1) as f32 * step - pad;
        let v1 = (ty + 1) as f32 * step - pad;
        [u0, v0, u1, v1]
    }

    fn alloc_tile(&mut self, name: &str) -> u16 {
        if let Some(&s) = self.name_to_slot.get(name) {
            return s;
        }
        let slot = self.tile_names.len() as u16;
        self.tile_names.push(name.to_string());
        self.name_to_slot.insert(name.to_string(), slot);
        slot
    }

    fn slot(&self, name: &str) -> u16 {
        self.name_to_slot.get(name).copied().unwrap_or(0)
    }

    fn blit_tile(&mut self, slot: u16, pixels_rgba: &[u8]) {
        let tx = (slot as usize) % ATLAS_TILES;
        let ty = (slot as usize) / ATLAS_TILES;
        let ox = tx * TILE_SIZE;
        let oy = ty * TILE_SIZE;
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let src = (y * TILE_SIZE + x) * 4;
                let dst = ((oy + y) * ATLAS_PX + (ox + x)) * 4;
                self.rgba[dst..dst + 4].copy_from_slice(&pixels_rgba[src..src + 4]);
            }
        }
    }

    fn put_procedural_tile(&mut self, name: &str, f: impl Fn(usize, usize) -> [u8; 4]) -> u16 {
        let slot = self.alloc_tile(name);
        let mut buf = [0u8; TILE_SIZE * TILE_SIZE * 4];
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let c = f(x, y);
                let i = (y * TILE_SIZE + x) * 4;
                buf[i..i + 4].copy_from_slice(&c);
            }
        }
        self.blit_tile(slot, &buf);
        slot
    }

    fn build_builtin_tiles(&mut self) {
        // Classic Minecraft-inspired 16x16 pixel art patterns!
        // Note: `grass_block_top` and `oak_leaves` are grayscale so the shader applies real biome tints!

        // Grass top (grayscale mottled blades for authentic biome tinting)
        self.put_procedural_tile("grass_block_top", |x, y| {
            let n = px_hash(x, y, 11);
            let v = (176i32 + (n % 48) as i32 - 20).clamp(130, 230) as u8;
            [v, v, v, 255]
        });

        // Dirt
        self.put_procedural_tile("dirt", |x, y| {
            let n = px_hash(x, y, 23);
            let pebble = (n % 17 == 0) as i32 * 22;
            let d = (n % 26) as i32 - 13;
            [
                (134 + d + pebble).clamp(70, 185) as u8,
                (96 + d + pebble / 2).clamp(50, 145) as u8,
                (67 + d / 2).clamp(35, 110) as u8,
                255,
            ]
        });

        // Grass block side (jagged green grass top edge overhanging brown dirt!)
        self.put_procedural_tile("grass_block_side", |x, y| {
            let overhang = 3 + (px_hash(x, 0, 31) % 3) as usize;
            let n = px_hash(x, y, 37);
            if y < overhang {
                let d = (n % 26) as i32 - 13;
                [
                    (116 + d).clamp(60, 165) as u8,
                    (168 + d).clamp(110, 210) as u8,
                    (74 + d / 2).clamp(40, 115) as u8,
                    255,
                ]
            } else {
                let d = (n % 26) as i32 - 13;
                [
                    (134 + d).clamp(70, 180) as u8,
                    (96 + d).clamp(50, 140) as u8,
                    (67 + d / 2).clamp(35, 105) as u8,
                    255,
                ]
            }
        });

        // Dirt path top & side
        self.put_procedural_tile("dirt_path_top", |x, y| {
            let n = px_hash(x, y, 41);
            let d = (n % 24) as i32 - 12;
            [
                (156 + d).clamp(100, 195) as u8,
                (130 + d).clamp(85, 170) as u8,
                (76 + d / 2).clamp(48, 110) as u8,
                255,
            ]
        });
        self.put_procedural_tile("dirt_path_side", |x, y| {
            let n = px_hash(x, y, 43);
            let d = (n % 20) as i32 - 10;
            if y < 3 {
                [(154 + d) as u8, (128 + d) as u8, (74 + d / 2) as u8, 255]
            } else {
                [(134 + d) as u8, (96 + d) as u8, (67 + d / 2) as u8, 255]
            }
        });

        // Coarse dirt / Podzol / Moss / Mud / Clay / Mycelium
        self.put_noise_tile("coarse_dirt", [118, 84, 58], 22, 47);
        self.put_noise_tile("rooted_dirt", [138, 99, 72], 24, 51);
        self.put_noise_tile("podzol_top", [108, 72, 38], 26, 53);
        self.put_noise_tile("moss_block", [92, 128, 48], 24, 59);
        self.put_noise_tile("mud", [60, 56, 62], 14, 61);
        self.put_noise_tile("packed_mud", [142, 106, 79], 20, 63);
        self.put_noise_tile("clay", [160, 166, 179], 16, 67);
        self.put_noise_tile("mycelium_top", [114, 100, 108], 20, 71);

        // Sand / Red Sand / Sandstone / Gravel / Soul Sand
        self.put_noise_tile("sand", [220, 207, 162], 18, 73);
        self.put_noise_tile("red_sand", [190, 102, 33], 22, 79);
        self.put_noise_tile("gravel", [132, 128, 127], 36, 83);
        self.put_noise_tile("soul_sand", [82, 62, 50], 20, 89);

        self.put_procedural_tile("sandstone_top", |x, y| {
            let n = px_hash(x, y, 97);
            let d = (n % 16) as i32 - 8;
            [(222 + d) as u8, (210 + d) as u8, (166 + d) as u8, 255]
        });
        self.put_procedural_tile("sandstone", |x, y| {
            let band = if y < 3 { 12 } else if y == 3 || y == 11 { -14 } else { 0 };
            let d = (px_hash(x, y, 101) % 16) as i32 - 8 + band;
            [
                (216 + d).clamp(150, 242) as u8,
                (202 + d).clamp(140, 232) as u8,
                (154 + d).clamp(100, 195) as u8,
                255,
            ]
        });
        self.put_procedural_tile("red_sandstone", |x, y| {
            let band = if y < 3 { 12 } else if y == 3 || y == 11 { -16 } else { 0 };
            let d = (px_hash(x, y, 103) % 18) as i32 - 9 + band;
            [
                (182 + d).clamp(110, 220) as u8,
                (96 + d).clamp(55, 140) as u8,
                (32 + d / 2).clamp(16, 70) as u8,
                255,
            ]
        });

        // Stone family (horizontal subtle rock grain + cracks)
        self.put_procedural_tile("stone", |x, y| {
            let n = px_hash(x / 2, y, 107);
            let fine = px_hash(x, y, 109);
            let d = (n % 22) as i32 - 11 + (fine % 10) as i32 - 5;
            let v = (126 + d).clamp(85, 165) as u8;
            [v, v, v, 255]
        });
        self.put_noise_tile("andesite", [136, 136, 138], 26, 113);
        self.put_procedural_tile("polished_andesite", |x, y| {
            let border = x == 0 || y == 0 || x == 15 || y == 15;
            let b = if border { -18 } else { 0 };
            let d = (px_hash(x, y, 115) % 12) as i32 - 6 + b;
            let v = (135 + d).clamp(80, 175) as u8;
            [v, v, v, 255]
        });
        self.put_noise_tile("diorite", [192, 192, 194], 38, 127);
        self.put_noise_tile("granite", [150, 104, 86], 28, 131);
        self.put_noise_tile("tuff", [108, 110, 102], 24, 137);
        self.put_noise_tile("calcite", [224, 225, 221], 18, 139);
        self.put_noise_tile("bedrock", [56, 56, 56], 40, 149);

        // Cobblestone & Mossy Cobblestone (blocky mortar stones!)
        self.put_cobble_tile("cobblestone", [122, 122, 122], false, 151);
        self.put_cobble_tile("mossy_cobblestone", [116, 122, 112], true, 157);
        self.put_cobble_tile("cobbled_deepslate", [76, 76, 82], false, 163);
        self.put_noise_tile("deepslate", [78, 78, 86], 20, 167);

        // Stone Bricks / Mossy / Cracked / Deepslate Bricks / Bricks / Mud Bricks
        self.put_brick_tile("stone_bricks", [124, 124, 124], [84, 84, 84], false, 173);
        self.put_brick_tile("mossy_stone_bricks", [116, 126, 104], [74, 96, 62], true, 179);
        self.put_brick_tile("cracked_stone_bricks", [118, 118, 118], [62, 62, 62], false, 181);
        self.put_brick_tile("deepslate_bricks", [72, 72, 78], [44, 44, 50], false, 191);
        self.put_brick_tile("deepslate_tiles", [56, 56, 62], [36, 36, 42], false, 193);
        self.put_brick_tile("bricks", [154, 96, 82], [192, 186, 176], false, 197);
        self.put_brick_tile("mud_bricks", [140, 106, 80], [98, 74, 54], false, 199);

        // Snow & Ice
        self.put_noise_tile("snow", [244, 250, 252], 8, 211);
        self.put_noise_tile("powder_snow", [238, 246, 248], 10, 223);
        self.put_noise_tile("packed_ice", [142, 182, 248], 16, 227);
        self.put_noise_tile("blue_ice", [116, 168, 252], 14, 229);
        self.put_noise_tile("ice", [156, 194, 252], 18, 233);

        // Volcanic
        self.put_procedural_tile("basalt_side", |x, y| {
            let streak = (px_hash(x, y / 3, 239) % 24) as i32 - 12;
            let v = (72 + streak).clamp(40, 105) as u8;
            [v, v, (v as i32 + 5).min(255) as u8, 255]
        });
        self.put_noise_tile("smooth_basalt", [68, 68, 74], 16, 241);
        self.put_noise_tile("blackstone", [44, 38, 44], 18, 251);
        self.put_noise_tile("obsidian", [22, 18, 34], 14, 257);
        self.put_noise_tile("netherrack", [98, 40, 40], 24, 263);
        self.put_procedural_tile("magma", |x, y| {
            let n = px_hash(x, y, 269);
            if n % 5 == 0 {
                [242, 152, 28, 255]
            } else if n % 3 == 0 {
                [188, 68, 18, 255]
            } else {
                [56, 26, 22, 255]
            }
        });
        self.put_procedural_tile("lava_still", |x, y| {
            let n = px_hash(x, y, 271);
            let bright = (n % 40) as i32;
            [(220 + bright / 2).min(255) as u8, (92 + bright).min(210) as u8, 18, 255]
        });

        // Logs (vertical bark side + concentric wood rings top)
        self.put_log_pair("oak_log", [108, 84, 50], [164, 134, 86], 277);
        self.put_log_pair("spruce_log", [58, 37, 18], [116, 86, 52], 281);
        self.put_log_pair("birch_log", [218, 216, 210], [192, 174, 122], 283);
        self.put_log_pair("jungle_log", [86, 68, 28], [156, 114, 72], 293);
        self.put_log_pair("cherry_log", [62, 36, 46], [224, 174, 184], 307);
        self.put_log_pair("dark_oak_log", [58, 44, 26], [88, 62, 34], 311);

        // Planks (4 horizontal wood boards with plank seams!)
        self.put_planks_tile("oak_planks", [162, 130, 78], 313);
        self.put_planks_tile("spruce_planks", [114, 84, 48], 317);
        self.put_planks_tile("birch_planks", [192, 175, 121], 331);
        self.put_planks_tile("dark_oak_planks", [66, 43, 20], 337);

        // Leaves (grayscale mottled leaves for biome tinting, plus cherry pink)
        self.put_leaves_tile("oak_leaves", [176, 176, 176], 347);
        self.put_leaves_tile("spruce_leaves", [68, 108, 72], 349);
        self.put_leaves_tile("birch_leaves", [112, 162, 78], 353);
        self.put_leaves_tile("jungle_leaves", [170, 176, 168], 359);
        self.put_leaves_tile("cherry_leaves", [244, 172, 202], 367);
        self.put_leaves_tile("azalea_leaves", [92, 138, 52], 373);

        // Water (grayscale-blue shimmer tinted by biome water color)
        self.put_procedural_tile("water_still", |x, y| {
            let wave = (((x + y * 2) % 8) as i32 - 4).abs() * 8;
            let v = (182 + wave).clamp(145, 225) as u8;
            [v, v, v, 210]
        });

        // Special glowing & ornamental blocks
        self.put_procedural_tile("lantern", |x, y| {
            let frame = x <= 2 || x >= 13 || y <= 2 || y >= 13;
            if frame {
                [56, 62, 70, 255]
            } else {
                let d = (px_hash(x, y, 379) % 24) as i32 - 12;
                [252, (206 + d).clamp(160, 245) as u8, (92 + d).clamp(40, 150) as u8, 255]
            }
        });
        self.put_noise_tile("glowstone", [232, 194, 114], 34, 383);
        self.put_noise_tile("sea_lantern", [176, 206, 198], 24, 389);
        self.put_noise_tile("amethyst_block", [142, 98, 204], 28, 397);
        self.put_noise_tile("prismarine", [99, 158, 152], 26, 401);
        self.put_procedural_tile("glass", |x, y| {
            let border = x == 0 || y == 0 || x == 15 || y == 15 || (x == y && x > 2 && x < 7);
            if border {
                [225, 242, 248, 220]
            } else {
                [175, 212, 228, 95]
            }
        });
        self.put_noise_tile("iron_block", [220, 220, 222], 12, 409);
        self.put_noise_tile("gold_block", [246, 208, 62], 16, 419);
        self.put_noise_tile("copper_block", [192, 108, 80], 18, 421);
        self.put_noise_tile("quartz_block_side", [235, 229, 222], 10, 431);
        self.put_noise_tile("red_mushroom_block", [200, 48, 46], 28, 433);
        self.put_noise_tile("brown_mushroom_block", [149, 111, 81], 20, 439);
        self.put_noise_tile("mushroom_stem", [203, 196, 185], 16, 443);

        // Terracotta & Concrete & Wool (auto-generated from block_color with subtle pixel texture)
        let extra_textured = [
            "terracotta",
            "red_terracotta",
            "orange_terracotta",
            "yellow_terracotta",
            "brown_terracotta",
            "white_terracotta",
            "light_gray_terracotta",
            "white_concrete",
            "light_gray_concrete",
            "gray_concrete",
            "black_concrete",
            "brown_concrete",
            "red_concrete",
            "orange_concrete",
            "yellow_concrete",
            "lime_concrete",
            "green_concrete",
            "cyan_concrete",
            "light_blue_concrete",
            "blue_concrete",
            "purple_concrete",
            "magenta_concrete",
            "pink_concrete",
            "white_wool",
            "red_wool",
            "blue_wool",
            "green_wool",
            "yellow_wool",
        ];
        for (i, &name) in extra_textured.iter().enumerate() {
            let c = block_color(&format!("minecraft:{name}"));
            let amp = if name.contains("wool") { 20 } else { 10 };
            self.put_noise_tile(
                name,
                [
                    (c[0] * 255.0) as u8,
                    (c[1] * 255.0) as u8,
                    (c[2] * 255.0) as u8,
                ],
                amp,
                500 + i * 13,
            );
        }

        // Farmland (moist dark tilled furrows)
        self.put_procedural_tile("farmland_moist", |x, y| {
            let furrow = if y % 4 == 0 { -22 } else if y % 4 == 2 { 8 } else { 0 };
            let d = (px_hash(x, y, 701) % 14) as i32 - 7 + furrow;
            [
                (82 + d).clamp(38, 125) as u8,
                (52 + d).clamp(24, 92) as u8,
                (34 + d / 2).clamp(16, 68) as u8,
                255,
            ]
        });

        // Golden ripe wheat stalks
        self.put_procedural_tile("wheat", |x, y| {
            let stalk = (x % 3 == 1) || (x % 4 == 0 && y > 3);
            let n = px_hash(x, y, 709);
            if stalk {
                let d = (n % 24) as i32 - 12;
                let tip = if y < 5 { 18 } else { 0 };
                [
                    (214 + d + tip).clamp(150, 248) as u8,
                    (178 + d + tip / 2).clamp(120, 224) as u8,
                    (58 + d / 2).clamp(28, 100) as u8,
                    255,
                ]
            } else {
                let d = (n % 16) as i32 - 8;
                [
                    (148 + d).clamp(90, 190) as u8,
                    (132 + d).clamp(80, 175) as u8,
                    (46 + d / 2).clamp(20, 80) as u8,
                    255,
                ]
            }
        });

        // Meadow flower tiles (vibrant blooms over lush meadow greenery)
        let mut put_flower = |name: &str, petal: [u8; 3], seed: usize| {
            self.put_procedural_tile(name, |x, y| {
                let n = px_hash(x, y, seed);
                let cx = (x as i32 - 7).abs() + (y as i32 - 6).abs();
                let cx2 = (x as i32 - 11).abs() + (y as i32 - 10).abs();
                let cx3 = (x as i32 - 4).abs() + (y as i32 - 11).abs();
                if cx <= 2 || cx2 <= 2 || cx3 <= 1 {
                    let d = (n % 18) as i32 - 9;
                    [
                        (petal[0] as i32 + d).clamp(0, 255) as u8,
                        (petal[1] as i32 + d).clamp(0, 255) as u8,
                        (petal[2] as i32 + d).clamp(0, 255) as u8,
                        255,
                    ]
                } else {
                    let d = (n % 22) as i32 - 11;
                    [
                        (82 + d).clamp(40, 130) as u8,
                        (142 + d).clamp(90, 190) as u8,
                        (56 + d / 2).clamp(30, 95) as u8,
                        255,
                    ]
                }
            });
        };
        put_flower("poppy", [228, 42, 42], 719);
        put_flower("dandelion", [246, 218, 48], 727);
        put_flower("cornflower", [66, 118, 236], 733);
        put_flower("oxeye_daisy", [244, 244, 236], 739);
        put_flower("azure_bluet", [224, 236, 246], 743);

        // Spruce trapdoor / timber shutter
        self.put_procedural_tile("spruce_trapdoor", |x, y| {
            let border = x < 2 || x > 13 || y < 2 || y > 13 || x == 7 || x == 8;
            let iron = (x == 3 || x == 12) && (y == 3 || y == 12);
            if iron {
                [64, 66, 70, 255]
            } else {
                let d = (px_hash(x, y, 751) % 14) as i32 - 7 + if border { -18 } else { 4 };
                [
                    (104 + d).clamp(45, 145) as u8,
                    (74 + d).clamp(30, 110) as u8,
                    (42 + d / 2).clamp(18, 70) as u8,
                    255,
                ]
            }
        });
    }

    fn put_noise_tile(&mut self, name: &str, base: [u8; 3], amp: i32, seed: usize) {
        self.put_procedural_tile(name, |x, y| {
            let d = (px_hash(x, y, seed) % (amp as usize * 2 + 1)) as i32 - amp;
            [
                (base[0] as i32 + d).clamp(0, 255) as u8,
                (base[1] as i32 + d).clamp(0, 255) as u8,
                (base[2] as i32 + d).clamp(0, 255) as u8,
                255,
            ]
        });
    }

    fn put_cobble_tile(&mut self, name: &str, base: [u8; 3], mossy: bool, seed: usize) {
        self.put_procedural_tile(name, |x, y| {
            let cell_x = (x + (y / 4) * 3) % 6;
            let cell_y = y % 4;
            let mortar = cell_x == 0 || cell_y == 0;
            let n = px_hash(x, y, seed);
            if mortar {
                if mossy && n % 2 == 0 {
                    [62, 108, 48, 255]
                } else {
                    [
                        (base[0] as i32 - 36).clamp(15, 255) as u8,
                        (base[1] as i32 - 36).clamp(15, 255) as u8,
                        (base[2] as i32 - 36).clamp(15, 255) as u8,
                        255,
                    ]
                }
            } else {
                let d = (n % 26) as i32 - 13;
                if mossy && n % 7 == 0 {
                    [78, 126, 56, 255]
                } else {
                    [
                        (base[0] as i32 + d).clamp(0, 255) as u8,
                        (base[1] as i32 + d).clamp(0, 255) as u8,
                        (base[2] as i32 + d).clamp(0, 255) as u8,
                        255,
                    ]
                }
            }
        });
    }

    fn put_brick_tile(
        &mut self,
        name: &str,
        base: [u8; 3],
        mortar: [u8; 3],
        mossy: bool,
        seed: usize,
    ) {
        self.put_procedural_tile(name, |x, y| {
            let row = y / 4;
            let offset = if row % 2 == 0 { 0 } else { 4 };
            let is_mortar = y % 4 == 0 || (x + offset) % 8 == 0;
            let n = px_hash(x, y, seed);
            if is_mortar {
                [mortar[0], mortar[1], mortar[2], 255]
            } else if mossy && n % 6 == 0 {
                [76, 120, 56, 255]
            } else {
                let d = (n % 18) as i32 - 9;
                [
                    (base[0] as i32 + d).clamp(0, 255) as u8,
                    (base[1] as i32 + d).clamp(0, 255) as u8,
                    (base[2] as i32 + d).clamp(0, 255) as u8,
                    255,
                ]
            }
        });
    }

    fn put_log_pair(&mut self, name: &str, bark: [u8; 3], core: [u8; 3], seed: usize) {
        self.put_procedural_tile(name, |x, y| {
            let streak = (px_hash(x, y / 2, seed) % 24) as i32 - 12;
            let dark = if x % 4 == 0 { -14 } else { 0 };
            let d = streak + dark;
            [
                (bark[0] as i32 + d).clamp(0, 255) as u8,
                (bark[1] as i32 + d).clamp(0, 255) as u8,
                (bark[2] as i32 + d).clamp(0, 255) as u8,
                255,
            ]
        });
        let top_name = format!("{name}_top");
        self.put_procedural_tile(&top_name, |x, y| {
            let edge = x == 0 || y == 0 || x == 15 || y == 15;
            if edge {
                [bark[0], bark[1], bark[2], 255]
            } else {
                let dx = (x as i32 - 7).abs();
                let dy = (y as i32 - 7).abs();
                let ring = if dx.max(dy) % 2 == 0 { -12 } else { 6 };
                [
                    (core[0] as i32 + ring).clamp(0, 255) as u8,
                    (core[1] as i32 + ring).clamp(0, 255) as u8,
                    (core[2] as i32 + ring).clamp(0, 255) as u8,
                    255,
                ]
            }
        });
    }

    fn put_planks_tile(&mut self, name: &str, base: [u8; 3], seed: usize) {
        self.put_procedural_tile(name, |x, y| {
            let seam = y % 4 == 0 || (x == ((y / 4) * 5 + 3) % 16);
            let s = if seam { -26 } else { 0 };
            let d = (px_hash(x / 2, y, seed) % 16) as i32 - 8 + s;
            [
                (base[0] as i32 + d).clamp(0, 255) as u8,
                (base[1] as i32 + d).clamp(0, 255) as u8,
                (base[2] as i32 + d).clamp(0, 255) as u8,
                255,
            ]
        });
    }

    fn put_leaves_tile(&mut self, name: &str, base: [u8; 3], seed: usize) {
        self.put_procedural_tile(name, |x, y| {
            let n = px_hash(x, y, seed);
            let d = if n % 5 == 0 {
                -45
            } else {
                (n % 34) as i32 - 14
            };
            [
                (base[0] as i32 + d).clamp(20, 255) as u8,
                (base[1] as i32 + d).clamp(20, 255) as u8,
                (base[2] as i32 + d).clamp(20, 255) as u8,
                255,
            ]
        });
    }

    fn register_block_mappings(&mut self) {
        let mut reg = |block: &str,
                       top: &str,
                       side: &str,
                       bottom: &str,
                       tint_top: TintKind,
                       tint_side: TintKind,
                       is_liquid: bool| {
            let m = BlockFaceMapping {
                top: self.slot(top),
                side: self.slot(side),
                bottom: self.slot(bottom),
                tint_top,
                tint_side,
                is_liquid,
            };
            self.block_mappings.insert(block.to_string(), m);
        };

        reg("grass_block", "grass_block_top", "grass_block_side", "dirt", TintKind::GrassBiome, TintKind::None, false);
        reg("dirt_path", "dirt_path_top", "dirt_path_side", "dirt", TintKind::None, TintKind::None, false);
        reg("podzol", "podzol_top", "dirt", "dirt", TintKind::None, TintKind::None, false);
        reg("mycelium", "mycelium_top", "dirt", "dirt", TintKind::None, TintKind::None, false);
        reg("sandstone", "sandstone_top", "sandstone", "sandstone_top", TintKind::None, TintKind::None, false);
        reg("smooth_sandstone", "sandstone_top", "sandstone_top", "sandstone_top", TintKind::None, TintKind::None, false);
        reg("sandstone_slab", "sandstone_top", "sandstone", "sandstone_top", TintKind::None, TintKind::None, false);
        reg("snow_block", "snow", "snow", "snow", TintKind::None, TintKind::None, false);
        reg("basalt", "smooth_basalt", "basalt_side", "smooth_basalt", TintKind::None, TintKind::None, false);
        reg("magma_block", "magma", "magma", "magma", TintKind::None, TintKind::None, false);
        reg("lava", "lava_still", "lava_still", "lava_still", TintKind::None, TintKind::None, true);
        reg("water", "water_still", "water_still", "water_still", TintKind::WaterBiome, TintKind::WaterBiome, true);
        reg("quartz_block", "quartz_block_side", "quartz_block_side", "quartz_block_side", TintKind::None, TintKind::None, false);

        // Logs
        for log in ["oak_log", "spruce_log", "birch_log", "jungle_log", "cherry_log", "dark_oak_log"] {
            let top = format!("{log}_top");
            reg(log, &top, log, &top, TintKind::None, TintKind::None, false);
        }

        // Leaves (biome-tinted for oak & jungle)
        reg("oak_leaves", "oak_leaves", "oak_leaves", "oak_leaves", TintKind::FoliageBiome, TintKind::FoliageBiome, false);
        reg("jungle_leaves", "jungle_leaves", "jungle_leaves", "jungle_leaves", TintKind::FoliageBiome, TintKind::FoliageBiome, false);

        // Fence/Wall/Slab/Stairs aliases -> base material textures
        reg("oak_fence", "oak_planks", "oak_planks", "oak_planks", TintKind::None, TintKind::None, false);
        reg("oak_slab", "oak_planks", "oak_planks", "oak_planks", TintKind::None, TintKind::None, false);
        reg("oak_stairs", "oak_planks", "oak_planks", "oak_planks", TintKind::None, TintKind::None, false);
        reg("spruce_fence", "spruce_planks", "spruce_planks", "spruce_planks", TintKind::None, TintKind::None, false);
        reg("spruce_slab", "spruce_planks", "spruce_planks", "spruce_planks", TintKind::None, TintKind::None, false);
        reg("spruce_stairs", "spruce_planks", "spruce_planks", "spruce_planks", TintKind::None, TintKind::None, false);
        reg("stripped_spruce_log", "spruce_log_top", "spruce_planks", "spruce_log_top", TintKind::None, TintKind::None, false);
        reg("stone_brick_wall", "stone_bricks", "stone_bricks", "stone_bricks", TintKind::None, TintKind::None, false);
        reg("stone_brick_slab", "stone_bricks", "stone_bricks", "stone_bricks", TintKind::None, TintKind::None, false);
        reg("stone_brick_stairs", "stone_bricks", "stone_bricks", "stone_bricks", TintKind::None, TintKind::None, false);
        reg("deepslate_brick_wall", "deepslate_bricks", "deepslate_bricks", "deepslate_bricks", TintKind::None, TintKind::None, false);
        reg("deepslate_brick_stairs", "deepslate_bricks", "deepslate_bricks", "deepslate_bricks", TintKind::None, TintKind::None, false);
        reg("cobbled_deepslate_slab", "cobbled_deepslate", "cobbled_deepslate", "cobbled_deepslate", TintKind::None, TintKind::None, false);
        reg("cobblestone_slab", "cobblestone", "cobblestone", "cobblestone", TintKind::None, TintKind::None, false);
        reg("cobblestone_stairs", "cobblestone", "cobblestone", "cobblestone", TintKind::None, TintKind::None, false);
        reg("cobblestone_wall", "cobblestone", "cobblestone", "cobblestone", TintKind::None, TintKind::None, false);
        reg("sandstone_stairs", "sandstone_top", "sandstone", "sandstone_top", TintKind::None, TintKind::None, false);
        reg("dark_oak_stairs", "dark_oak_planks", "dark_oak_planks", "dark_oak_planks", TintKind::None, TintKind::None, false);
        reg("dark_oak_slab", "dark_oak_planks", "dark_oak_planks", "dark_oak_planks", TintKind::None, TintKind::None, false);
        reg("dark_oak_fence", "dark_oak_planks", "dark_oak_planks", "dark_oak_planks", TintKind::None, TintKind::None, false);
        reg("deepslate_tile_stairs", "deepslate_tiles", "deepslate_tiles", "deepslate_tiles", TintKind::None, TintKind::None, false);
        reg("deepslate_tile_slab", "deepslate_tiles", "deepslate_tiles", "deepslate_tiles", TintKind::None, TintKind::None, false);
        reg("brick_stairs", "bricks", "bricks", "bricks", TintKind::None, TintKind::None, false);
        reg("stripped_oak_log", "oak_log_top", "oak_planks", "oak_log_top", TintKind::None, TintKind::None, false);
        reg("stripped_dark_oak_log", "dark_oak_log_top", "dark_oak_planks", "dark_oak_log_top", TintKind::None, TintKind::None, false);
        reg("oak_door", "oak_planks", "spruce_trapdoor", "oak_planks", TintKind::None, TintKind::None, false);
        reg("spruce_door", "spruce_planks", "spruce_trapdoor", "spruce_planks", TintKind::None, TintKind::None, false);
        reg("glass_pane", "glass", "glass", "glass", TintKind::None, TintKind::None, false);
        reg("farmland", "farmland_moist", "dirt", "dirt", TintKind::None, TintKind::None, false);
        reg("wheat", "wheat", "wheat", "wheat", TintKind::None, TintKind::None, false);
        reg("poppy", "poppy", "poppy", "poppy", TintKind::None, TintKind::None, false);
        reg("dandelion", "dandelion", "dandelion", "dandelion", TintKind::None, TintKind::None, false);
        reg("cornflower", "cornflower", "cornflower", "cornflower", TintKind::None, TintKind::None, false);
        reg("oxeye_daisy", "oxeye_daisy", "oxeye_daisy", "oxeye_daisy", TintKind::None, TintKind::None, false);
        reg("azure_bluet", "azure_bluet", "azure_bluet", "azure_bluet", TintKind::None, TintKind::None, false);
    }
}

#[inline]
fn px_hash(x: usize, y: usize, seed: usize) -> usize {
    let mut h = (x.wrapping_mul(374_761_393))
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// Detect installed Minecraft Java Edition `.jar` files in `.minecraft/versions/` (newest first).
pub fn detect_minecraft_version_jars() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(".minecraft").join("versions"));
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        roots.push(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("minecraft")
                .join("versions"),
        );
    }
    #[cfg(target_os = "linux")]
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(home).join(".minecraft").join("versions"));
    }

    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for root in roots {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if dir.is_dir() {
                    if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
                        let jar = dir.join(format!("{name}.jar"));
                        if jar.exists() {
                            let mtime = jar
                                .metadata()
                                .and_then(|m| m.modified())
                                .unwrap_or(std::time::UNIX_EPOCH);
                            found.push((mtime, jar));
                        }
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// Detect installed Minecraft Resource Packs (`.zip` archives and unzipped folders) inside `.minecraft/resourcepacks/`.
pub fn detect_minecraft_resource_packs() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(".minecraft").join("resourcepacks"));
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        roots.push(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("minecraft")
                .join("resourcepacks"),
        );
    }
    #[cfg(target_os = "linux")]
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(home).join(".minecraft").join("resourcepacks"));
    }

    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                {
                    found.push(p);
                } else if p.is_dir()
                    && (p.join("pack.mcmeta").exists()
                        || p.join("assets").join("minecraft").join("textures").exists())
                {
                    found.push(p);
                }
            }
        }
    }
    found.sort();
    found
}

