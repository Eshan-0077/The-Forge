use serde::{Deserialize, Serialize};

/// A single weighted Minecraft block entry in a surface mix.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeightedBlock {
    pub block_id: String,
    pub weight: f32,
}

impl WeightedBlock {
    pub fn new(block_id: &str, weight: f32) -> Self {
        Self {
            block_id: block_id.to_string(),
            weight,
        }
    }
}

/// Rule-based auto-texturing layer evaluated in order (top-down priority).
/// Rules filter by altitude, terrain slope (degrees), local curvature (ridge vs basin),
/// water relation, biome, and organic noise threshold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialRule {
    pub name: String,
    pub enabled: bool,
    pub min_height: f32,
    pub max_height: f32,
    /// Degrees from horizontal (0 = flat, 90 = vertical cliff)
    pub min_slope: f32,
    pub max_slope: f32,
    /// Curvature in [-1.0, 1.0]: negative = concave valleys/crevices, positive = convex ridges/peaks
    pub min_curvature: f32,
    pub max_curvature: f32,
    /// Optional biome index filter (None = applies to all biomes)
    pub biome_filter: Option<u8>,
    pub underwater_only: bool,
    pub above_water_only: bool,
    /// Optional noise mask (0.0 = always matches, >0.0 = patchy natural variation)
    pub noise_scale: f32,
    pub noise_threshold: f32,
    /// Weighted surface block palette
    pub surface_palette: Vec<WeightedBlock>,
    /// Block placed beneath surface for `subsurface_depth` blocks
    pub subsurface_block: String,
    pub subsurface_depth: u8,
    /// Optional biome auto-assignment when this rule wins
    pub auto_biome: Option<u8>,
}

impl MaterialRule {
    pub fn default_grass() -> Self {
        Self {
            name: "Alpine Meadow Grass".to_string(),
            enabled: true,
            min_height: -64.0,
            max_height: 320.0,
            min_slope: 0.0,
            max_slope: 90.0,
            min_curvature: -1.0,
            max_curvature: 1.0,
            biome_filter: None,
            underwater_only: false,
            above_water_only: true,
            noise_scale: 0.03,
            noise_threshold: 0.0,
            surface_palette: vec![
                WeightedBlock::new("minecraft:grass_block", 0.78),
                WeightedBlock::new("minecraft:moss_block", 0.22),
            ],
            subsurface_block: "minecraft:dirt".to_string(),
            subsurface_depth: 4,
            auto_biome: Some(1), // Meadow
        }
    }

    /// Evaluate whether this rule matches a terrain column.
    #[inline]
    pub fn matches(
        &self,
        height: f32,
        slope_deg: f32,
        curvature: f32,
        water_level: f32,
        biome: u8,
        noise_val: f32,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        if height < self.min_height || height > self.max_height {
            return false;
        }
        if slope_deg < self.min_slope || slope_deg > self.max_slope {
            return false;
        }
        if curvature < self.min_curvature || curvature > self.max_curvature {
            return false;
        }
        if let Some(req_biome) = self.biome_filter {
            if biome != req_biome {
                return false;
            }
        }
        let is_underwater = height < water_level;
        if self.underwater_only && !is_underwater {
            return false;
        }
        if self.above_water_only && is_underwater {
            return false;
        }
        if self.noise_threshold > 0.0 && noise_val < self.noise_threshold {
            return false;
        }
        true
    }

    /// Deterministically pick a Minecraft block ID from the weighted palette at `(x, z)`.
    #[inline]
    pub fn pick_surface_block(&self, x: usize, z: usize) -> &str {
        if self.surface_palette.is_empty() {
            return "minecraft:stone";
        }
        if self.surface_palette.len() == 1 {
            return &self.surface_palette[0].block_id;
        }
        let total: f32 = self.surface_palette.iter().map(|w| w.weight.max(0.0)).sum();
        if total <= 0.0 {
            return &self.surface_palette[0].block_id;
        }
        let r = spatial_hash_01(x as u32, z as u32, 0x9E37_79B9) * total;
        let mut acc = 0.0;
        for entry in &self.surface_palette {
            acc += entry.weight.max(0.0);
            if r <= acc {
                return &entry.block_id;
            }
        }
        &self.surface_palette.last().unwrap().block_id
    }
}

