use crate::world::material_rules::spatial_hash_01;
use crate::world::terrain::TerrainWorld;
use glam::Vec3;
use noise::{NoiseFn, Perlin};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// FWGEN-style 3D SDF Macro Geological Landforms parameters.
/// Uses genuine 3D signed distance fields + noise deformation writing directly into `voxel_edits`,
/// enabling real volumetric overhangs and natural stone arches with open air underneath!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeologicalLandformsParams {
    /// Layered rock outcrops protruding from slopes and plains [0.0..1.0].
    pub outcrops: f32,
    /// Towering weathered stone/deepslate monolith spires [0.0..1.0].
    pub monoliths: f32,
    /// 3D cantilevered cliff overhangs with carved air undercuts [0.0..1.0].
    pub overhanging_cliffs: f32,
    /// 3D volumetric natural rock arches with open air underneath [0.0..1.0].
    pub natural_arches: f32,
    /// Global feature scale multiplier [0.5..2.0].
    pub scale: f32,
}

impl Default for GeologicalLandformsParams {
    fn default() -> Self {
        Self {
            outcrops: 0.45,
            monoliths: 0.30,
            overhanging_cliffs: 0.40,
            natural_arches: 0.35,
            scale: 1.0,
        }
    }
}

/// Shape of a Parametric Site Flattening build pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PadShape {
    Circle,
    Square,
}

impl PadShape {
    pub fn all() -> &'static [Self] {
        &[Self::Circle, Self::Square]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Circle => "Circular Pad",
            Self::Square => "Square Pad",
        }
    }
}

/// Parametric Site Flattening Pad parameters (Auto-Y snapping + smooth feathered falloff).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SitePadParams {
    pub shape: PadShape,
    pub center_x: f32,
    pub center_z: f32,
    /// Inner flat build plateau radius (half-width for square) in blocks.
    pub radius: f32,
    /// Smooth feathered falloff transition width outside the flat plateau in blocks.
    pub feather: f32,
    /// Automatically snap elevation to the optimal local ground height!
    pub auto_y: bool,
    /// Explicit target elevation (used when `auto_y == false`).
    pub target_y: f32,
    /// Optional block override painted onto the flat pad surface (`None` keeps natural auto-texturing).
    pub surface_block: Option<String>,
}

impl Default for SitePadParams {
    fn default() -> Self {
        Self {
            shape: PadShape::Circle,
            center_x: 128.0,
            center_z: 128.0,
            radius: 14.0,
            feather: 10.0,
            auto_y: true,
            target_y: 64.0,
            surface_block: None,
        }
    }
}

/// Signed distance from `(x, z)` to the pad center metric (`<= radius` is flat plateau).
#[inline]
fn pad_metric(dx: f32, dz: f32, shape: PadShape) -> f32 {
    match shape {
        PadShape::Circle => (dx * dx + dz * dz).sqrt(),
        PadShape::Square => dx.abs().max(dz.abs()),
    }
}

