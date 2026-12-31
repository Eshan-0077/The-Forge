use crate::world::biomes::biome_by_index;
use crate::world::groves::{apply_grove_scatter_layer, GroveScatterParams};
use crate::world::landforms::{
    apply_landforms_layer, apply_site_pad_layer, GeologicalLandformsParams, SitePadParams,
};
use crate::world::massing::{apply_massing_layer, MassingLayerParams};
use crate::world::material_rules::spatial_hash_01;
use crate::world::objects::PlacedObject;
use crate::world::paths::{evaluate_path, PathDraft};
use crate::world::splines::SplineCurve;
use crate::world::terraces::{apply_contour_fields_layer, ContourFieldsParams};
use crate::world::terrain::TerrainWorld;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

/// Non-destructive Spline-Carved River parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiverLayerParams {
    pub spline: SplineCurve,
    /// Half-width / full channel width in blocks (3..28)
    pub width: f32,
    /// Channel carve depth below banks in blocks (2..18)
    pub depth: f32,
    /// Smooth feathered bank transition beyond channel edge (2..22)
    pub bank_feather: f32,
    /// Water surface height offset below bank rim (default 1.0)
    pub water_recess: f32,
}

impl Default for RiverLayerParams {
    fn default() -> Self {
        Self {
            spline: SplineCurve::default(),
            width: 8.0,
            depth: 5.0,
            bank_feather: 6.0,
            water_recess: 1.0,
        }
    }
}

/// Non-destructive Auto-Polish pass: smooths jagged terrain spikes and scatters natural rocks & foliage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoPolishParams {
    /// Spike-smoothing strength [0.0..1.0]
    pub smooth_strength: f32,
    /// Natural rock/boulder scatter density [0.0..1.0]
    pub rock_density: f32,
    /// Biome-aware tree/foliage scatter density [0.0..1.0]
    pub foliage_density: f32,
}

impl Default for AutoPolishParams {
    fn default() -> Self {
        Self {
            smooth_strength: 0.45,
            rock_density: 0.35,
            foliage_density: 0.45,
        }
    }
}

/// Extensible non-destructive layer kind.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LayerKind {
    SplineRiver(RiverLayerParams),
    SplinePath(PathDraft),
    AutoPolish(AutoPolishParams),
    ContourFields(ContourFieldsParams),
    GeologicalLandforms(GeologicalLandformsParams),
    SitePad(SitePadParams),
    GroveScatter(GroveScatterParams),
    ArchitecturalMassing(MassingLayerParams),
}

impl LayerKind {
    pub fn category_badge(&self) -> &'static str {
        match self {
            Self::SplineRiver(_) => "River",
            Self::SplinePath(_) => "Path",
            Self::AutoPolish(_) => "Polish",
            Self::ContourFields(_) => "Fields",
            Self::GeologicalLandforms(_) => "3D SDF",
            Self::SitePad(_) => "Pad",
            Self::GroveScatter(_) => "Grove",
            Self::ArchitecturalMassing(_) => "Build",
        }
    }
}

/// A single toggleable, adjustable, reorderable non-destructive map layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldLayer {
    pub uid: u64,
    pub name: String,
    pub enabled: bool,
    /// Layer opacity/intensity multiplier in [0.0..1.0]
    pub strength: f32,
    pub seed: u64,
    pub kind: LayerKind,
}

impl WorldLayer {
    pub fn new(uid: u64, name: impl Into<String>, kind: LayerKind, seed: u64) -> Self {
        Self {
            uid,
            name: name.into(),
            enabled: true,
            strength: 1.0,
            seed,
            kind,
        }
    }
}

