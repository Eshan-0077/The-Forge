use noise::{NoiseFn, Perlin};
use rayon::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainPreset {
    FlatGrassY64,
    AlpineValley,
    TerracedCoastline,
    FantasyHighlands,
    OceanCanvas,
    AlpineMountains,
    VolcanicIsland,
    GrandCanyon,
    TropicalArchipelago,
    CraterCaldera,
}

impl TerrainPreset {
    pub fn all() -> &'static [Self] {
        &[
            Self::FlatGrassY64,
            Self::AlpineValley,
            Self::TerracedCoastline,
            Self::FantasyHighlands,
            Self::OceanCanvas,
            Self::AlpineMountains,
            Self::VolcanicIsland,
            Self::GrandCanyon,
            Self::TropicalArchipelago,
            Self::CraterCaldera,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FlatGrassY64 => "Flat Grass World (Y = 64)",
            Self::AlpineValley => "Alpine Valley (Glacial Basin)",
            Self::TerracedCoastline => "Terraced Coastline & Coves",
            Self::FantasyHighlands => "Fantasy Highlands & Spires",
            Self::OceanCanvas => "Ocean World (Y = 48 Seabed)",
            Self::AlpineMountains => "Alpine Ridged Mountains",
            Self::VolcanicIsland => "Volcanic Island Caldera",
            Self::GrandCanyon => "Canyon & Terraced Mesas",
            Self::TropicalArchipelago => "Tropical Archipelago",
            Self::CraterCaldera => "Meteor Impact Crater",
        }
    }

    pub fn recommended_biome(self) -> u8 {
        match self {
            Self::FlatGrassY64 => 0,       // Plains
            Self::AlpineValley => 1,       // Meadow
            Self::TerracedCoastline => 2,  // Forest
            Self::FantasyHighlands => 7,   // Cherry Grove
            Self::OceanCanvas => 14,       // Ocean
            Self::AlpineMountains => 1,    // Meadow
            Self::VolcanicIsland => 6,     // Stony Peaks
            Self::GrandCanyon => 9,        // Badlands
            Self::TropicalArchipelago => 10, // Jungle
            Self::CraterCaldera => 6,      // Stony Peaks
        }
    }
}