/// Compute the optimal local terrain elevation (`Auto Y`) for a site pad footprint.
/// Uses the trimmed median across the pad footprint and avoids accidental flooding when `auto_ocean` is on.
pub fn compute_auto_pad_y(world: &TerrainWorld, params: &SitePadParams) -> f32 {
    let r = params.radius.clamp(2.0, 80.0);
    let r_i = r.ceil() as i32;
    let cx = params.center_x.round() as i32;
    let cz = params.center_z.round() as i32;

    let mut samples = Vec::new();
    let step = (r_i / 6).max(1);
    let mut dz = -r_i;
    while dz <= r_i {
        let mut dx = -r_i;
        while dx <= r_i {
            if pad_metric(dx as f32, dz as f32, params.shape) <= r {
                let wx = cx + dx;
                let wz = cz + dz;
                if wx >= 0 && wx < world.width as i32 && wz >= 0 && wz < world.depth as i32 {
                    samples.push(world.height_at(wx as usize, wz as usize));
                }
            }
            dx += step;
        }
        dz += step;
    }

    if samples.is_empty() {
        return world.sea_level + 2.0;
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = samples[samples.len() / 2];
    let max_h = *samples.last().unwrap_or(&median);

    // If the site touches dry land and Auto-Ocean is active, keep the build pad dry above sea level
    let snapped = if world.auto_ocean && max_h >= world.sea_level + 0.5 && median < world.sea_level + 1.0 {
        world.sea_level + 1.0
    } else {
        median
    };
    snapped.round()
}

/// Generate translucent 3D ghost preview voxels for a Parametric Site Flattening Pad.
pub fn preview_site_pad_voxels(
    world: &TerrainWorld,
    params: &SitePadParams,
) -> Vec<([i32; 3], [f32; 3])> {
    let y = if params.auto_y {
        compute_auto_pad_y(world, params)
    } else {
        params.target_y.round()
    } as i32;

    let r = params.radius.clamp(2.0, 64.0);
    let f = params.feather.clamp(1.0, 36.0);
    let outer = r + f;
    let max_i = outer.ceil() as i32;
    let cx = params.center_x.round() as i32;
    let cz = params.center_z.round() as i32;

    let mut out = Vec::new();
    let step = if outer > 30.0 { 2 } else { 1 };
    let mut dz = -max_i;
    while dz <= max_i {
        let mut dx = -max_i;
        while dx <= max_i {
            let dist = pad_metric(dx as f32, dz as f32, params.shape);
            if dist <= outer {
                let wx = cx + dx;
                let wz = cz + dz;
                if wx >= 0 && wx < world.width as i32 && wz >= 0 && wz < world.depth as i32 {
                    if dist <= r {
                        // Inner flat build plateau (crisp emerald/cyan!)
                        let col = if dist >= r - 1.4 {
                            [0.25, 0.98, 0.72]
                        } else {
                            [0.22, 0.84, 0.68]
                        };
                        out.push(([wx, y, wz], col));
                    } else if (dist - outer).abs() <= 1.3 || (dx + dz).rem_euclid(3) == 0 {
                        // Feathered slope blend skirt (soft golden preview)
                        let t = ((dist - r) / f).clamp(0.0, 1.0);
                        let blend = 0.5 * (1.0 + (t * std::f32::consts::PI).cos());
                        let gh = world.height_at(wx as usize, wz as usize);
                        let py = (gh + (y as f32 - gh) * blend).round() as i32;
                        out.push(([wx, py, wz], [0.95, 0.82, 0.32]));
                    }
                }
            }
            dx += step;
        }
        dz += step;
    }
    out
}

/// Apply a non-destructive Parametric Site Flattening Pad with Auto-Y & cosine-feathered edge transitions.
pub fn apply_site_pad_layer(world: &mut TerrainWorld, params: &SitePadParams, strength: f32) {
    let strength = strength.clamp(0.0, 1.0);
    if strength <= 0.001 {
        return;
    }
    let target_y = if params.auto_y {
        compute_auto_pad_y(world, params)
    } else {
        params.target_y
    };

    let r = params.radius.clamp(2.0, 80.0);
    let f = params.feather.clamp(1.0, 48.0);
    let outer = r + f;
    let cx = params.center_x;
    let cz = params.center_z;

    let min_x = (cx - outer).floor().max(0.0) as usize;
    let max_x = (cx + outer).ceil().min((world.width - 1) as f32) as usize;
    let min_z = (cz - outer).floor().max(0.0) as usize;
    let max_z = (cz + outer).ceil().min((world.depth - 1) as f32) as usize;

    for z in min_z..=max_z {
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let dz = z as f32 - cz;
            let dist = pad_metric(dx, dz, params.shape);
            if dist > outer {
                continue;
            }
            let falloff = if dist <= r {
                1.0
            } else {
                let t = ((dist - r) / f).clamp(0.0, 1.0);
                0.5 * (1.0 + (t * std::f32::consts::PI).cos())
            };
            let w = falloff * strength;
            let idx = z * world.width + x;
            world.heights[idx] = world.heights[idx] + (target_y - world.heights[idx]) * w;

            if dist <= r && w > 0.75 {
                if let Some(ref blk) = params.surface_block {
                    world.painted_blocks[idx] = Some(blk.clone());
                }
            }
        }
    }

    // Clear scattered trees/rocks inside the buildable plateau so the site is immediately build-ready
    world.placed_objects.retain(|o| {
        let d = pad_metric(o.x - cx, o.z - cz, params.shape);
        d > r + 1.5
    });
}