/// Fast deterministic hash in [0.0, 1.0) for block palette dithering.
#[inline]
pub fn spatial_hash_01(x: u32, z: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(z.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_216.0
}

/// Cheap value noise in [0.0, 1.0] for organic rule masking without heavy allocations.
#[inline]
pub fn fast_value_noise(x: f32, z: f32, scale: f32) -> f32 {
    if scale <= 0.0 {
        return 1.0;
    }
    let sx = x * scale;
    let sz = z * scale;
    let ix = sx.floor() as i32;
    let iz = sz.floor() as i32;
    let fx = sx - ix as f32;
    let fz = sz - iz as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uz = fz * fz * (3.0 - 2.0 * fz);

    let a = spatial_hash_01(ix as u32, iz as u32, 17);
    let b = spatial_hash_01((ix + 1) as u32, iz as u32, 17);
    let c = spatial_hash_01(ix as u32, (iz + 1) as u32, 17);
    let d = spatial_hash_01((ix + 1) as u32, (iz + 1) as u32, 17);

    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uz
}

/// Complete shareable Biome & Block Material Palette preset (importable in 1 click).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialPalettePreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub sea_level: f32,
    pub default_biome: u8,
    pub rules: Vec<MaterialRule>,
    pub preview_colors: [[f32; 3]; 4],
}

