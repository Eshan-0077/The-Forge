use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Definition of a Minecraft block with its Java Edition namespaced ID and visual color.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockDef {
    pub id: String,
    pub display_name: String,
    pub category: BlockCategory,
    /// Representative sRGB color in [0.0, 1.0] for UI swatches & 3D model color-matching
    pub color: [f32; 3],
    pub is_liquid: bool,
    pub is_foliage: bool,
    pub is_transparent: bool,
    pub properties: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockCategory {
    Natural,
    Stone,
    SandAndDirt,
    SnowAndIce,
    WoodAndLeaves,
    Volcanic,
    Terracotta,
    Building,
    WoolAndConcrete,
    Special,
}

impl BlockCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Natural => "Natural",
            Self::Stone => "Stone & Cliffs",
            Self::SandAndDirt => "Sand & Soil",
            Self::SnowAndIce => "Snow & Ice",
            Self::WoodAndLeaves => "Wood & Foliage",
            Self::Volcanic => "Volcanic & Nether",
            Self::Terracotta => "Terracotta",
            Self::Building => "Building & Paths",
            Self::WoolAndConcrete => "Concrete & Wool",
            Self::Special => "Special",
        }
    }
}

fn blk(
    id: &str,
    display_name: &str,
    category: BlockCategory,
    r: u8,
    g: u8,
    b: u8,
) -> BlockDef {
    let is_liquid = id == "minecraft:water" || id == "minecraft:lava";
    let is_transparent = is_liquid || id.contains("glass") || id.contains("ice") && id == "minecraft:ice";
    BlockDef {
        id: id.to_string(),
        display_name: display_name.to_string(),
        category,
        color: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0],
        is_liquid,
        is_foliage: id.contains("leaves") || id.contains("grass") || id.contains("moss"),
        is_transparent,
        properties: Vec::new(),
    }
}