/// Apply 3D SDF Macro Geological Landforms (Outcrops, Monoliths, Overhanging Cliffs, Natural Arches).
pub fn apply_landforms_layer(
    world: &mut TerrainWorld,
    params: &GeologicalLandformsParams,
    strength: f32,
    seed: u64,
) {
    let strength = strength.clamp(0.0, 1.0);
    if strength <= 0.01 {
        return;
    }

    let w = world.width as i32;
    let d = world.depth as i32;
    let area_scale = ((w * d) as f32 / (128.0 * 128.0)).clamp(0.35, 10.0);
    let scale = params.scale.clamp(0.5, 2.0);
    let mut rng = StdRng::seed_from_u64(seed ^ 0x51D_F0A7);
    let perlin = Perlin::new((seed & 0xFFFF_FFFF) as u32);

    let mut placed_centers: Vec<(f32, f32, f32)> = Vec::new();
    let is_clear = |cx: f32, cz: f32, clearance: f32, list: &[(f32, f32, f32)]| -> bool {
        !list.iter().any(|&(ox, oz, or)| {
            let dist = ((cx - ox).powi(2) + (cz - oz).powi(2)).sqrt();
            dist < (clearance + or)
        })
    };

    // 1. Natural 3D Arches (iconic stone spans with guaranteed open air underneath!)
    if params.natural_arches > 0.02 {
        let target_count =
            ((params.natural_arches * strength * 3.0 * area_scale.sqrt()).ceil() as usize)
                .clamp(1, 14);
        for _ in 0..(target_count * 12) {
            if placed_centers.len() >= target_count {
                break;
            }
            let margin = (18.0 * scale) as i32;
            if w <= margin * 2 + 4 || d <= margin * 2 + 4 {
                break;
            }
            let cx = rng.gen_range(margin..(w - margin)) as f32;
            let cz = rng.gen_range(margin..(d - margin)) as f32;
            let gh = world.sample_height_bilinear(cx, cz);
            if gh < world.sea_level - 1.0 {
                continue;
            }
            if !is_clear(cx, cz, 18.0 * scale, &placed_centers) {
                continue;
            }
            let span = rng.gen_range(15.0..24.0) * scale;
            let arch_h = rng.gen_range(9.5..15.5) * scale;
            let tube_r = rng.gen_range(2.3..3.4) * scale;
            let angle = rng.gen_range(0.0..std::f32::consts::TAU);
            build_natural_arch_sdf(world, &perlin, cx, cz, span, arch_h, tube_r, angle, seed);
            placed_centers.push((cx, cz, span * 0.6));
        }
    }

    // 2. Overhanging Cliffs (cantilevered 3D cliff brows + carved air caves underneath!)
    if params.overhanging_cliffs > 0.02 {
        let target_count =
            ((params.overhanging_cliffs * strength * 4.0 * area_scale.sqrt()).ceil() as usize)
                .clamp(1, 18);
        let mut created = 0usize;

        // Gather steep cliff candidates first (falling back to ridge crests / dry land)
        let mut cliff_candidates: Vec<(i32, i32, f32)> = Vec::new();
        let step = 4usize;
        let margin = 12usize;
        let mut z = margin;
        while z + margin < world.depth {
            let mut x = margin;
            while x + margin < world.width {
                let idx = z * world.width + x;
                let h = world.heights[idx];
                if h >= world.sea_level + 1.0 && world.slopes_deg[idx] >= 22.0 {
                    cliff_candidates.push((x as i32, z as i32, world.slopes_deg[idx]));
                }
                x += step;
            }
            z += step;
        }
        cliff_candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

        for &(cx_i, cz_i, _) in &cliff_candidates {
            if created >= target_count {
                break;
            }
            let cx = cx_i as f32;
            let cz = cz_i as f32;
            if !is_clear(cx, cz, 14.0 * scale, &placed_centers) {
                continue;
            }
            let idx = cz_i as usize * world.width + cx_i as usize;
            let n = world.normals[idx];
            let dir_x = n[0];
            let dir_z = n[2];
            let len = (dir_x * dir_x + dir_z * dir_z).sqrt().max(1e-4);
            let dir = (dir_x / len, dir_z / len);
            let reach = rng.gen_range(6.5..10.5) * scale;
            let width = rng.gen_range(8.0..14.0) * scale;
            build_overhanging_cliff_sdf(world, &perlin, cx, cz, dir, reach, width, seed);
            placed_centers.push((cx, cz, width * 0.6));
            created += 1;
        }

        // If terrain is mostly flat (e.g. FlatGrassY64), still create dramatic cantilevered bluff ledges!
        let mut attempts = 0;
        while created < target_count && attempts < target_count * 10 {
            attempts += 1;
            let margin_i = (14.0 * scale) as i32;
            if w <= margin_i * 2 + 4 || d <= margin_i * 2 + 4 {
                break;
            }
            let cx = rng.gen_range(margin_i..(w - margin_i)) as f32;
            let cz = rng.gen_range(margin_i..(d - margin_i)) as f32;
            if world.sample_height_bilinear(cx, cz) < world.sea_level + 0.5 {
                continue;
            }
            if !is_clear(cx, cz, 14.0 * scale, &placed_centers) {
                continue;
            }
            let ang = rng.gen_range(0.0..std::f32::consts::TAU);
            let reach = rng.gen_range(6.0..9.5) * scale;
            let width = rng.gen_range(7.0..12.0) * scale;
            build_overhanging_cliff_sdf(
                world,
                &perlin,
                cx,
                cz,
                (ang.cos(), ang.sin()),
                reach,
                width,
                seed,
            );
            placed_centers.push((cx, cz, width * 0.6));
            created += 1;
        }
    }

    // 3. Monoliths (dramatic towering weathered stone spires anchored deep into terrain)
    if params.monoliths > 0.02 {
        let target_count =
            ((params.monoliths * strength * 5.0 * area_scale.sqrt()).ceil() as usize).clamp(1, 22);
        let mut created = 0usize;
        for _ in 0..(target_count * 10) {
            if created >= target_count {
                break;
            }
            let margin = (10.0 * scale) as i32;
            if w <= margin * 2 + 4 || d <= margin * 2 + 4 {
                break;
            }
            let cx = rng.gen_range(margin..(w - margin)) as f32;
            let cz = rng.gen_range(margin..(d - margin)) as f32;
            if world.sample_height_bilinear(cx, cz) < world.sea_level + 0.5 {
                continue;
            }
            if !is_clear(cx, cz, 10.0 * scale, &placed_centers) {
                continue;
            }
            let height = rng.gen_range(13.0..24.0) * scale;
            let base_r = rng.gen_range(2.6..4.6) * scale;
            let tilt_x = rng.gen_range(-0.18..0.18);
            let tilt_z = rng.gen_range(-0.18..0.18);
            build_monolith_sdf(world, &perlin, cx, cz, height, base_r, tilt_x, tilt_z, seed);
            placed_centers.push((cx, cz, base_r * 1.8));
            created += 1;
        }
    }

    // 4. Layered Rock Outcrops (angled sedimentary ledges protruding naturally from hills/plains)
    if params.outcrops > 0.02 {
        let target_count =
            ((params.outcrops * strength * 10.0 * area_scale.sqrt()).ceil() as usize).clamp(2, 48);
        let mut created = 0usize;
        for _ in 0..(target_count * 8) {
            if created >= target_count {
                break;
            }
            let margin = (8.0 * scale) as i32;
            if w <= margin * 2 + 4 || d <= margin * 2 + 4 {
                break;
            }
            let cx = rng.gen_range(margin..(w - margin)) as f32;
            let cz = rng.gen_range(margin..(d - margin)) as f32;
            if world.sample_height_bilinear(cx, cz) < world.sea_level + 0.5 {
                continue;
            }
            if !is_clear(cx, cz, 6.5 * scale, &placed_centers) {
                continue;
            }
            let rx = rng.gen_range(3.5..6.8) * scale;
            let ry = rng.gen_range(2.8..5.5) * scale;
            let rz = rng.gen_range(2.5..4.8) * scale;
            let ang = rng.gen_range(0.0..std::f32::consts::TAU);
            build_outcrop_sdf(world, &perlin, cx, cz, rx, ry, rz, ang, seed);
            placed_centers.push((cx, cz, rx.max(rz) * 0.9));
            created += 1;
        }
    }
}