/// Generate live translucent 3D ghost preview voxels for an in-progress Spline River draft!
pub fn preview_river_voxels(
    world: &TerrainWorld,
    params: &RiverLayerParams,
) -> Vec<([i32; 3], [f32; 3])> {
    let samples = params.spline.sample_uniform(1.25);
    if samples.is_empty() {
        return Vec::new();
    }
    let half_w = (params.width * 0.5).max(1.5);
    let r_ceil = half_w.ceil() as i32;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for s in &samples {
        let cx = s.pos.x.round() as i32;
        let cz = s.pos.z.round() as i32;
        let base_y = world
            .sample_height_bilinear(s.pos.x, s.pos.z)
            .max(world.sea_level)
            .round() as i32;
        for dz in -r_ceil..=r_ceil {
            for dx in -r_ceil..=r_ceil {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= half_w {
                    let wx = cx + dx;
                    let wz = cz + dz;
                    if wx >= 1
                        && wx < world.width as i32 - 1
                        && wz >= 1
                        && wz < world.depth as i32 - 1
                        && seen.insert((wx, wz))
                    {
                        let col = if d > half_w * 0.72 {
                            [0.85, 0.78, 0.50] // Feathered bank highlight
                        } else {
                            [0.18, 0.68, 0.98] // Flowing water channel
                        };
                        out.push(([wx, base_y, wz], col));
                    }
                }
            }
        }
    }
    out
}

/// Apply a single enabled `WorldLayer` onto the active composed buffers of `TerrainWorld`.
pub fn apply_layer_to_world(world: &mut TerrainWorld, layer: &WorldLayer) {
    if !layer.enabled || layer.strength <= 0.001 {
        return;
    }
    match &layer.kind {
        LayerKind::SplineRiver(params) => apply_river_layer(world, params, layer.strength, layer.seed),
        LayerKind::SplinePath(draft) => apply_path_layer(world, draft),
        LayerKind::AutoPolish(params) => apply_auto_polish_layer(world, params, layer.strength, layer.seed),
        LayerKind::ContourFields(params) => {
            apply_contour_fields_layer(world, params, layer.strength, layer.seed)
        }
        LayerKind::GeologicalLandforms(params) => {
            apply_landforms_layer(world, params, layer.strength, layer.seed)
        }
        LayerKind::SitePad(params) => apply_site_pad_layer(world, params, layer.strength),
        LayerKind::GroveScatter(params) => {
            apply_grove_scatter_layer(world, params, layer.strength, layer.seed)
        }
        LayerKind::ArchitecturalMassing(params) => apply_massing_layer(world, params, layer.seed),
    }
}