/// Generate a heightfield (`width * depth`) in parallel for the chosen preset.
pub fn generate_heightfield(
    width: usize,
    depth: usize,
    preset: TerrainPreset,
    seed: u32,
) -> Vec<f32> {
    if preset == TerrainPreset::FlatGrassY64 {
        return vec![64.0; width * depth];
    }
    if preset == TerrainPreset::OceanCanvas {
        return vec![48.0; width * depth];
    }

    let perlin = Perlin::new(seed);
    let perlin2 = Perlin::new(seed.wrapping_add(1337));

    let fbm = |x: f64, z: f64, octaves: usize, base_freq: f64| -> f64 {
        let mut amp = 1.0;
        let mut freq = base_freq;
        let mut sum = 0.0;
        let mut norm = 0.0;
        for _ in 0..octaves {
            sum += perlin.get([x * freq, z * freq]) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.04;
        }
        sum / norm
    };

    let ridged = |x: f64, z: f64, octaves: usize, base_freq: f64| -> f64 {
        let mut amp = 1.0;
        let mut freq = base_freq;
        let mut sum = 0.0;
        let mut norm = 0.0;
        let mut weight = 1.0;
        for _ in 0..octaves {
            let n = 1.0 - perlin2.get([x * freq, z * freq]).abs();
            let sq = n * n * weight;
            weight = (sq * 1.8).clamp(0.15, 1.0);
            sum += sq * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.08;
        }
        sum / norm
    };

    let w_f = width as f64;
    let d_f = depth as f64;

    (0..width * depth)
        .into_par_iter()
        .map(|idx| {
            let x = (idx % width) as f64;
            let z = (idx / width) as f64;
            let nx = (x / w_f) * 2.0 - 1.0;
            let nz = (z / d_f) * 2.0 - 1.0;
            let radial = (nx * nx + nz * nz).sqrt();

            let h = match preset {
                TerrainPreset::FlatGrassY64 => 64.0,
                TerrainPreset::OceanCanvas => 48.0,
                TerrainPreset::AlpineValley => {
                    // Broad glacial U-shaped meadow valley meandering down the middle, towering peaks on both flanks!
                    let meander = (nx * 2.4).sin() * 0.22 + fbm(x, z, 2, 0.004) * 0.14;
                    let valley_d = (nz - meander).abs();
                    let u_bowl = (valley_d / 0.72).clamp(0.0, 1.35).powf(2.15);
                    let peaks = ridged(x, z, 5, 0.0085).powf(1.25) * 92.0 * u_bowl;
                    let floor_undul = fbm(x, z, 4, 0.006) * 8.5;
                    let stream = if valley_d < 0.07 {
                        -(1.0 - valley_d / 0.07).powi(2) * 5.0
                    } else {
                        0.0
                    };
                    65.0 + u_bowl * 32.0 + peaks + floor_undul + stream
                }
                TerrainPreset::TerracedCoastline => {
                    // Sweeping coastal cove on -Z transitioning up into stepped terraced green hills on +Z
                    let cove = (nx * 2.8 + fbm(x, z, 2, 0.005) * 0.6).cos() * 0.22;
                    let land_t = ((nz + 0.18 + cove) * 0.85).clamp(-0.5, 1.2);
                    let base = 54.0 + land_t * 68.0 + fbm(x, z, 4, 0.007) * 14.0;
                    if base > 66.0 {
                        // Gentle natural coastal terraces above sea level
                        let rel = base - 66.0;
                        let step = 6.0;
                        66.0 + (rel / step).floor() * step
                            + ((rel % step) / step).powf(2.4) * step
                    } else {
                        base
                    }
                }
                TerrainPreset::FantasyHighlands => {
                    // Dramatic plateau highlands & soaring ridged spires separated by lush mist valleys
                    let warp_x = x + fbm(x, z, 3, 0.005) * 28.0;
                    let warp_z = z + fbm(x + 71.0, z - 43.0, 3, 0.005) * 28.0;
                    let broad = fbm(warp_x, warp_z, 4, 0.005);
                    let spires = ridged(warp_x, warp_z, 5, 0.010).powf(1.8) * 88.0;
                    let plateau = (broad * 1.4).clamp(-0.5, 0.85) * 42.0;
                    68.0 + plateau + spires
                }
                TerrainPreset::AlpineMountains => {
                    let warp_x = x + fbm(x, z, 3, 0.006) * 32.0;
                    let warp_z = z + fbm(x + 91.0, z + 37.0, 3, 0.006) * 32.0;
                    let ridge = ridged(warp_x, warp_z, 5, 0.007);
                    let valley = fbm(x, z, 4, 0.004);
                    let river_dist = (nz + 0.35 * (nx * 3.2).sin()).abs();
                    let river_cut = (1.0 - (river_dist / 0.16).min(1.0)).powi(2) * 28.0;
                    let edge_soft = (1.0 - (radial / 1.35).powi(4)).clamp(0.18, 1.0);
                    54.0 + (ridge.powf(1.35) * 108.0 + valley * 20.0) * edge_soft - river_cut
                }
                TerrainPreset::VolcanicIsland => {
                    let island_mask = (1.0 - (radial / 0.88).powf(2.2)).max(0.0);
                    let cone = island_mask * 92.0;
                    let crater = if radial < 0.22 {
                        let c = 1.0 - radial / 0.22;
                        c * c * 42.0
                    } else {
                        0.0
                    };
                    let detail = ridged(x, z, 5, 0.012) * 22.0 * island_mask
                        + fbm(x, z, 4, 0.007) * 10.0;
                    46.0 + cone + detail - crater
                }
                TerrainPreset::GrandCanyon => {
                    let canyon_curve = (nx * 2.6 + fbm(x, z, 2, 0.006) * 0.7).sin() * 0.35;
                    let dist = (nz - canyon_curve).abs();
                    let gorge = (dist / 0.32).clamp(0.0, 1.0).powf(0.65);
                    let raw = 50.0 + gorge * 74.0 + fbm(x, z, 5, 0.009) * 18.0;
                    let step = 9.0;
                    (raw / step).floor() * step + ((raw % step) / step).powf(3.2) * step
                }
                TerrainPreset::TropicalArchipelago => {
                    let base = fbm(x, z, 5, 0.008);
                    let detail = ridged(x, z, 4, 0.015);
                    let falloff = (1.0 - (radial / 1.05).powi(3)).clamp(0.0, 1.0);
                    48.0 + (base * 36.0 + detail * 32.0 + 18.0) * falloff
                }
                TerrainPreset::CraterCaldera => {
                    let rim = (-((radial - 0.42) / 0.14).powi(2)).exp() * 54.0;
                    let bowl = if radial < 0.42 {
                        -(1.0 - (radial / 0.42).powi(2)) * 22.0
                    } else {
                        0.0
                    };
                    let peak = (-(radial / 0.09).powi(2)).exp() * 18.0;
                    68.0 + rim + bowl + peak + fbm(x, z, 5, 0.01) * 12.0
                }
            };

            (h as f32).clamp(-56.0, 300.0)
        })
        .collect()
}