/// Pick weathered stratified rock block for 3D SDF geological landforms.
fn pick_geology_block(x: i32, y: i32, z: i32, is_top: bool, is_dark: bool, seed: u64) -> &'static str {
    let h = spatial_hash_01(
        x.wrapping_add(y * 7) as u32,
        z.wrapping_sub(y * 13) as u32,
        seed as u32,
    );
    if is_top {
        if h < 0.45 {
            "minecraft:grass_block"
        } else if h < 0.72 {
            "minecraft:moss_block"
        } else {
            "minecraft:andesite"
        }
    } else if is_dark {
        if y.rem_euclid(5) == 0 {
            "minecraft:tuff"
        } else if h < 0.45 {
            "minecraft:deepslate"
        } else if h < 0.78 {
            "minecraft:cobbled_deepslate"
        } else {
            "minecraft:basalt"
        }
    } else if y.rem_euclid(6) == 0 {
        "minecraft:andesite"
    } else if h < 0.52 {
        "minecraft:stone"
    } else if h < 0.74 {
        "minecraft:andesite"
    } else if h < 0.88 {
        "minecraft:cobblestone"
    } else {
        "minecraft:tuff"
    }
}

/// Build a true 3D volumetric Natural Stone Arch using a parabolic arc-tube SDF + 3D noise crags,
/// guaranteeing real open air directly beneath the spanning rock bridge!
fn build_natural_arch_sdf(
    world: &mut TerrainWorld,
    perlin: &Perlin,
    cx: f32,
    cz: f32,
    span: f32,
    arch_height: f32,
    tube_r: f32,
    angle: f32,
    seed: u64,
) {
    let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
    let perp = Vec3::new(-dir.z, 0.0, dir.x);
    let half_span = span * 0.5;

    let foot_a_x = cx - dir.x * half_span;
    let foot_a_z = cz - dir.z * half_span;
    let foot_b_x = cx + dir.x * half_span;
    let foot_b_z = cz + dir.z * half_span;
    let base_y = world
        .sample_height_bilinear(foot_a_x, foot_a_z)
        .min(world.sample_height_bilinear(foot_b_x, foot_b_z))
        .min(world.sample_height_bilinear(cx, cz));

    let bound_xz = (half_span + tube_r + 3.0).ceil() as i32;
    let y_min = (base_y - 3.0).floor() as i32;
    let y_max = (base_y + arch_height + tube_r + 3.0).ceil() as i32;

    let mut solid_voxels: HashSet<(i32, i32, i32)> = HashSet::new();

    for dz in -bound_xz..=bound_xz {
        for dx in -bound_xz..=bound_xz {
            let wx = cx.round() as i32 + dx;
            let wz = cz.round() as i32 + dz;
            if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1 {
                continue;
            }
            let rel = Vec3::new(wx as f32 - cx, 0.0, wz as f32 - cz);
            let along = rel.dot(dir); // [-half_span .. half_span]
            let across = rel.dot(perp);

            if along.abs() > half_span + tube_r + 2.5 || across.abs() > tube_r + 2.5 {
                continue;
            }

            let u = (along / half_span).clamp(-1.15, 1.15);
            // Parabolic arch centerline height (thick abutments at ends, slender dramatic crown!)
            let crown_y = base_y + arch_height * (1.0 - u * u).max(0.0);
            let local_r = tube_r * (1.0 + 0.42 * u * u);
            let ground_here = world.height_at(wx as usize, wz as usize).round() as i32;

            for wy in y_min..=y_max {
                if wy < world.min_y + 2 || wy >= world.max_y - 2 {
                    continue;
                }
                let n3 = perlin.get([
                    wx as f64 * 0.14,
                    wy as f64 * 0.14,
                    wz as f64 * 0.14,
                ]) as f32;

                // Distance to the parabolic arch centerline (or vertical abutment pillars at |u| > 0.72)
                let dy_arc = wy as f32 - crown_y;
                let dist_arc = (dy_arc * dy_arc + across * across).sqrt() - local_r + n3 * 1.15;

                // Anchor pillars smoothly down into the ground at both ends of the arch
                let dist_pillar = if u.abs() >= 0.65 && (wy as f32) <= crown_y + 1.0 {
                    let foot_along = along.abs() - half_span * 0.92;
                    let pr = tube_r * 1.32;
                    (foot_along * foot_along + across * across).sqrt() - pr + n3 * 1.0
                } else {
                    100.0
                };

                let sdf = dist_arc.min(dist_pillar);
                if sdf <= 0.0 {
                    solid_voxels.insert((wx, wy, wz));
                } else if u.abs() < 0.62
                    && across.abs() < tube_r * 1.35
                    && (wy as f32) < crown_y - local_r * 0.75
                    && wy > ground_here - 2
                    && wy <= ground_here + 1
                {
                    // Carve guaranteed clear air underneath the arch even if crossing a small ridge!
                    world
                        .voxel_edits
                        .insert((wx, wy, wz), "minecraft:air".to_string());
                }
            }
        }
    }

    // Write solid arch voxels with grassy/mossy crown dressing on exposed tops
    for &(vx, vy, vz) in &solid_voxels {
        let is_top = !solid_voxels.contains(&(vx, vy + 1, vz));
        let bid = pick_geology_block(vx, vy, vz, is_top, false, seed ^ 0xA4C4);
        world.voxel_edits.insert((vx, vy, vz), bid.to_string());
    }
}

