use noise::{NoiseFn, Perlin};
use rayon::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainPreset {
    AlpineMountains,
    VolcanicIsland,
    GrandCanyon,
    TropicalArchipelago,
    RollingHighlands,
    CraterCaldera,
    FlatCanvas,
}

impl TerrainPreset {
    pub fn all() -> &'static [Self] {
        &[
            Self::AlpineMountains,
            Self::VolcanicIsland,
            Self::GrandCanyon,
            Self::TropicalArchipelago,
            Self::RollingHighlands,
            Self::CraterCaldera,
            Self::FlatCanvas,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AlpineMountains => "Alpine Ridged Mountains",
            Self::VolcanicIsland => "Volcanic Island Caldera",
            Self::GrandCanyon => "Canyon & Terraced Mesas",
            Self::TropicalArchipelago => "Tropical Archipelago",
            Self::RollingHighlands => "Rolling Highlands & Valley",
            Self::CraterCaldera => "Meteor Impact Crater",
            Self::FlatCanvas => "Flat Sculpting Canvas",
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
                TerrainPreset::AlpineMountains => {
                    let warp_x = x + fbm(x, z, 3, 0.004) * 45.0;
                    let warp_z = z + fbm(x + 91.0, z + 37.0, 3, 0.004) * 45.0;
                    let ridge = ridged(warp_x, warp_z, 6, 0.0045);
                    let valley = fbm(x, z, 4, 0.0025);
                    // Winding river channel through center
                    let river_dist = (nz + 0.35 * (nx * 3.2).sin()).abs();
                    let river_cut = (1.0 - (river_dist / 0.16).min(1.0)).powi(2) * 34.0;
                    let edge_soft = (1.0 - (radial / 1.35).powi(4)).clamp(0.15, 1.0);
                    54.0 + (ridge.powf(1.35) * 145.0 + valley * 26.0) * edge_soft - river_cut
                }
                TerrainPreset::VolcanicIsland => {
                    let island_mask = (1.0 - (radial / 0.88).powf(2.2)).max(0.0);
                    let cone = island_mask * 122.0;
                    // Caldera crater at top
                    let crater = if radial < 0.22 {
                        let c = 1.0 - radial / 0.22;
                        c * c * 52.0
                    } else {
                        0.0
                    };
                    let detail = ridged(x, z, 5, 0.009) * 28.0 * island_mask
                        + fbm(x, z, 4, 0.005) * 14.0;
                    42.0 + cone + detail - crater
                }
                TerrainPreset::GrandCanyon => {
                    let canyon_curve = (nx * 2.6 + fbm(x, z, 2, 0.004) * 0.7).sin() * 0.35;
                    let dist = (nz - canyon_curve).abs();
                    let gorge = (dist / 0.32).clamp(0.0, 1.0).powf(0.65);
                    let raw = 50.0 + gorge * 95.0 + fbm(x, z, 5, 0.006) * 24.0;
                    // Terraced geological steps
                    let step = 11.0;
                    let stepped = (raw / step).floor() * step
                        + ((raw % step) / step).powf(3.2) * step;
                    stepped
                }
                TerrainPreset::TropicalArchipelago => {
                    let base = fbm(x, z, 5, 0.0055);
                    let detail = ridged(x, z, 4, 0.011);
                    let falloff = (1.0 - (radial / 1.05).powi(3)).clamp(0.0, 1.0);
                    46.0 + (base * 48.0 + detail * 42.0 + 18.0) * falloff
                }
                TerrainPreset::RollingHighlands => {
                    let hills = fbm(x, z, 5, 0.0038) * 38.0;
                    let fine = fbm(x + 200.0, z - 120.0, 3, 0.014) * 8.0;
                    76.0 + hills + fine
                }
                TerrainPreset::CraterCaldera => {
                    let rim = (-((radial - 0.42) / 0.14).powi(2)).exp() * 68.0;
                    let bowl = if radial < 0.42 {
                        -(1.0 - (radial / 0.42).powi(2)) * 28.0
                    } else {
                        0.0
                    };
                    let peak = (-(radial / 0.09).powi(2)).exp() * 22.0;
                    74.0 + rim + bowl + peak + fbm(x, z, 5, 0.007) * 16.0
                }
                TerrainPreset::FlatCanvas => 68.0,
            };

            (h as f32).clamp(-56.0, 300.0)
        })
        .collect()
}