/// Complete built-in Minecraft Java 1.20.4 / 1.21+ terrain, path, bridge, and voxelization block palette.
pub fn builtin_blocks() -> &'static [BlockDef] {
    static BLOCKS: OnceLock<Vec<BlockDef>> = OnceLock::new();
    BLOCKS.get_or_init(|| {
        vec![
            // Natural ground
            blk("minecraft:grass_block", "Grass Block", BlockCategory::Natural, 121, 178, 76),
            blk("minecraft:dirt_path", "Dirt Path", BlockCategory::Natural, 148, 121, 65),
            blk("minecraft:moss_block", "Moss Block", BlockCategory::Natural, 89, 122, 46),
            blk("minecraft:podzol", "Podzol", BlockCategory::Natural, 106, 75, 42),
            blk("minecraft:mycelium", "Mycelium", BlockCategory::Natural, 114, 101, 107),
            blk("minecraft:mud", "Mud", BlockCategory::Natural, 60, 57, 61),
            blk("minecraft:packed_mud", "Packed Mud", BlockCategory::Natural, 142, 106, 79),
            blk("minecraft:clay", "Clay", BlockCategory::Natural, 160, 166, 179),
            // Soil & Sand
            blk("minecraft:dirt", "Dirt", BlockCategory::SandAndDirt, 134, 96, 67),
            blk("minecraft:coarse_dirt", "Coarse Dirt", BlockCategory::SandAndDirt, 119, 85, 59),
            blk("minecraft:rooted_dirt", "Rooted Dirt", BlockCategory::SandAndDirt, 144, 103, 76),
            blk("minecraft:sand", "Sand", BlockCategory::SandAndDirt, 219, 207, 163),
            blk("minecraft:red_sand", "Red Sand", BlockCategory::SandAndDirt, 190, 102, 33),
            blk("minecraft:sandstone", "Sandstone", BlockCategory::SandAndDirt, 216, 203, 155),
            blk("minecraft:smooth_sandstone", "Smooth Sandstone", BlockCategory::SandAndDirt, 224, 214, 170),
            blk("minecraft:red_sandstone", "Red Sandstone", BlockCategory::SandAndDirt, 181, 97, 31),
            blk("minecraft:gravel", "Gravel", BlockCategory::SandAndDirt, 131, 127, 126),
            blk("minecraft:soul_sand", "Soul Sand", BlockCategory::SandAndDirt, 81, 62, 50),
            // Stone & Cliffs
            blk("minecraft:stone", "Stone", BlockCategory::Stone, 125, 125, 125),
            blk("minecraft:andesite", "Andesite", BlockCategory::Stone, 136, 136, 137),
            blk("minecraft:polished_andesite", "Polished Andesite", BlockCategory::Stone, 132, 135, 134),
            blk("minecraft:diorite", "Diorite", BlockCategory::Stone, 188, 188, 189),
            blk("minecraft:granite", "Granite", BlockCategory::Stone, 149, 103, 85),
            blk("minecraft:cobblestone", "Cobblestone", BlockCategory::Stone, 115, 115, 115),
            blk("minecraft:mossy_cobblestone", "Mossy Cobble", BlockCategory::Stone, 104, 118, 94),
            blk("minecraft:deepslate", "Deepslate", BlockCategory::Stone, 78, 78, 84),
            blk("minecraft:cobbled_deepslate", "Cobbled Deepslate", BlockCategory::Stone, 74, 74, 80),
            blk("minecraft:tuff", "Tuff", BlockCategory::Stone, 108, 109, 102),
            blk("minecraft:calcite", "Calcite", BlockCategory::Stone, 223, 224, 220),
            blk("minecraft:bedrock", "Bedrock", BlockCategory::Stone, 54, 54, 54),
            // Snow & Ice
            blk("minecraft:snow_block", "Snow Block", BlockCategory::SnowAndIce, 244, 250, 250),
            blk("minecraft:powder_snow", "Powder Snow", BlockCategory::SnowAndIce, 236, 245, 246),
            blk("minecraft:packed_ice", "Packed Ice", BlockCategory::SnowAndIce, 141, 180, 250),
            blk("minecraft:blue_ice", "Blue Ice", BlockCategory::SnowAndIce, 116, 167, 253),
            blk("minecraft:ice", "Ice", BlockCategory::SnowAndIce, 154, 190, 251),
            // Volcanic & Nether
            blk("minecraft:basalt", "Basalt", BlockCategory::Volcanic, 72, 72, 77),
            blk("minecraft:smooth_basalt", "Smooth Basalt", BlockCategory::Volcanic, 67, 67, 73),
            blk("minecraft:blackstone", "Blackstone", BlockCategory::Volcanic, 42, 36, 41),
            blk("minecraft:obsidian", "Obsidian", BlockCategory::Volcanic, 20, 18, 30),
            blk("minecraft:magma_block", "Magma Block", BlockCategory::Volcanic, 178, 77, 24),
            blk("minecraft:netherrack", "Netherrack", BlockCategory::Volcanic, 97, 38, 38),
            blk("minecraft:lava", "Lava", BlockCategory::Volcanic, 234, 102, 20),
            // Terracotta
            blk("minecraft:terracotta", "Terracotta", BlockCategory::Terracotta, 152, 94, 67),
            blk("minecraft:red_terracotta", "Red Terracotta", BlockCategory::Terracotta, 142, 60, 46),
            blk("minecraft:orange_terracotta", "Orange Terracotta", BlockCategory::Terracotta, 161, 83, 37),
            blk("minecraft:yellow_terracotta", "Yellow Terracotta", BlockCategory::Terracotta, 186, 133, 36),
            blk("minecraft:brown_terracotta", "Brown Terracotta", BlockCategory::Terracotta, 77, 50, 35),
            blk("minecraft:white_terracotta", "White Terracotta", BlockCategory::Terracotta, 209, 177, 161),
            blk("minecraft:light_gray_terracotta", "Light Gray Terracotta", BlockCategory::Terracotta, 135, 107, 98),
            // Wood & Leaves
            blk("minecraft:oak_log", "Oak Log", BlockCategory::WoodAndLeaves, 109, 85, 50),
            blk("minecraft:spruce_log", "Spruce Log", BlockCategory::WoodAndLeaves, 58, 37, 16),
            blk("minecraft:birch_log", "Birch Log", BlockCategory::WoodAndLeaves, 216, 215, 210),
            blk("minecraft:jungle_log", "Jungle Log", BlockCategory::WoodAndLeaves, 85, 67, 25),
            blk("minecraft:cherry_log", "Cherry Log", BlockCategory::WoodAndLeaves, 61, 35, 45),
            blk("minecraft:dark_oak_log", "Dark Oak Log", BlockCategory::WoodAndLeaves, 60, 46, 26),
            blk("minecraft:oak_leaves", "Oak Leaves", BlockCategory::WoodAndLeaves, 67, 128, 42),
            blk("minecraft:spruce_leaves", "Spruce Leaves", BlockCategory::WoodAndLeaves, 55, 92, 58),
            blk("minecraft:birch_leaves", "Birch Leaves", BlockCategory::WoodAndLeaves, 96, 145, 64),
            blk("minecraft:jungle_leaves", "Jungle Leaves", BlockCategory::WoodAndLeaves, 52, 138, 34),
            blk("minecraft:cherry_leaves", "Cherry Leaves", BlockCategory::WoodAndLeaves, 240, 168, 198),
            blk("minecraft:azalea_leaves", "Azalea Leaves", BlockCategory::WoodAndLeaves, 86, 130, 47),
            // Building & Paths
            blk("minecraft:stone_bricks", "Stone Bricks", BlockCategory::Building, 122, 122, 122),
            blk("minecraft:mossy_stone_bricks", "Mossy Stone Bricks", BlockCategory::Building, 110, 124, 101),
            blk("minecraft:cracked_stone_bricks", "Cracked Stone Bricks", BlockCategory::Building, 114, 114, 114),
            blk("minecraft:deepslate_bricks", "Deepslate Bricks", BlockCategory::Building, 70, 70, 76),
            blk("minecraft:deepslate_tiles", "Deepslate Tiles", BlockCategory::Building, 54, 54, 60),
            blk("minecraft:bricks", "Bricks", BlockCategory::Building, 150, 97, 83),
            blk("minecraft:mud_bricks", "Mud Bricks", BlockCategory::Building, 137, 103, 79),
            blk("minecraft:oak_planks", "Oak Planks", BlockCategory::Building, 162, 130, 78),
            blk("minecraft:spruce_planks", "Spruce Planks", BlockCategory::Building, 114, 84, 48),
            blk("minecraft:birch_planks", "Birch Planks", BlockCategory::Building, 192, 175, 121),
            blk("minecraft:dark_oak_planks", "Dark Oak Planks", BlockCategory::Building, 66, 43, 20),
            blk("minecraft:oak_fence", "Oak Fence", BlockCategory::Building, 156, 124, 72),
            blk("minecraft:spruce_fence", "Spruce Fence", BlockCategory::Building, 108, 78, 44),
            blk("minecraft:stone_brick_wall", "Stone Brick Wall", BlockCategory::Building, 118, 118, 118),
            blk("minecraft:deepslate_brick_wall", "Deepslate Wall", BlockCategory::Building, 68, 68, 74),
            blk("minecraft:cobblestone_slab", "Cobblestone Slab", BlockCategory::Building, 117, 117, 117),
            blk("minecraft:stone_brick_slab", "Stone Brick Slab", BlockCategory::Building, 120, 120, 120),
            blk("minecraft:spruce_slab", "Spruce Slab", BlockCategory::Building, 114, 84, 48),
            blk("minecraft:sandstone_slab", "Sandstone Slab", BlockCategory::Building, 216, 203, 155),
            blk("minecraft:lantern", "Lantern", BlockCategory::Building, 244, 195, 98),
            blk("minecraft:iron_block", "Iron Block", BlockCategory::Building, 220, 220, 220),
            blk("minecraft:gold_block", "Gold Block", BlockCategory::Building, 246, 208, 61),
            blk("minecraft:copper_block", "Copper Block", BlockCategory::Building, 192, 107, 79),
            blk("minecraft:quartz_block", "Quartz Block", BlockCategory::Building, 235, 229, 222),
            // Concrete & Wool (crucial for accurate 3D model .obj/.glb color voxelization!)
            blk("minecraft:white_concrete", "White Concrete", BlockCategory::WoolAndConcrete, 207, 213, 214),
            blk("minecraft:light_gray_concrete", "Light Gray Concrete", BlockCategory::WoolAndConcrete, 125, 125, 115),
            blk("minecraft:gray_concrete", "Gray Concrete", BlockCategory::WoolAndConcrete, 54, 57, 61),
            blk("minecraft:black_concrete", "Black Concrete", BlockCategory::WoolAndConcrete, 8, 10, 15),
            blk("minecraft:brown_concrete", "Brown Concrete", BlockCategory::WoolAndConcrete, 96, 59, 31),
            blk("minecraft:red_concrete", "Red Concrete", BlockCategory::WoolAndConcrete, 142, 32, 32),
            blk("minecraft:orange_concrete", "Orange Concrete", BlockCategory::WoolAndConcrete, 224, 97, 0),
            blk("minecraft:yellow_concrete", "Yellow Concrete", BlockCategory::WoolAndConcrete, 240, 175, 21),
            blk("minecraft:lime_concrete", "Lime Concrete", BlockCategory::WoolAndConcrete, 94, 168, 24),
            blk("minecraft:green_concrete", "Green Concrete", BlockCategory::WoolAndConcrete, 73, 91, 36),
            blk("minecraft:cyan_concrete", "Cyan Concrete", BlockCategory::WoolAndConcrete, 21, 119, 136),
            blk("minecraft:light_blue_concrete", "Light Blue Concrete", BlockCategory::WoolAndConcrete, 35, 137, 198),
            blk("minecraft:blue_concrete", "Blue Concrete", BlockCategory::WoolAndConcrete, 44, 46, 143),
            blk("minecraft:purple_concrete", "Purple Concrete", BlockCategory::WoolAndConcrete, 100, 31, 156),
            blk("minecraft:magenta_concrete", "Magenta Concrete", BlockCategory::WoolAndConcrete, 169, 48, 159),
            blk("minecraft:pink_concrete", "Pink Concrete", BlockCategory::WoolAndConcrete, 213, 101, 142),
            blk("minecraft:white_wool", "White Wool", BlockCategory::WoolAndConcrete, 233, 236, 236),
            blk("minecraft:red_wool", "Red Wool", BlockCategory::WoolAndConcrete, 160, 39, 34),
            blk("minecraft:blue_wool", "Blue Wool", BlockCategory::WoolAndConcrete, 53, 57, 157),
            blk("minecraft:green_wool", "Green Wool", BlockCategory::WoolAndConcrete, 84, 109, 27),
            blk("minecraft:yellow_wool", "Yellow Wool", BlockCategory::WoolAndConcrete, 248, 197, 39),
            // Special
            blk("minecraft:water", "Water", BlockCategory::Special, 44, 108, 198),
            blk("minecraft:glass", "Glass", BlockCategory::Special, 198, 224, 236),
            blk("minecraft:amethyst_block", "Amethyst Block", BlockCategory::Special, 142, 97, 202),
            blk("minecraft:glowstone", "Glowstone", BlockCategory::Special, 232, 194, 116),
            blk("minecraft:sea_lantern", "Sea Lantern", BlockCategory::Special, 172, 199, 190),
            blk("minecraft:red_mushroom_block", "Red Mushroom Cap", BlockCategory::Special, 200, 46, 45),
            blk("minecraft:brown_mushroom_block", "Brown Mushroom Cap", BlockCategory::Special, 149, 111, 81),
            blk("minecraft:mushroom_stem", "Mushroom Stem", BlockCategory::Special, 203, 196, 185),
            blk("minecraft:prismarine", "Prismarine", BlockCategory::Special, 99, 156, 151),
            blk("minecraft:air", "Air", BlockCategory::Special, 0, 0, 0),
        ]
    })
}