/// Build a true 3D Overhanging Cliff brow projecting horizontally out into open air,
/// paired with a carved concave `"minecraft:air"` undercut beneath it!
fn build_overhanging_cliff_sdf(
    world: &mut TerrainWorld,
    perlin: &Perlin,
    cx: f32,
    cz: f32,
    out_dir: (f32, f32),
    reach: f32,
    width: f32,
    seed: u64,
) {
    let dir = Vec3::new(out_dir.0, 0.0, out_dir.1).normalize_or_zero();
    let perp = Vec3::new(-dir.z, 0.0, dir.x);
    let base_y = world.sample_height_bilinear(cx, cz);
    let brow_y = base_y + 7.5; // Overhang canopy height above base!
    let half_w = width * 0.5;
    let bound = (reach.max(half_w) + 5.0).ceil() as i32;

    let mut solid_voxels: HashSet<(i32, i32, i32)> = HashSet::new();

    for dz in -bound..=bound {
        for dx in -bound..=bound {
            let wx = cx.round() as i32 + dx;
            let wz = cz.round() as i32 + dz;
            if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1 {
                continue;
            }
            let rel = Vec3::new(wx as f32 - cx, 0.0, wz as f32 - cz);
            let fwd = rel.dot(dir); // negative = cliff spine behind, positive = protruding overhang!
            let side = rel.dot(perp);
            if side.abs() > half_w + 2.5 || fwd < -reach * 0.7 || fwd > reach + 2.5 {
                continue;
            }

            let gh = world.height_at(wx as usize, wz as usize);
            let y_lo = (gh.min(base_y) - 2.0).floor() as i32;
            let y_hi = (brow_y + 5.5).ceil() as i32;

            for wy in y_lo..=y_hi {
                if wy < world.min_y + 2 || wy >= world.max_y - 2 {
                    continue;
                }
                let n3 = perlin.get([
                    wx as f64 * 0.16,
                    wy as f64 * 0.16,
                    wz as f64 * 0.16,
                ]) as f32;

                // 1. Rear cliff anchor wall (supports the overhang cleanly down into terrain)
                let back_sdf = ((fwd + reach * 0.25) / (reach * 0.38)).powi(2)
                    + (side / half_w).powi(2)
                    + ((wy as f32 - (base_y + 4.0)) / 7.0).powi(2)
                    - 1.0
                    + n3 * 0.25;

                // 2. Cantilevered upper overhang canopy jutting outward over open air!
                let canopy_y = brow_y + (fwd / reach).clamp(0.0, 1.0) * 1.4;
                let canopy_sdf = ((fwd - reach * 0.35) / (reach * 0.72)).powi(2)
                    + (side / (half_w * 0.95)).powi(2)
                    + ((wy as f32 - canopy_y) / 2.6).powi(2)
                    - 1.0
                    + n3 * 0.28;

                // 3. Concave carved undercut cave pocket underneath the brow
                let undercut_sdf = ((fwd - reach * 0.28) / (reach * 0.56)).powi(2)
                    + (side / (half_w * 0.72)).powi(2)
                    + ((wy as f32 - (base_y + 2.6)) / 3.2).powi(2)
                    - 1.0;

                if undercut_sdf < 0.0 && wy as f32 > base_y + 0.2 && wy as f32 <= canopy_y - 2.2 {
                    world
                        .voxel_edits
                        .insert((wx, wy, wz), "minecraft:air".to_string());
                } else if canopy_sdf < 0.0 || back_sdf < 0.0 {
                    solid_voxels.insert((wx, wy, wz));
                }
            }
        }
    }

    for &(vx, vy, vz) in &solid_voxels {
        let is_top = !solid_voxels.contains(&(vx, vy + 1, vz));
        let bid = pick_geology_block(vx, vy, vz, is_top, false, seed ^ 0xC11F);
        world.voxel_edits.insert((vx, vy, vz), bid.to_string());
    }
}

