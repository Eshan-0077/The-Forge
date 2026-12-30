use crate::assets::brushes::BrushAlpha;
use crate::world::erosion::{apply_hydraulic_erosion, ErosionParams};
use crate::world::objects::PlacedObject;
use crate::world::terrain::TerrainWorld;
use rand::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    RaiseLower,
    Smooth,
    Flatten,
    Terrace,
    StampBrush,
    HydraulicErode,
    RiverWater,
    BlockPaint,
    BiomePaint,
    ObjectScatter,
}

impl ToolKind {
    pub fn all() -> &'static [Self] {
        &[
            Self::RaiseLower,
            Self::Smooth,
            Self::Flatten,
            Self::Terrace,
            Self::StampBrush,
            Self::HydraulicErode,
            Self::RiverWater,
            Self::BlockPaint,
            Self::BiomePaint,
            Self::ObjectScatter,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RaiseLower => "Raise / Lower",
            Self::Smooth => "Smooth",
            Self::Flatten => "Flatten",
            Self::Terrace => "Terrace / Strata",
            Self::StampBrush => "Alpha Stamp",
            Self::HydraulicErode => "Erosion Brush",
            Self::RiverWater => "River / Lake",
            Self::BlockPaint => "Paint Block",
            Self::BiomePaint => "Paint Biome",
            Self::ObjectScatter => "Scatter 3D Objects",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::RaiseLower => "LMB: Raise  |  Shift+LMB: Lower",
            Self::Smooth => "LMB: Smooth terrain height",
            Self::Flatten => "LMB: Level toward sampled height",
            Self::Terrace => "LMB: Step terrain into geological terraces",
            Self::StampBrush => "LMB: Stamp active alpha brush  |  Shift+LMB: Carve",
            Self::HydraulicErode => "LMB: Carve realistic rain gullies under brush",
            Self::RiverWater => "LMB: Carve riverbed & fill water  |  Shift+LMB: Dry",
            Self::BlockPaint => "LMB: Paint selected block  |  Shift+LMB: Restore Auto-Texture",
            Self::BiomePaint => "LMB: Paint selected Minecraft biome",
            Self::ObjectScatter => "LMB: Place/scatter 3D objects  |  Shift+LMB: Erase objects",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushFalloff {
    Smooth,
    Linear,
    Sharp,
    Plateau,
    ActiveAlpha,
}

impl BrushFalloff {
    pub fn all() -> &'static [Self] {
        &[
            Self::Smooth,
            Self::Linear,
            Self::Sharp,
            Self::Plateau,
            Self::ActiveAlpha,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth Cosine",
            Self::Linear => "Linear Cone",
            Self::Sharp => "Sharp Peak",
            Self::Plateau => "Flat Plateau",
            Self::ActiveAlpha => "Custom Alpha Brush",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrushSettings {
    pub tool: ToolKind,
    pub radius: f32,
    pub strength: f32,
    pub falloff: BrushFalloff,
    pub rotation_deg: f32,
    pub terrace_step: f32,
    pub flatten_height: f32,
    pub selected_block: String,
    pub selected_biome: u8,
    pub selected_object_id: String,
    pub scatter_spacing: f32,
    pub scatter_max_slope: f32,
    pub scatter_sink: i32,
    pub active_alpha_index: usize,
    pub erosion_seed_counter: u64,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            tool: ToolKind::RaiseLower,
            radius: 28.0,
            strength: 0.65,
            falloff: BrushFalloff::Smooth,
            rotation_deg: 0.0,
            terrace_step: 8.0,
            flatten_height: 75.0,
            selected_block: "minecraft:snow_block".to_string(),
            selected_biome: 7, // Cherry Grove
            selected_object_id: "alpine_spruce".to_string(),
            scatter_spacing: 9.0,
            scatter_max_slope: 34.0,
            scatter_sink: -1,
            active_alpha_index: 0,
            erosion_seed_counter: 1,
        }
    }
}

/// Apply a single sculpting/painting/scattering dab at `(cx, cz)`.
pub fn apply_brush_dab(
    world: &mut TerrainWorld,
    settings: &mut BrushSettings,
    brushes: &[BrushAlpha],
    cx: f32,
    cz: f32,
    invert: bool,
    dt: f32,
) {
    let r = settings.radius.max(1.5);
    let r_ceil = r.ceil() as i32;
    let min_x = ((cx.floor() as i32) - r_ceil).max(0) as usize;
    let max_x = ((cx.ceil() as i32) + r_ceil).min((world.width - 1) as i32) as usize;
    let min_z = ((cz.floor() as i32) - r_ceil).max(0) as usize;
    let max_z = ((cz.ceil() as i32) + r_ceil).min((world.depth - 1) as i32) as usize;

    let alpha_brush = brushes.get(settings.active_alpha_index);
    let rot_rad = settings.rotation_deg.to_radians();
    let sign = if invert { -1.0 } else { 1.0 };
    let dt_scale = (dt * 22.0).clamp(0.25, 2.5);

    let eval_weight = |x: usize, z: usize, force_alpha: bool| -> f32 {
        let dx = x as f32 - cx;
        let dz = z as f32 - cz;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist > r {
            return 0.0;
        }
        let t = (dist / r).clamp(0.0, 1.0);
        if force_alpha || settings.falloff == BrushFalloff::ActiveAlpha {
            if let Some(ab) = alpha_brush {
                return ab.sample_rotated(dx / r, dz / r, rot_rad);
            }
        }
        match settings.falloff {
            BrushFalloff::Smooth | BrushFalloff::ActiveAlpha => {
                0.5 * (1.0 + (t * std::f32::consts::PI).cos())
            }
            BrushFalloff::Linear => 1.0 - t,
            BrushFalloff::Sharp => (1.0 - t).powi(3),
            BrushFalloff::Plateau => {
                if t < 0.65 {
                    1.0
                } else {
                    1.0 - ((t - 0.65) / 0.35)
                }
            }
        }
    };

    let mut height_modified = false;
    let mut color_only_modified = false;

    match settings.tool {
        ToolKind::RaiseLower => {
            let amp = settings.strength * 2.2 * dt_scale * sign;
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, false);
                    if w > 0.0001 {
                        let idx = z * world.width + x;
                        world.heights[idx] = (world.heights[idx] + w * amp).clamp(-56.0, 308.0);
                    }
                }
            }
            height_modified = true;
        }
        ToolKind::StampBrush => {
            let amp = settings.strength * 3.8 * dt_scale * sign;
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, true);
                    if w > 0.0001 {
                        let idx = z * world.width + x;
                        world.heights[idx] = (world.heights[idx] + w * amp).clamp(-56.0, 308.0);
                    }
                }
            }
            height_modified = true;
        }
        ToolKind::Smooth => {
            let copy = world.heights.clone();
            let blend = (settings.strength * 0.45 * dt_scale).clamp(0.05, 0.85);
            for z in min_z.max(1)..=max_z.min(world.depth - 2) {
                for x in min_x.max(1)..=max_x.min(world.width - 2) {
                    let w = eval_weight(x, z, false);
                    if w > 0.0001 {
                        let idx = z * world.width + x;
                        let avg = (copy[idx - 1]
                            + copy[idx + 1]
                            + copy[idx - world.width]
                            + copy[idx + world.width]
                            + copy[idx] * 2.0)
                            / 6.0;
                        world.heights[idx] = copy[idx] + (avg - copy[idx]) * (w * blend);
                    }
                }
            }
            height_modified = true;
        }
        ToolKind::Flatten => {
            let target = settings.flatten_height;
            let blend = (settings.strength * 0.35 * dt_scale).clamp(0.05, 0.85);
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, false);
                    if w > 0.0001 {
                        let idx = z * world.width + x;
                        world.heights[idx] += (target - world.heights[idx]) * (w * blend);
                    }
                }
            }
            height_modified = true;
        }
        ToolKind::Terrace => {
            let step = settings.terrace_step.max(2.0);
            let blend = (settings.strength * 0.35 * dt_scale).clamp(0.05, 0.8);
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, false);
                    if w > 0.0001 {
                        let idx = z * world.width + x;
                        let h = world.heights[idx];
                        let snapped = (h / step).round() * step;
                        world.heights[idx] = h + (snapped - h) * (w * blend);
                    }
                }
            }
            height_modified = true;
        }
        ToolKind::HydraulicErode => {
            settings.erosion_seed_counter = settings.erosion_seed_counter.wrapping_add(1);
            let params = ErosionParams {
                droplets: ((r * r * 1.4) as usize).clamp(400, 6000),
                max_steps: 36,
                erode_speed: 0.25 * settings.strength.clamp(0.2, 2.0),
                deposit_speed: 0.25 * settings.strength.clamp(0.2, 2.0),
                seed: settings.erosion_seed_counter.wrapping_mul(7919),
                ..Default::default()
            };
            apply_hydraulic_erosion(
                &mut world.heights,
                world.width,
                world.depth,
                params,
                Some((cx, cz, r)),
            );
            height_modified = true;
        }
        ToolKind::RiverWater => {
            let carve = settings.strength * 1.6 * dt_scale;
            let base_water = world.sample_height_bilinear(cx, cz).max(world.sea_level) + 1.0;
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, false);
                    if w > 0.0001 {
                        let idx = z * world.width + x;
                        if invert {
                            world.water_levels[idx] = world.sea_level;
                        } else {
                            world.heights[idx] = (world.heights[idx] - w * carve).clamp(-56.0, 308.0);
                            if w > 0.25 {
                                world.water_levels[idx] = world.water_levels[idx].max(base_water);
                            }
                        }
                    }
                }
            }
            height_modified = true;
        }
        ToolKind::BlockPaint => {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, false);
                    if w > 0.18 {
                        let idx = z * world.width + x;
                        if invert {
                            world.painted_blocks[idx] = None;
                        } else {
                            world.painted_blocks[idx] = Some(settings.selected_block.clone());
                        }
                    }
                }
            }
            color_only_modified = true;
        }
        ToolKind::BiomePaint => {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let w = eval_weight(x, z, false);
                    if w > 0.15 {
                        let idx = z * world.width + x;
                        world.biomes[idx] = settings.selected_biome;
                    }
                }
            }
            color_only_modified = true;
        }
        ToolKind::ObjectScatter => {
            if invert {
                let r_sq = r * r;
                let before = world.placed_objects.len();
                world.placed_objects.retain(|o| {
                    let dx = o.x - cx;
                    let dz = o.z - cz;
                    dx * dx + dz * dz > r_sq
                });
                if world.placed_objects.len() != before {
                    world.objects_revision += 1;
                }
            } else if world.objects.contains_key(&settings.selected_object_id) {
                let mut rng = rand::thread_rng();
                let attempts = ((r * settings.strength * 0.45) as usize).clamp(1, 14);
                let min_dist_sq = settings.scatter_spacing.max(2.0).powi(2);
                let mut added = false;

                for _ in 0..attempts {
                    let angle = rng.gen_range(0.0..std::f32::consts::TAU);
                    let dist = rng.gen::<f32>().sqrt() * r;
                    let px = cx + angle.cos() * dist;
                    let pz = cz + angle.sin() * dist;
                    if px < 2.0
                        || px >= (world.width - 3) as f32
                        || pz < 2.0
                        || pz >= (world.depth - 3) as f32
                    {
                        continue;
                    }
                    let ix = px.round() as usize;
                    let iz = pz.round() as usize;
                    let idx = iz * world.width + ix;
                    let h = world.heights[idx];
                    let wl = world.water_levels[idx].max(world.sea_level);
                    if h < wl || world.slopes_deg[idx] > settings.scatter_max_slope {
                        continue;
                    }
                    let too_close = world.placed_objects.iter().any(|existing| {
                        let dx = existing.x - px;
                        let dz = existing.z - pz;
                        dx * dx + dz * dz < min_dist_sq
                    });
                    if !too_close {
                        world.placed_objects.push(PlacedObject {
                            object_id: settings.selected_object_id.clone(),
                            x: px,
                            z: pz,
                            rotation: rng.gen_range(0..4),
                            y_offset: settings.scatter_sink,
                        });
                        added = true;
                    }
                }
                if added {
                    world.objects_revision += 1;
                }
            }
        }
    }

    if height_modified {
        world.recompute_all_cached();
    } else if color_only_modified {
        world.recompute_colors_only();
    }
}
