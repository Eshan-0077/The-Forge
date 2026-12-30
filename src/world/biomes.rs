use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Atmospheric precipitation type associated with a Minecraft biome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BiomePrecipitation {
    Rain,
    Snow,
    None,
    CherryPetals,
}

/// Minecraft Java Edition 1.20.4 / 1.21+ Biome definition with authentic colormaps, sky, fog, and weather.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiomeDef {
    pub index: u8,
    pub id: String,
    pub name: String,
    /// Map overlay swatch color
    pub color: [f32; 3],
    /// Minecraft grass colormap tint (applied to grass_block top & grass overhang)
    pub grass_tint: [f32; 3],
    /// Minecraft foliage colormap tint (applied to oak/jungle/birch leaves)
    pub foliage_tint: [f32; 3],
    /// Minecraft water tint (turquoise warm ocean, dark murky swamp, classic blue plains)
    pub water_tint: [f32; 3],
    /// Sky dome zenith color when camera is in this biome
    pub sky_color: [f32; 3],
    /// Horizon / atmospheric fog color
    pub fog_color: [f32; 3],
    /// Fog thickness multiplier (1.0 = clear day, 2.2 = misty swamp/snowy peaks)
    pub fog_density: f32,
    pub precipitation: BiomePrecipitation,
}

#[allow(clippy::too_many_arguments)]
fn biome(
    index: u8,
    id: &str,
    name: &str,
    swatch: [u8; 3],
    grass: [u8; 3],
    foliage: [u8; 3],
    water: [u8; 3],
    sky: [u8; 3],
    fog: [u8; 3],
    fog_density: f32,
    precipitation: BiomePrecipitation,
) -> BiomeDef {
    let f = |c: [u8; 3]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
    BiomeDef {
        index,
        id: id.to_string(),
        name: name.to_string(),
        color: f(swatch),
        grass_tint: f(grass),
        foliage_tint: f(foliage),
        water_tint: f(water),
        sky_color: f(sky),
        fog_color: f(fog),
        fog_density,
        precipitation,
    }
}

pub fn builtin_biomes() -> &'static [BiomeDef] {
    static BIOMES: OnceLock<Vec<BiomeDef>> = OnceLock::new();
    BIOMES.get_or_init(|| {
        vec![
            biome(
                0, "minecraft:plains", "Plains",
                [141, 179, 96], [145, 189, 89], [119, 171, 47], [63, 118, 228],
                [120, 167, 255], [192, 216, 255], 0.95, BiomePrecipitation::Rain,
            ),
            biome(
                1, "minecraft:meadow", "Meadow",
                [131, 187, 109], [131, 187, 109], [99, 169, 72], [14, 78, 207],
                [122, 170, 255], [196, 220, 255], 1.0, BiomePrecipitation::Rain,
            ),
            biome(
                2, "minecraft:forest", "Forest",
                [90, 150, 68], [121, 192, 90], [89, 174, 48], [63, 118, 228],
                [121, 166, 255], [186, 212, 250], 1.05, BiomePrecipitation::Rain,
            ),
            biome(
                3, "minecraft:taiga", "Taiga",
                [88, 128, 100], [134, 183, 131], [104, 164, 100], [40, 112, 130],
                [125, 163, 255], [180, 202, 224], 1.25, BiomePrecipitation::Rain,
            ),
            biome(
                4, "minecraft:snowy_peaks", "Snowy Peaks",
                [228, 240, 248], [128, 180, 151], [96, 161, 123], [57, 56, 201],
                [146, 178, 232], [218, 230, 245], 1.65, BiomePrecipitation::Snow,
            ),
            biome(
                5, "minecraft:jagged_peaks", "Jagged Peaks",
                [182, 196, 208], [128, 180, 151], [96, 161, 123], [57, 56, 201],
                [136, 166, 220], [202, 216, 234], 1.5, BiomePrecipitation::Snow,
            ),
            biome(
                6, "minecraft:stony_peaks", "Stony Peaks",
                [142, 148, 152], [144, 178, 96], [116, 166, 56], [63, 118, 228],
                [126, 164, 235], [188, 204, 226], 1.15, BiomePrecipitation::Rain,
            ),
            biome(
                7, "minecraft:cherry_grove", "Cherry Grove",
                [242, 165, 202], [182, 219, 97], [182, 219, 97], [93, 183, 239],
                [140, 186, 255], [226, 210, 238], 1.05, BiomePrecipitation::CherryPetals,
            ),
            biome(
                8, "minecraft:desert", "Desert",
                [232, 206, 130], [191, 183, 85], [174, 164, 42], [63, 118, 228],
                [110, 177, 255], [238, 222, 184], 1.30, BiomePrecipitation::None,
            ),
            biome(
                9, "minecraft:badlands", "Badlands",
                [204, 108, 56], [144, 129, 77], [158, 129, 77], [63, 118, 228],
                [114, 170, 250], [232, 198, 164], 1.35, BiomePrecipitation::None,
            ),
            biome(
                10, "minecraft:jungle", "Jungle",
                [46, 166, 52], [89, 201, 60], [48, 187, 11], [63, 118, 228],
                [119, 168, 255], [172, 218, 208], 1.35, BiomePrecipitation::Rain,
            ),
            biome(
                11, "minecraft:savanna", "Savanna",
                [189, 178, 95], [191, 183, 85], [174, 164, 42], [63, 118, 228],
                [112, 176, 255], [226, 218, 192], 1.15, BiomePrecipitation::None,
            ),
            biome(
                12, "minecraft:swamp", "Swamp",
                [88, 108, 70], [106, 112, 57], [106, 112, 57], [97, 123, 100],
                [122, 152, 146], [152, 174, 156], 2.15, BiomePrecipitation::Rain,
            ),
            biome(
                13, "minecraft:beach", "Beach",
                [238, 224, 162], [145, 189, 89], [119, 171, 47], [63, 118, 228],
                [120, 172, 255], [198, 224, 252], 0.90, BiomePrecipitation::Rain,
            ),
            biome(
                14, "minecraft:ocean", "Ocean",
                [42, 98, 176], [142, 185, 113], [113, 167, 77], [63, 118, 228],
                [122, 168, 255], [184, 210, 245], 1.0, BiomePrecipitation::Rain,
            ),
            biome(
                15, "minecraft:warm_ocean", "Warm Ocean",
                [44, 188, 202], [142, 185, 113], [113, 167, 77], [67, 213, 238],
                [118, 186, 255], [186, 234, 248], 0.85, BiomePrecipitation::Rain,
            ),
            biome(
                16, "minecraft:mushroom_fields", "Mushroom Fields",
                [150, 96, 146], [85, 201, 63], [43, 191, 15], [63, 118, 228],
                [136, 154, 228], [198, 186, 222], 1.2, BiomePrecipitation::Rain,
            ),
            biome(
                17, "minecraft:dark_forest", "Dark Forest",
                [52, 92, 46], [80, 122, 50], [89, 174, 48], [63, 118, 228],
                [98, 134, 188], [142, 162, 176], 1.75, BiomePrecipitation::Rain,
            ),
            biome(
                18, "minecraft:river", "River",
                [62, 132, 204], [142, 185, 113], [113, 167, 77], [63, 118, 228],
                [120, 168, 255], [190, 216, 252], 1.0, BiomePrecipitation::Rain,
            ),
            biome(
                19, "minecraft:snowy_taiga", "Snowy Taiga",
                [168, 200, 198], [128, 180, 151], [96, 161, 123], [61, 87, 214],
                [138, 168, 226], [208, 222, 238], 1.85, BiomePrecipitation::Snow,
            ),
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