/// Build a towering tapered 3D stone/deepslate Monolith spire anchored deep into the terrain.
fn build_monolith_sdf(
    world: &mut TerrainWorld,
    perlin: &Perlin,
    cx: f32,
    cz: f32,
    height: f32,
    base_r: f32,
    tilt_x: f32,
    tilt_z: f32,
    seed: u64,
) {
    let base_y = world.sample_height_bilinear(cx, cz);
    let bound = (base_r + height * tilt_x.abs().max(tilt_z.abs()) + 4.0).ceil() as i32;
    let y_lo = (base_y - 4.0).floor() as i32;
    let y_hi = (base_y + height + 2.0).ceil() as i32;

    let mut solid_voxels: HashSet<(i32, i32, i32)> = HashSet::new();

    for dz in -bound..=bound {
        for dx in -bound..=bound {
            let wx = cx.round() as i32 + dx;
            let wz = cz.round() as i32 + dz;
            if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1 {
                continue;
            }
            for wy in y_lo..=y_hi {
                if wy < world.min_y + 2 || wy >= world.max_y - 2 {
                    continue;
                }
                let t = ((wy as f32 - base_y) / height).clamp(-0.2, 1.05);
                if t > 1.0 {
                    continue;
                }
                let spine_x = cx + (wy as f32 - base_y).max(0.0) * tilt_x;
                let spine_z = cz + (wy as f32 - base_y).max(0.0) * tilt_z;
                let r_here = base_r * (1.0 - t.max(0.0) * 0.78).max(0.45);
                let dist = ((wx as f32 - spine_x).powi(2) + (wz as f32 - spine_z).powi(2)).sqrt();
                let n3 = perlin.get([
                    wx as f64 * 0.18,
                    wy as f64 * 0.11,
                    wz as f64 * 0.18,
                ]) as f32;
                if dist - r_here + n3 * 1.15 <= 0.0 {
                    solid_voxels.insert((wx, wy, wz));
                }
            }
        }
    }

    for &(vx, vy, vz) in &solid_voxels {
        let is_top = !solid_voxels.contains(&(vx, vy + 1, vz));
        let bid = pick_geology_block(vx, vy, vz, is_top, true, seed ^ 0x3010);
        world.voxel_edits.insert((vx, vy, vz), bid.to_string());
    }
}

