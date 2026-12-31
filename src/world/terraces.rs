use crate::world::material_rules::spatial_hash_01;
use crate::world::terrain::TerrainWorld;
use noise::{NoiseFn, Perlin};
use serde::{Deserialize, Serialize};

/// FWGEN-style non-destructive Contour-Following Fields & Terraces layer parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContourFieldsParams {
    /// Coverage percentage [0..100] of hillside slopes converted into stepped, water-filled rice terraces.
    pub rice_terraces_pct: f32,
    /// Coverage percentage [0..100] of gentle slopes converted into terrain-hugging wheat fields.
    pub wheat_fields_pct: f32,
    /// Coverage percentage [0..100] of open meadows adorned with wildflower drifts.
    pub flowers_pct: f32,
    /// Vertical height of each contour terrace step in blocks (1.0..=4.0).
    pub step_height: f32,
    /// Minimum altitude (blocks Y) eligible for fields and terraces.
    pub min_altitude: f32,
    /// Maximum altitude (blocks Y) eligible for fields and terraces.
    pub max_altitude: f32,
}

impl Default for ContourFieldsParams {
    fn default() -> Self {
        Self {
            rice_terraces_pct: 45.0,
            wheat_fields_pct: 35.0,
            flowers_pct: 30.0,
            step_height: 2.0,
            min_altitude: 63.0,
            max_altitude: 155.0,
        }
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Apply contour-following rice terraces, sweeping wheat fields, and wildflower meadows non-destructively.
pub fn apply_contour_fields_layer(
    world: &mut TerrainWorld,
    params: &ContourFieldsParams,
    strength: f32,
    seed: u64,
) {
    let w = world.width;
    let d = world.depth;
    let strength = strength.clamp(0.0, 1.0);
    if strength <= 0.001 {
        return;
    }

    let s32 = (seed & 0xFFFF_FFFF) as u32;
    let rice_noise = Perlin::new(s32.wrapping_add(11));
    let warp_noise = Perlin::new(s32.wrapping_add(29));
    let wheat_noise = Perlin::new(s32.wrapping_add(53));
    let flower_noise = Perlin::new(s32.wrapping_add(89));
    let species_noise = Perlin::new(s32.wrapping_add(131));

    let step = params.step_height.clamp(1.0, 4.0);
    let mut rice_mask = vec![0.0f32; w * d];
    let mut quantized_y = vec![0i32; w * d];

    // 1. Contour-Following Stepped Rice Terraces on moderate hillsides (5°..34°)
    if params.rice_terraces_pct > 0.5 {
        let frac = (params.rice_terraces_pct / 100.0).clamp(0.0, 1.0);
        let thresh = 1.0 - frac;

        for z in 1..(d.saturating_sub(1)) {
            for x in 1..(w.saturating_sub(1)) {
                let idx = z * w + x;
                let h = world.heights[idx];
                let water = world.effective_water_level(x, z);
                let slope = world.slopes_deg[idx];

                if h <= water + 1.0
                    || h < params.min_altitude
                    || h > params.max_altitude
                    || slope < 4.5
                    || slope > 35.0
                {
                    continue;
                }

                // Avoid stomping explicit paths/rivers already painted on this column
                if world.painted_blocks[idx].is_some() {
                    continue;
                }

                let slope_w = smoothstep(4.5, 8.5, slope) * (1.0 - smoothstep(28.0, 35.0, slope));
                let region = if frac >= 0.99 {
                    1.0
                } else {
                    let n = (rice_noise.get([x as f64 * 0.015, z as f64 * 0.015]) as f32 * 0.5 + 0.5)
                        .clamp(0.0, 1.0);
                    smoothstep(thresh - 0.05, thresh + 0.08, n)
                };
                let mask = (region * slope_w * strength).clamp(0.0, 1.0);
                if mask < 0.05 {
                    continue;
                }

                // Subtle organic contour warp so terrace bands hug natural hillside ridges
                let warp = warp_noise.get([x as f64 * 0.035, z as f64 * 0.035]) as f32 * 0.55;
                let q = ((h + warp) / step).floor() * step;
                let blended = h + (q - h) * mask;
                world.heights[idx] = blended;
                rice_mask[idx] = mask;
                quantized_y[idx] = blended.round() as i32;
            }
        }

        // Second pass: form grass/moss bund retaining rims & recessed shallow water paddy basins!
        let snapshot_h = world.heights.clone();
        for z in 2..(d.saturating_sub(2)) {
            for x in 2..(w.saturating_sub(2)) {
                let idx = z * w + x;
                if rice_mask[idx] < 0.42 {
                    continue;
                }
                let my_y = snapshot_h[idx].round() as i32;
                let n_lo = snapshot_h[(z - 1) * w + x].round() as i32;
                let s_lo = snapshot_h[(z + 1) * w + x].round() as i32;
                let w_lo = snapshot_h[z * w + (x - 1)].round() as i32;
                let e_lo = snapshot_h[z * w + (x + 1)].round() as i32;

                // If any cardinal neighbor is lower, this cell is the outer grass retaining bund!
                let is_rim = n_lo < my_y || s_lo < my_y || w_lo < my_y || e_lo < my_y;
                if is_rim {
                    let moss = spatial_hash_01(x as u32, z as u32, s32 ^ 0xA51) < 0.28;
                    world.painted_blocks[idx] = Some(
                        if moss {
                            "minecraft:moss_block"
                        } else {
                            "minecraft:grass_block"
                        }
                        .to_string(),
                    );
                } else {
                    // Enclosed terrace interior -> lower floor by 1 and fill with shallow paddy water!
                    world.heights[idx] = (my_y - 1) as f32;
                    let clay = spatial_hash_01(x as u32, z as u32, s32 ^ 0xB73) < 0.22;
                    world.painted_blocks[idx] = Some(
                        if clay {
                            "minecraft:clay"
                        } else {
                            "minecraft:mud"
                        }
                        .to_string(),
                    );
                    world
                        .voxel_edits
                        .insert((x as i32, my_y, z as i32), "minecraft:water".to_string());
                }
            }
        }
    }

    // Recompute slopes after terrace quantization so wheat & flower placement reflects new ledges
    world.recompute_geometry_only();

    // 2. Terrain-Hugging Sweeping Wheat Fields (gentle slopes 0°..19°, outside rice paddies)
    let mut is_wheat = vec![false; w * d];
    if params.wheat_fields_pct > 0.5 {
        let frac = (params.wheat_fields_pct / 100.0).clamp(0.0, 1.0);
        let thresh = 1.0 - frac;

        for z in 2..(d.saturating_sub(2)) {
            for x in 2..(w.saturating_sub(2)) {
                let idx = z * w + x;
                if rice_mask[idx] >= 0.2 || world.painted_blocks[idx].is_some() {
                    continue;
                }
                let h = world.heights[idx];
                let water = world.effective_water_level(x, z);
                let slope = world.slopes_deg[idx];
                if h <= water + 1.0
                    || h < params.min_altitude
                    || h > params.max_altitude
                    || slope > 19.5
                {
                    continue;
                }

                // Avoid existing solid voxel edits (bridges, paths, landforms)
                let yi = h.round() as i32;
                if world.voxel_edits.contains_key(&(x as i32, yi + 1, z as i32))
                    || world.voxel_edits.contains_key(&(x as i32, yi, z as i32))
                {
                    continue;
                }

                let n = (wheat_noise.get([x as f64 * 0.017, z as f64 * 0.017]) as f32 * 0.5 + 0.5)
                    .clamp(0.0, 1.0);
                if frac < 0.99 && n < thresh {
                    continue;
                }

                // Organic patchwork parcel hedgerow borders
                let wx = x as f32 + warp_noise.get([x as f64 * 0.04, z as f64 * 0.04]) as f32 * 4.5;
                let wz = z as f32 + warp_noise.get([x as f64 * 0.04 + 7.1, z as f64 * 0.04 - 3.3]) as f32 * 4.5;
                let gx = wx.rem_euclid(26.0);
                let gz = wz.rem_euclid(26.0);
                if gx < 1.8 || gz < 1.8 {
                    // Narrow grassy border / farm track between crop parcels
                    if gx < 0.9 && spatial_hash_01(x as u32, z as u32, s32 ^ 0x411) < 0.45 {
                        world.painted_blocks[idx] = Some("minecraft:coarse_dirt".to_string());
                    }
                    continue;
                }

                is_wheat[idx] = true;
                // Periodic hydrated water pockets every 8 blocks so farmland stays moist in Minecraft!
                if x % 8 == 4 && z % 8 == 4 {
                    world.painted_blocks[idx] = Some("minecraft:dirt".to_string());
                    world
                        .voxel_edits
                        .insert((x as i32, yi, z as i32), "minecraft:water".to_string());
                } else {
                    world.painted_blocks[idx] = Some("minecraft:farmland[moisture=7]".to_string());
                    let mature = spatial_hash_01(x as u32, z as u32, s32 ^ 0x919) > 0.14;
                    let crop = if mature {
                        "minecraft:wheat[age=7]"
                    } else {
                        "minecraft:wheat[age=6]"
                    };
                    world
                        .voxel_edits
                        .insert((x as i32, yi + 1, z as i32), crop.to_string());
                }
            }
        }
    }

    // 3. Drifting Meadow Wildflowers (gentle-to-rolling terrain outside terraces & wheat fields)
    if params.flowers_pct > 0.5 {
        let frac = (params.flowers_pct / 100.0).clamp(0.0, 1.0);
        let thresh = 1.0 - frac * 0.85;
        let flower_species = [
            "minecraft:poppy",
            "minecraft:dandelion",
            "minecraft:cornflower",
            "minecraft:oxeye_daisy",
            "minecraft:azure_bluet",
        ];

        for z in 2..(d.saturating_sub(2)) {
            for x in 2..(w.saturating_sub(2)) {
                let idx = z * w + x;
                if rice_mask[idx] >= 0.15 || is_wheat[idx] || world.painted_blocks[idx].is_some() {
                    continue;
                }
                let h = world.heights[idx];
                let water = world.effective_water_level(x, z);
                let slope = world.slopes_deg[idx];
                if h <= water + 1.0
                    || h < params.min_altitude
                    || h > params.max_altitude
                    || slope > 26.0
                {
                    continue;
                }

                let yi = h.round() as i32;
                if world.voxel_edits.contains_key(&(x as i32, yi + 1, z as i32))
                    || world.voxel_edits.contains_key(&(x as i32, yi, z as i32))
                {
                    continue;
                }

                let patch = (flower_noise.get([x as f64 * 0.032, z as f64 * 0.032]) as f32 * 0.5 + 0.5)
                    .clamp(0.0, 1.0);
                if patch < thresh {
                    continue;
                }

                // Natural airy density within flower meadow patches
                let density = (0.18 + 0.46 * frac) * strength;
                if spatial_hash_01(x as u32, z as u32, s32 ^ 0xF10) > density {
                    continue;
                }

                let sp_n = (species_noise.get([x as f64 * 0.055, z as f64 * 0.055]) as f32 * 0.5 + 0.5)
                    .clamp(0.0, 0.999);
                let sp_idx = ((sp_n * flower_species.len() as f32) as usize)
                    .min(flower_species.len() - 1);
                world
                    .voxel_edits
                    .insert((x as i32, yi + 1, z as i32), flower_species[sp_idx].to_string());
            }
        }
    }
}
