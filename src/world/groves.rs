use crate::world::objects::{GroveCategory, PlacedObject};
use crate::world::terrain::TerrainWorld;
use noise::{NoiseFn, Perlin};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

/// Non-destructive Procedural Grove Scatter Layer parameters.
/// Scatters trees & props belonging to a Grove Category (or explicit custom asset list)
/// with organic forest clustering, waterline protection, slope limits, and root sinking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroveScatterParams {
    /// Target Grove Library category (Oak, Spruce, Birch, Cherry, Rocks, Custom).
    pub category: GroveCategory,
    /// Optional explicit asset ID subset; when empty, scatters all assets in `category`.
    #[serde(default)]
    pub asset_ids: Vec<String>,
    /// Overall grove coverage & spawn density [0.05..1.0].
    pub density: f32,
    /// Minimum horizontal spacing between trees/props in blocks [3.0..28.0].
    pub min_spacing: f32,
    /// Maximum terrain slope in degrees where grove assets can grow [5.0..60.0].
    pub max_slope: f32,
    /// Minimum altitude (blocks Y).
    pub min_altitude: f32,
    /// Maximum altitude (blocks Y).
    pub max_altitude: f32,
    /// Organic woodland clustering [0.0 = uniform spread, 1.0 = tight groves with clearings].
    pub cluster_patchiness: f32,
    /// Vertical root sink offset (default -1 so trunks seat firmly on slopes).
    pub y_sink: i32,
}

impl Default for GroveScatterParams {
    fn default() -> Self {
        Self {
            category: GroveCategory::Oak,
            asset_ids: Vec::new(),
            density: 0.45,
            min_spacing: 7.5,
            max_slope: 28.0,
            min_altitude: 63.0,
            max_altitude: 185.0,
            cluster_patchiness: 0.55,
            y_sink: -1,
        }
    }
}

/// Apply a non-destructive procedural grove scatter layer into `world.placed_objects`.
pub fn apply_grove_scatter_layer(
    world: &mut TerrainWorld,
    params: &GroveScatterParams,
    strength: f32,
    seed: u64,
) {
    let strength = strength.clamp(0.0, 1.0);
    if strength <= 0.01 || params.density <= 0.01 {
        return;
    }

    // Resolve eligible asset pool from world.objects
    let pool: Vec<String> = if !params.asset_ids.is_empty() {
        params
            .asset_ids
            .iter()
            .filter(|id| world.objects.contains_key(*id))
            .cloned()
            .collect()
    } else {
        world
            .object_order
            .iter()
            .filter(|id| {
                world
                    .objects
                    .get(*id)
                    .is_some_and(|obj| obj.grove_category() == params.category)
            })
            .cloned()
            .collect()
    };

    if pool.is_empty() {
        return;
    }

    let w = world.width as f32;
    let d = world.depth as f32;
    let spacing = params.min_spacing.clamp(2.5, 36.0);
    let min_dist_sq = spacing * spacing;
    let area = w * d;
    let target_attempts =
        ((area / (spacing * spacing)) * (0.4 + params.density * 2.2) * strength).round() as usize;
    let max_attempts = target_attempts.clamp(24, 6500);

    let mut rng = StdRng::seed_from_u64(seed ^ 0x670F_E123);
    let cluster = Perlin::new((seed & 0xFFFF_FFFF) as u32);
    let cluster_thresh = 0.12 + params.cluster_patchiness.clamp(0.0, 1.0) * 0.44;

    let mut added = Vec::new();

    for _ in 0..max_attempts {
        let px = rng.gen_range(2.0..(w - 2.0).max(2.5));
        let pz = rng.gen_range(2.0..(d - 2.0).max(2.5));
        let ix = px.round() as usize;
        let iz = pz.round() as usize;
        if ix >= world.width || iz >= world.depth {
            continue;
        }
        let idx = iz * world.width + ix;
        let h = world.heights[idx];
        let wl = world.effective_water_level(ix, iz);
        let slope = world.slopes_deg[idx];

        if h <= wl + 0.8
            || h < params.min_altitude
            || h > params.max_altitude
            || slope > params.max_slope
        {
            continue;
        }

        // Respect roads, farms, riverbeds, and manually painted plazas
        if let Some(ref painted) = world.painted_blocks[idx] {
            if !matches!(
                painted.as_str(),
                "minecraft:grass_block" | "minecraft:podzol" | "minecraft:moss_block"
            ) {
                continue;
            }
        }

        // Avoid crowding explicit 3D voxel structures/crops right at this column
        let yi = h.round() as i32;
        if world.voxel_edits.contains_key(&(ix as i32, yi + 1, iz as i32)) {
            continue;
        }

        // Organic woodland cluster mask
        if params.cluster_patchiness > 0.02 {
            let n = (cluster.get([px as f64 * 0.022, pz as f64 * 0.022]) as f32 * 0.5 + 0.5)
                .clamp(0.0, 1.0);
            if n < cluster_thresh {
                continue;
            }
        }

        // Enforce minimum spacing against both existing props and newly added grove trees
        let too_close_existing = world.placed_objects.iter().any(|o| {
            let dx = o.x - px;
            let dz = o.z - pz;
            dx * dx + dz * dz < min_dist_sq
        });
        if too_close_existing {
            continue;
        }
        let too_close_new = added.iter().any(|o: &PlacedObject| {
            let dx = o.x - px;
            let dz = o.z - pz;
            dx * dx + dz * dz < min_dist_sq
        });
        if too_close_new {
            continue;
        }

        let pick = &pool[rng.gen_range(0..pool.len())];
        added.push(PlacedObject {
            object_id: pick.clone(),
            x: px,
            z: pz,
            rotation: rng.gen_range(0..4),
            y_offset: params.y_sink,
        });
    }

    world.placed_objects.extend(added);
}