/// Fast color lookup for any Minecraft block ID (with deterministic fallback for unknown/modded IDs).
pub fn block_color(id: &str) -> [f32; 3] {
    static LOOKUP: OnceLock<HashMap<&'static str, [f32; 3]>> = OnceLock::new();
    let map = LOOKUP.get_or_init(|| {
        builtin_blocks()
            .iter()
            .map(|b| (b.id.as_str(), b.color))
            .collect()
    });

    let base_id = id.split('[').next().unwrap_or(id);
    if let Some(&c) = map.get(base_id) {
        return c;
    }

    let lower = base_id.to_ascii_lowercase();
    if lower.contains("leaves") || lower.contains("grass") || lower.contains("fern") {
        [0.28, 0.56, 0.22]
    } else if lower.contains("cherry") || lower.contains("pink") {
        [0.92, 0.66, 0.78]
    } else if lower.contains("log") || lower.contains("wood") || lower.contains("plank") {
        [0.45, 0.33, 0.20]
    } else if lower.contains("snow") || lower.contains("quartz") || lower.contains("white") {
        [0.92, 0.94, 0.96]
    } else if lower.contains("water") || lower.contains("ice") {
        [0.22, 0.48, 0.82]
    } else if lower.contains("sand") {
        [0.85, 0.80, 0.62]
    } else if lower.contains("stone") || lower.contains("brick") || lower.contains("slate") {
        [0.48, 0.49, 0.50]
    } else if lower.contains("lava") || lower.contains("magma") || lower.contains("fire") {
        [0.92, 0.38, 0.10]
    } else {
        let mut h: u32 = 2166136261;
        for byte in lower.bytes() {
            h ^= byte as u32;
            h = h.wrapping_mul(16777619);
        }
        [
            0.35 + ((h & 0xFF) as f32 / 255.0) * 0.45,
            0.35 + (((h >> 8) & 0xFF) as f32 / 255.0) * 0.45,
            0.35 + (((h >> 16) & 0xFF) as f32 / 255.0) * 0.45,
        ]
    }
}