/// Carve a natural winding river with smoothly feathered banks, monotonic downhill water profile,
/// and gravel/sand/clay/stone riverbeds!
fn apply_river_layer(
    world: &mut TerrainWorld,
    params: &RiverLayerParams,
    strength: f32,
    seed: u64,
) {
    let samples = params.spline.sample_uniform(1.0);
    if samples.len() < 2 {
        return;
    }

    // Compute smooth non-increasing (downhill) water surface from source -> mouth
    let mut water_profile: Vec<f32> = samples
        .iter()
        .map(|s| {
            let g = world.sample_height_bilinear(s.pos.x, s.pos.z);
            (g - params.water_recess).max(world.sea_level)
        })
        .collect();
    // Enforce monotonic downhill flow so rivers never flow uphill over bumps!
    for i in 1..water_profile.len() {
        water_profile[i] = water_profile[i].min(water_profile[i - 1]);
    }

    let half_w = (params.width * 0.5).max(1.5);
    let total_r = half_w + params.bank_feather.max(1.0);
    let r_ceil = total_r.ceil() as i32;
    let seed32 = (seed & 0xFFFF_FFFF) as u32;

    // Accumulate minimum distance & target water height per affected cell so overlapping segments blend seamlessly!
    let mut cell_best: std::collections::HashMap<(usize, usize), (f32, f32)> =
        std::collections::HashMap::new();

    for (si, s) in samples.iter().enumerate() {
        let wy_target = water_profile[si];
        // Slight widening from source (0.75x) toward river mouth (1.25x)
        let local_scale = 0.75 + 0.5 * s.t_global;
        let cx = s.pos.x.round() as i32;
        let cz = s.pos.z.round() as i32;
        let lr = (total_r * local_scale).ceil() as i32;
        let max_r = lr.min(r_ceil + 6);

        for dz in -max_r..=max_r {
            for dx in -max_r..=max_r {
                let wx = cx + dx;
                let wz = cz + dz;
                if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1
                {
                    continue;
                }
                let dist = ((dx * dx + dz * dz) as f32).sqrt() / local_scale;
                if dist <= total_r {
                    let key = (wx as usize, wz as usize);
                    let entry = cell_best.entry(key).or_insert((f32::MAX, wy_target));
                    if dist < entry.0 {
                        *entry = (dist, wy_target);
                    }
                }
            }
        }
    }

    for ((x, z), (dist, water_y)) in cell_best {
        let idx = z * world.width + x;
        let orig_h = world.heights[idx];

        let (target_h, bed_weight) = if dist <= half_w {
            // Smooth parabolic river channel trough
            let u = (dist / half_w).clamp(0.0, 1.0);
            let trough = (1.0 - u * u).powf(0.75);
            let carve_depth = params.depth * trough * strength;
            ((water_y - carve_depth).min(orig_h - carve_depth * 0.65), 1.0 - u * 0.5)
        } else {
            // Smooth cosine-feathered bank transition so edges NEVER look harshly cut out!
            let t = ((dist - half_w) / params.bank_feather.max(1.0)).clamp(0.0, 1.0);
            let blend = 0.5 * (1.0 + (t * std::f32::consts::PI).cos());
            let bank_target = water_y + 1.0 + (orig_h - (water_y + 1.0)) * (1.0 - blend * 0.72 * strength);
            (bank_target.min(orig_h), 0.0)
        };

        world.heights[idx] = (orig_h + (target_h - orig_h) * strength).clamp(-56.0, 308.0);

        if dist <= half_w + 1.2 {
            world.water_levels[idx] = world.water_levels[idx].max(water_y);
            // Natural riverbed & wet shoreline blocks (gravel, sand, clay, mossy cobble)
            if world.painted_blocks[idx].is_none() {
                let n = spatial_hash_01(x as u32, z as u32, seed32.wrapping_add(521));
                let blk = if bed_weight > 0.6 {
                    if n < 0.45 {
                        "minecraft:gravel"
                    } else if n < 0.72 {
                        "minecraft:sand"
                    } else if n < 0.88 {
                        "minecraft:clay"
                    } else {
                        "minecraft:cobblestone"
                    }
                } else if n < 0.55 {
                    "minecraft:sand"
                } else {
                    "minecraft:gravel"
                };
                world.painted_blocks[idx] = Some(blk.to_string());
            }
            world.biomes[idx] = 18; // minecraft:river
        }
    }
}

fn apply_path_layer(world: &mut TerrainWorld, draft: &PathDraft) {
    let eval = evaluate_path(world, draft);
    for ((x, z), h) in eval.height_edits {
        let idx = z * world.width + x;
        world.heights[idx] = h;
    }
    for ((x, z), blk) in eval.paint_edits {
        let idx = z * world.width + x;
        world.painted_blocks[idx] = Some(blk);
    }
    for ((x, y, z), blk) in eval.voxel_edits {
        world.voxel_edits.insert((x, y, z), blk);
    }
}

