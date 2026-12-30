use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Minecraft Java Edition 1.20+ / 1.21 Biome definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiomeDef {
    pub index: u8,
    pub id: String,
    pub name: String,
    /// Preview tint color for biome map overlay & subtle foliage tinting
    pub color: [f32; 3],
    pub foliage_tint: [f32; 3],
}

fn biome(
    index: u8,
    id: &str,
    name: &str,
    r: u8,
    g: u8,
    b: u8,
    fr: u8,
    fg: u8,
    fb: u8,
) -> BiomeDef {
    BiomeDef {
        index,
        id: id.to_string(),
        name: name.to_string(),
        color: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0],
        foliage_tint: [fr as f32 / 255.0, fg as f32 / 255.0, fb as f32 / 255.0],
    }
}

pub fn builtin_biomes() -> &'static [BiomeDef] {
    static BIOMES: OnceLock<Vec<BiomeDef>> = OnceLock::new();
    BIOMES.get_or_init(|| {
        vec![
            biome(0, "minecraft:plains", "Plains", 118, 179, 77, 121, 192, 90),
            biome(1, "minecraft:meadow", "Meadow", 92, 168, 96, 131, 187, 109),
            biome(2, "minecraft:forest", "Forest", 72, 140, 62, 100, 168, 72),
            biome(3, "minecraft:taiga", "Taiga", 66, 114, 88, 104, 152, 114),
            biome(4, "minecraft:snowy_peaks", "Snowy Peaks", 228, 240, 248, 158, 184, 170),
            biome(5, "minecraft:jagged_peaks", "Jagged Peaks", 182, 196, 208, 138, 164, 146),
            biome(6, "minecraft:stony_peaks", "Stony Peaks", 142, 148, 152, 128, 156, 102),
            biome(7, "minecraft:cherry_grove", "Cherry Grove", 242, 165, 202, 182, 219, 97),
            biome(8, "minecraft:desert", "Desert", 232, 206, 130, 191, 183, 85),
            biome(9, "minecraft:badlands", "Badlands", 204, 108, 56, 158, 129, 77),
            biome(10, "minecraft:jungle", "Jungle", 46, 156, 52, 89, 201, 60),
            biome(11, "minecraft:savanna", "Savanna", 178, 164, 88, 191, 183, 85),
            biome(12, "minecraft:swamp", "Swamp", 88, 108, 70, 106, 112, 57),
            biome(13, "minecraft:beach", "Beach", 238, 224, 162, 145, 189, 89),
            biome(14, "minecraft:ocean", "Ocean", 42, 98, 176, 142, 185, 113),
            biome(15, "minecraft:warm_ocean", "Warm Ocean", 44, 168, 192, 142, 185, 113),
            biome(16, "minecraft:mushroom_fields", "Mushroom Fields", 150, 96, 146, 85, 201, 63),
            biome(17, "minecraft:dark_forest", "Dark Forest", 52, 92, 46, 80, 122, 50),
            biome(18, "minecraft:river", "River", 62, 132, 204, 142, 185, 113),
            biome(19, "minecraft:windswept_hills", "Windswept Hills", 106, 132, 112, 118, 156, 114),
        ]
    })
}

pub fn biome_by_index(idx: u8) -> &'static BiomeDef {
    let list = builtin_biomes();
    list.get(idx as usize).unwrap_or(&list[0])
}

pub fn biome_index_by_id(id: &str) -> u8 {
    let normalized = if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    };
    builtin_biomes()
        .iter()
        .find(|b| b.id == normalized)
        .map(|b| b.index)
        .unwrap_or(0)
}