/// Filter presets for matching 3D model RGB colors to Minecraft blocks during voxelization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoxelPaletteFilter {
    AllVanilla,
    ConcreteAndWool,
    NaturalStoneAndWood,
    MedievalCastle,
}

impl VoxelPaletteFilter {
    pub fn all() -> &'static [Self] {
        &[
            Self::AllVanilla,
            Self::ConcreteAndWool,
            Self::NaturalStoneAndWood,
            Self::MedievalCastle,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AllVanilla => "All Vanilla Blocks",
            Self::ConcreteAndWool => "Smooth Concrete & Wool",
            Self::NaturalStoneAndWood => "Natural Stone & Wood",
            Self::MedievalCastle => "Medieval Bricks & Timber",
        }
    }
}

/// Find the closest Minecraft block ID for an sRGB `[r, g, b]` color using weighted perceptual distance.
pub fn nearest_block_for_rgb(rgb: [f32; 3], filter: VoxelPaletteFilter) -> &'static str {
    let mut best_id = "minecraft:stone";
    let mut best_dist = f32::MAX;

    for b in builtin_blocks() {
        if b.id == "minecraft:air"
            || b.is_liquid
            || b.is_transparent
            || b.id == "minecraft:bedrock"
            || b.id.contains("fence")
            || b.id.contains("wall")
            || b.id.contains("slab")
            || b.id == "minecraft:lantern"
        {
            continue;
        }
        let allowed = match filter {
            VoxelPaletteFilter::AllVanilla => true,
            VoxelPaletteFilter::ConcreteAndWool => {
                matches!(b.category, BlockCategory::WoolAndConcrete | BlockCategory::Terracotta)
            }
            VoxelPaletteFilter::NaturalStoneAndWood => matches!(
                b.category,
                BlockCategory::Natural
                    | BlockCategory::Stone
                    | BlockCategory::SandAndDirt
                    | BlockCategory::WoodAndLeaves
                    | BlockCategory::SnowAndIce
            ),
            VoxelPaletteFilter::MedievalCastle => matches!(
                b.category,
                BlockCategory::Stone | BlockCategory::Building | BlockCategory::WoodAndLeaves
            ),
        };
        if !allowed {
            continue;
        }
        // Weighted redmean perceptual color distance
        let r_mean = 0.5 * (rgb[0] + b.color[0]);
        let dr = rgb[0] - b.color[0];
        let dg = rgb[1] - b.color[1];
        let db = rgb[2] - b.color[2];
        let dist = (2.0 + r_mean) * dr * dr + 4.0 * dg * dg + (3.0 - r_mean) * db * db;
        if dist < best_dist {
            best_dist = dist;
            best_id = b.id.as_str();
        }
    }
    best_id
}

/// Normalize a block name so it always has the `minecraft:` namespace prefix if none is given.
pub fn normalize_block_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("minecraft:{trimmed}")
    }
}