/// Auto-Polish layer: smooths jagged 1-block noise artifacts & scatters biome-appropriate rocks and foliage!
fn apply_auto_polish_layer(
    world: &mut TerrainWorld,
    params: &AutoPolishParams,
    strength: f32,
    seed: u64,
) {
    let w = world.width;
    let d = world.depth;

    // 1. Artifact-preserving selective smoothing (smooths sharp 1-block spikes without flattening broad hills)
    let smooth_amt = (params.smooth_strength * strength).clamp(0.0, 1.0);
    if smooth_amt > 0.02 {
        let src = world.heights.clone();
        for z in 1..(d - 1) {
            for x in 1..(w - 1) {
                let idx = z * w + x;
                let avg = (src[idx - 1] + src[idx + 1] + src[idx - w] + src[idx + w]) * 0.25;
                let diff = (src[idx] - avg).abs();
                // Only polish jagged micro-spikes or rough step noise
                if diff > 0.8 {
                    world.heights[idx] = src[idx] + (avg - src[idx]) * (smooth_amt * 0.6);
                }
            }
        }
    }

    // 2. Scatter natural boulders & biome-matched trees/foliage
    let mut rng = StdRng::seed_from_u64(seed.wrapping_add(991));
    let area = (w * d) as f32;
    let rock_attempts = ((area / 2800.0) * params.rock_density * strength) as usize;
    let tree_attempts = ((area / 1200.0) * params.foliage_density * strength) as usize;

    let min_dist_ok = |px: f32, pz: f32, min_d: f32, placed: &[PlacedObject]| -> bool {
        let r2 = min_d * min_d;
        !placed.iter().any(|o| {
            let dx = o.x - px;
            let dz = o.z - pz;
            dx * dx + dz * dz < r2
        })
    };

    for _ in 0..rock_attempts {
        let px = rng.gen_range(4.0..(w - 4) as f32);
        let pz = rng.gen_range(4.0..(d - 4) as f32);
        let ix = px as usize;
        let iz = pz as usize;
        let idx = iz * w + ix;
        let h = world.heights[idx];
        let wl = world.effective_water_level(ix, iz);
        let slope = world.slopes_deg[idx];
        if h > wl + 1.0 && slope > 10.0 && slope < 48.0 && min_dist_ok(px, pz, 10.0, &world.placed_objects) {
            let obj_id = if biome_by_index(world.biomes[idx]).id.contains("stony") {
                "basalt_spire"
            } else {
                "mossy_boulder"
            };
            if world.objects.contains_key(obj_id) {
                world.placed_objects.push(PlacedObject {
                    object_id: obj_id.to_string(),
                    x: px,
                    z: pz,
                    rotation: rng.gen_range(0..4),
                    y_offset: -1,
                });
            }
        }
    }

    for _ in 0..tree_attempts {
        let px = rng.gen_range(5.0..(w - 5) as f32);
        let pz = rng.gen_range(5.0..(d - 5) as f32);
        let ix = px as usize;
        let iz = pz as usize;
        let idx = iz * w + ix;
        let h = world.heights[idx];
        let wl = world.effective_water_level(ix, iz);
        let slope = world.slopes_deg[idx];
        // Don't plant trees on water, steep cliffs, or painted paths!
        if h <= wl + 1.5
            || slope > 28.0
            || world.painted_blocks[idx].is_some()
            || !min_dist_ok(px, pz, 9.0, &world.placed_objects)
        {
            continue;
        }
        let bid = biome_by_index(world.biomes[idx]).id.as_str();
        let tree_id = match bid {
            "minecraft:cherry_grove" => "cherry_blossom",
            "minecraft:jungle" => "jungle_canopy",
            "minecraft:taiga" | "minecraft:snowy_taiga" | "minecraft:snowy_peaks" => "alpine_spruce",
            "minecraft:mushroom_fields" => "giant_mushroom",
            "minecraft:desert" | "minecraft:badlands" | "minecraft:ocean" | "minecraft:warm_ocean" => continue,
            _ => {
                if rng.gen_bool(0.55) {
                    "custom_oak"
                } else {
                    "alpine_spruce"
                }
            }
        };
        if world.objects.contains_key(tree_id) {
            world.placed_objects.push(PlacedObject {
                object_id: tree_id.to_string(),
                x: px,
                z: pz,
                rotation: rng.gen_range(0..4),
                y_offset: -1,
            });
        }
    }
}