/// Build an angled layered sedimentary Rock Outcrop protruding organically from terrain.
fn build_outcrop_sdf(
    world: &mut TerrainWorld,
    perlin: &Perlin,
    cx: f32,
    cz: f32,
    rx: f32,
    ry: f32,
    rz: f32,
    angle: f32,
    seed: u64,
) {
    let base_y = world.sample_height_bilinear(cx, cz);
    let ca = angle.cos();
    let sa = angle.sin();
    let bound = (rx.max(rz) + 3.0).ceil() as i32;
    let y_lo = (base_y - 3.0).floor() as i32;
    let y_hi = (base_y + ry + 3.0).ceil() as i32;

    let mut solid_voxels: HashSet<(i32, i32, i32)> = HashSet::new();
    for dz in -bound..=bound {
        for dx in -bound..=bound {
            let wx = cx.round() as i32 + dx;
            let wz = cz.round() as i32 + dz;
            if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1 {
                continue;
            }
            let lx = dx as f32 * ca - dz as f32 * sa;
            let lz = dx as f32 * sa + dz as f32 * ca;
            for wy in y_lo..=y_hi {
                if wy < world.min_y + 2 || wy >= world.max_y - 2 {
                    continue;
                }
                // Slanted geological bedding plane tilt
                let ly = (wy as f32 - base_y) - lx * 0.28;
                let n3 = perlin.get([
                    wx as f64 * 0.20,
                    wy as f64 * 0.20,
                    wz as f64 * 0.20,
                ]) as f32;
                let ell = (lx / rx).powi(2) + (ly / ry).powi(2) + (lz / rz).powi(2) - 1.0 + n3 * 0.32;
                if ell <= 0.0 {
                    solid_voxels.insert((wx, wy, wz));
                }
            }
        }
    }

    for &(vx, vy, vz) in &solid_voxels {
        let is_top = !solid_voxels.contains(&(vx, vy + 1, vz));
        let bid = pick_geology_block(vx, vy, vz, is_top, false, seed ^ 0x007C);
        world.voxel_edits.insert((vx, vy, vz), bid.to_string());
    }
}