/// Curated built-in Material & Biome Palettes.
pub fn builtin_material_palettes() -> Vec<MaterialPalettePreset> {
    vec![
        MaterialPalettePreset {
            id: "alpine_peaks".into(),
            name: "Alpine Peaks & Meadows".into(),
            description: "Snow-capped summits, jagged stone & andesite cliffs, lush valley meadows, and gravel riverbeds.".into(),
            tags: vec!["Mountains".into(), "Snow".into(), "Realistic".into()],
            sea_level: 62.0,
            default_biome: 1,
            preview_colors: [
                [0.95, 0.98, 0.99],
                [0.50, 0.51, 0.52],
                [0.36, 0.58, 0.25],
                [0.20, 0.44, 0.78],
            ],
            rules: vec![
                MaterialRule {
                    name: "High Glacier & Snow Caps".into(),
                    enabled: true,
                    min_height: 132.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 38.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.025,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:snow_block", 0.78),
                        WeightedBlock::new("minecraft:powder_snow", 0.14),
                        WeightedBlock::new("minecraft:packed_ice", 0.08),
                    ],
                    subsurface_block: "minecraft:stone".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(4), // Snowy Peaks
                },
                MaterialRule {
                    name: "Steep Granite & Stone Cliffs".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 36.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.05,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:stone", 0.52),
                        WeightedBlock::new("minecraft:andesite", 0.28),
                        WeightedBlock::new("minecraft:tuff", 0.12),
                        WeightedBlock::new("minecraft:cobblestone", 0.08),
                    ],
                    subsurface_block: "minecraft:stone".into(),
                    subsurface_depth: 5,
                    auto_biome: Some(6), // Stony Peaks
                },
                MaterialRule {
                    name: "Scree & Talus Slopes".into(),
                    enabled: true,
                    min_height: 100.0,
                    max_height: 220.0,
                    min_slope: 24.0,
                    max_slope: 42.0,
                    min_curvature: -1.0,
                    max_curvature: 0.15,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.04,
                    noise_threshold: 0.35,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:gravel", 0.45),
                        WeightedBlock::new("minecraft:andesite", 0.35),
                        WeightedBlock::new("minecraft:coarse_dirt", 0.20),
                    ],
                    subsurface_block: "minecraft:stone".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(5), // Jagged Peaks
                },
                MaterialRule {
                    name: "Shoreline & Beach".into(),
                    enabled: true,
                    min_height: 58.0,
                    max_height: 66.0,
                    min_slope: 0.0,
                    max_slope: 24.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:sand", 0.65),
                        WeightedBlock::new("minecraft:gravel", 0.25),
                        WeightedBlock::new("minecraft:sandstone", 0.10),
                    ],
                    subsurface_block: "minecraft:sandstone".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(13), // Beach
                },
                MaterialRule {
                    name: "Underwater Seabed".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: true,
                    above_water_only: false,
                    noise_scale: 0.04,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:gravel", 0.50),
                        WeightedBlock::new("minecraft:sand", 0.30),
                        WeightedBlock::new("minecraft:clay", 0.20),
                    ],
                    subsurface_block: "minecraft:stone".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(14), // Ocean
                },
                MaterialRule {
                    name: "Mossy Valley Basins".into(),
                    enabled: true,
                    min_height: 64.0,
                    max_height: 118.0,
                    min_slope: 0.0,
                    max_slope: 22.0,
                    min_curvature: -1.0,
                    max_curvature: -0.02,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.03,
                    noise_threshold: 0.3,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:moss_block", 0.55),
                        WeightedBlock::new("minecraft:grass_block", 0.35),
                        WeightedBlock::new("minecraft:podzol", 0.10),
                    ],
                    subsurface_block: "minecraft:dirt".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(3), // Taiga
                },
                MaterialRule::default_grass(),
            ],
        },
        MaterialPalettePreset {
            id: "volcanic_obsidian".into(),
            name: "Volcanic Caldera & Basalt".into(),
            description: "Charred blackstone ridges, glowing magma vents in crevices, smooth basalt cliffs, and ash plains.".into(),
            tags: vec!["Volcanic".into(), "Fantasy".into(), "Dark".into()],
            sea_level: 58.0,
            default_biome: 6,
            preview_colors: [
                [0.92, 0.36, 0.08],
                [0.18, 0.16, 0.20],
                [0.32, 0.32, 0.35],
                [0.45, 0.42, 0.40],
            ],
            rules: vec![
                MaterialRule {
                    name: "Glowing Magma Fissures".into(),
                    enabled: true,
                    min_height: 95.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 32.0,
                    min_curvature: -1.0,
                    max_curvature: -0.03,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.06,
                    noise_threshold: 0.42,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:magma_block", 0.65),
                        WeightedBlock::new("minecraft:obsidian", 0.25),
                        WeightedBlock::new("minecraft:netherrack", 0.10),
                    ],
                    subsurface_block: "minecraft:basalt".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(6),
                },
                MaterialRule {
                    name: "Obsidian & Basalt Cliffs".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 32.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.04,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:basalt", 0.45),
                        WeightedBlock::new("minecraft:blackstone", 0.35),
                        WeightedBlock::new("minecraft:deepslate", 0.15),
                        WeightedBlock::new("minecraft:obsidian", 0.05),
                    ],
                    subsurface_block: "minecraft:deepslate".into(),
                    subsurface_depth: 5,
                    auto_biome: Some(6),
                },
                MaterialRule {
                    name: "Black Sand Shore & Ash".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 66.0,
                    min_slope: 0.0,
                    max_slope: 35.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:gravel", 0.40),
                        WeightedBlock::new("minecraft:soul_sand", 0.35),
                        WeightedBlock::new("minecraft:tuff", 0.25),
                    ],
                    subsurface_block: "minecraft:basalt".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(6),
                },
                MaterialRule {
                    name: "Volcanic Ash Highlands".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:smooth_basalt", 0.40),
                        WeightedBlock::new("minecraft:tuff", 0.35),
                        WeightedBlock::new("minecraft:cobbled_deepslate", 0.25),
                    ],
                    subsurface_block: "minecraft:basalt".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(6),
                },
            ],
        },
        MaterialPalettePreset {
            id: "red_rock_badlands".into(),
            name: "Red Rock Canyons & Mesas".into(),
            description: "Layered terracotta mesas, red sandstone cliffs, arid canyon floors, and desert oases.".into(),
            tags: vec!["Canyon".into(), "Mesa".into(), "Desert".into()],
            sea_level: 54.0,
            default_biome: 9,
            preview_colors: [
                [0.72, 0.38, 0.16],
                [0.62, 0.26, 0.18],
                [0.78, 0.54, 0.22],
                [0.86, 0.78, 0.58],
            ],
            rules: vec![
                MaterialRule {
                    name: "High White & Yellow Strata".into(),
                    enabled: true,
                    min_height: 112.0,
                    max_height: 145.0,
                    min_slope: 25.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.02,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:yellow_terracotta", 0.55),
                        WeightedBlock::new("minecraft:white_terracotta", 0.30),
                        WeightedBlock::new("minecraft:orange_terracotta", 0.15),
                    ],
                    subsurface_block: "minecraft:terracotta".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(9),
                },
                MaterialRule {
                    name: "Red Sandstone Canyon Walls".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 28.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:terracotta", 0.35),
                        WeightedBlock::new("minecraft:orange_terracotta", 0.30),
                        WeightedBlock::new("minecraft:red_terracotta", 0.20),
                        WeightedBlock::new("minecraft:red_sandstone", 0.15),
                    ],
                    subsurface_block: "minecraft:terracotta".into(),
                    subsurface_depth: 5,
                    auto_biome: Some(9),
                },
                MaterialRule {
                    name: "Canyon Oasis Greenery".into(),
                    enabled: true,
                    min_height: 54.0,
                    max_height: 60.0,
                    min_slope: 0.0,
                    max_slope: 18.0,
                    min_curvature: -1.0,
                    max_curvature: 0.05,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:grass_block", 0.65),
                        WeightedBlock::new("minecraft:moss_block", 0.20),
                        WeightedBlock::new("minecraft:coarse_dirt", 0.15),
                    ],
                    subsurface_block: "minecraft:dirt".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(18),
                },
                MaterialRule {
                    name: "Red Desert Flats & Mesa Tops".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:red_sand", 0.55),
                        WeightedBlock::new("minecraft:orange_terracotta", 0.25),
                        WeightedBlock::new("minecraft:sand", 0.20),
                    ],
                    subsurface_block: "minecraft:red_sandstone".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(9),
                },
            ],
        },
        MaterialPalettePreset {
            id: "cherry_blossom_valley".into(),
            name: "Cherry Blossom Valley".into(),
            description: "Soft calcite cliffs, vibrant cherry grove hills, mossy terraces, and crystal clear ponds.".into(),
            tags: vec!["Cherry".into(), "Peaceful".into(), "Vibrant".into()],
            sea_level: 62.0,
            default_biome: 7,
            preview_colors: [
                [0.95, 0.68, 0.79],
                [0.88, 0.89, 0.87],
                [0.42, 0.69, 0.30],
                [0.24, 0.58, 0.82],
            ],
            rules: vec![
                MaterialRule {
                    name: "Calcite & Diorite Cliffs".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 34.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.04,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:calcite", 0.45),
                        WeightedBlock::new("minecraft:diorite", 0.35),
                        WeightedBlock::new("minecraft:stone", 0.20),
                    ],
                    subsurface_block: "minecraft:stone".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(7),
                },
                MaterialRule {
                    name: "Warm Sandy Shore".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 65.0,
                    min_slope: 0.0,
                    max_slope: 34.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:sand", 0.70),
                        WeightedBlock::new("minecraft:clay", 0.15),
                        WeightedBlock::new("minecraft:gravel", 0.15),
                    ],
                    subsurface_block: "minecraft:sandstone".into(),
                    subsurface_depth: 3,
                    auto_biome: Some(15),
                },
                MaterialRule {
                    name: "Cherry Grove Meadow".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:grass_block", 0.75),
                        WeightedBlock::new("minecraft:moss_block", 0.25),
                    ],
                    subsurface_block: "minecraft:dirt".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(7), // Cherry Grove
                },
            ],
        },
        MaterialPalettePreset {
            id: "tropical_archipelago".into(),
            name: "Tropical Archipelago".into(),
            description: "White sandy beaches, turquoise warm ocean lagoons, mossy jungle peaks, and volcanic rock.".into(),
            tags: vec!["Island".into(), "Jungle".into(), "Beach".into()],
            sea_level: 64.0,
            default_biome: 10,
            preview_colors: [
                [0.20, 0.58, 0.22],
                [0.88, 0.82, 0.64],
                [0.18, 0.66, 0.76],
                [0.44, 0.45, 0.44],
            ],
            rules: vec![
                MaterialRule {
                    name: "Mossy Jungle Cliffs".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 35.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.05,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:stone", 0.45),
                        WeightedBlock::new("minecraft:mossy_cobblestone", 0.30),
                        WeightedBlock::new("minecraft:andesite", 0.25),
                    ],
                    subsurface_block: "minecraft:stone".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(10),
                },
                MaterialRule {
                    name: "Lagoon Coral & Sand Floor".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 68.0,
                    min_slope: 0.0,
                    max_slope: 35.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: false,
                    noise_scale: 0.04,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:sand", 0.85),
                        WeightedBlock::new("minecraft:sandstone", 0.15),
                    ],
                    subsurface_block: "minecraft:sandstone".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(15), // Warm Ocean
                },
                MaterialRule {
                    name: "Lush Jungle Canopy Floor".into(),
                    enabled: true,
                    min_height: -64.0,
                    max_height: 320.0,
                    min_slope: 0.0,
                    max_slope: 90.0,
                    min_curvature: -1.0,
                    max_curvature: 1.0,
                    biome_filter: None,
                    underwater_only: false,
                    above_water_only: true,
                    noise_scale: 0.03,
                    noise_threshold: 0.0,
                    surface_palette: vec![
                        WeightedBlock::new("minecraft:grass_block", 0.55),
                        WeightedBlock::new("minecraft:moss_block", 0.30),
                        WeightedBlock::new("minecraft:podzol", 0.15),
                    ],
                    subsurface_block: "minecraft:dirt".into(),
                    subsurface_depth: 4,
                    auto_biome: Some(10), // Jungle
                },
            ],
        },
    ]
}
