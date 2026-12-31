use crate::world::blocks::block_color;
use glam::{EulerRot, Mat4, Vec3};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// A single voxel inside a 3D schematic / model / editable object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxelCell {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectCategory {
    Tree,
    Rock,
    Ruin,
    Structure,
    ImportedModel,
    CustomSchematic,
}

impl ObjectCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "Trees & Flora",
            Self::Rock => "Rocks & Boulders",
            Self::Ruin => "Ruins & Props",
            Self::Structure => "Structures",
            Self::ImportedModel => "3D Models (.obj / .glb / .stl)",
            Self::CustomSchematic => "Schematics (.schem / .bo2)",
        }
    }
}

/// Categorized Grove & Prop Library grouping (FWGEN-style asset groups).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroveCategory {
    Oak,
    Spruce,
    Birch,
    Cherry,
    Rocks,
    Custom,
}

impl GroveCategory {
    pub fn all() -> &'static [Self] {
        &[
            Self::Oak,
            Self::Spruce,
            Self::Birch,
            Self::Cherry,
            Self::Rocks,
            Self::Custom,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Oak => "Oak",
            Self::Spruce => "Spruce",
            Self::Birch => "Birch",
            Self::Cherry => "Cherry",
            Self::Rocks => "Rocks",
            Self::Custom => "Custom",
        }
    }
}

/// Reusable 3D Minecraft voxel asset (from `.obj`, `.glb`, `.stl`, `.schem`, `.bp`, `.bo2`, or procedural preset).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxelObject {
    pub id: String,
    pub name: String,
    pub category: ObjectCategory,
    pub source: String,
    pub voxels: Vec<VoxelCell>,
    pub min_bounds: [i32; 3],
    pub max_bounds: [i32; 3],
    pub accent_color: [f32; 3],
    /// Optional explicit grove category override (`None` = auto-detected from name & blocks).
    #[serde(default)]
    pub grove_tag: Option<GroveCategory>,
}

impl VoxelObject {
    pub fn from_voxels(
        id: impl Into<String>,
        name: impl Into<String>,
        category: ObjectCategory,
        source: impl Into<String>,
        voxels: Vec<VoxelCell>,
    ) -> Self {
        let mut min_b = [i32::MAX; 3];
        let mut max_b = [i32::MIN; 3];
        let mut color_sum = [0.0f32; 3];
        let mut count = 0.0f32;

        for v in &voxels {
            min_b[0] = min_b[0].min(v.x);
            min_b[1] = min_b[1].min(v.y);
            min_b[2] = min_b[2].min(v.z);
            max_b[0] = max_b[0].max(v.x);
            max_b[1] = max_b[1].max(v.y);
            max_b[2] = max_b[2].max(v.z);
            let c = block_color(&v.block_id);
            color_sum[0] += c[0];
            color_sum[1] += c[1];
            color_sum[2] += c[2];
            count += 1.0;
        }

        if voxels.is_empty() {
            min_b = [0, 0, 0];
            max_b = [0, 0, 0];
        }

        let accent_color = if count > 0.0 {
            [
                color_sum[0] / count,
                color_sum[1] / count,
                color_sum[2] / count,
            ]
        } else {
            [0.4, 0.7, 0.4]
        };

        Self {
            id: id.into(),
            name: name.into(),
            category,
            source: source.into(),
            voxels,
            min_bounds: min_b,
            max_bounds: max_b,
            accent_color,
            grove_tag: None,
        }
    }

    pub fn dimensions(&self) -> [i32; 3] {
        [
            (self.max_bounds[0] - self.min_bounds[0] + 1).max(0),
            (self.max_bounds[1] - self.min_bounds[1] + 1).max(0),
            (self.max_bounds[2] - self.min_bounds[2] + 1).max(0),
        ]
    }

    /// Total vertical height of this asset in Minecraft blocks.
    pub fn height_blocks(&self) -> i32 {
        self.dimensions()[1]
    }

    /// Resolve which Grove Library category this asset belongs to (respecting manual `grove_tag` override,
    /// otherwise auto-detecting from asset name and block composition).
    pub fn grove_category(&self) -> GroveCategory {
        if let Some(tag) = self.grove_tag {
            return tag;
        }
        if self.category == ObjectCategory::Rock {
            return GroveCategory::Rocks;
        }
        if matches!(
            self.category,
            ObjectCategory::ImportedModel | ObjectCategory::Structure | ObjectCategory::Ruin
        ) {
            return GroveCategory::Custom;
        }
        let lower_name = format!("{} {}", self.id, self.name).to_ascii_lowercase();
        if lower_name.contains("birch") {
            return GroveCategory::Birch;
        }
        if lower_name.contains("spruce") || lower_name.contains("pine") || lower_name.contains("fir") {
            return GroveCategory::Spruce;
        }
        if lower_name.contains("cherry") || lower_name.contains("sakura") {
            return GroveCategory::Cherry;
        }
        if lower_name.contains("oak") {
            return GroveCategory::Oak;
        }
        if lower_name.contains("rock") || lower_name.contains("boulder") || lower_name.contains("stone") {
            return GroveCategory::Rocks;
        }

        // Fallback: inspect actual block composition for imported `.schem` / `.bp` trees!
        let (mut oak, mut spruce, mut birch, mut cherry, mut stone) = (0usize, 0usize, 0usize, 0usize, 0usize);
        for v in &self.voxels {
            let b = v.block_id.as_str();
            if b.contains("oak_log") || b.contains("oak_leaves") {
                oak += 1;
            } else if b.contains("spruce_log") || b.contains("spruce_leaves") {
                spruce += 1;
            } else if b.contains("birch_log") || b.contains("birch_leaves") {
                birch += 1;
            } else if b.contains("cherry_log") || b.contains("cherry_leaves") {
                cherry += 1;
            } else if b.contains("stone") || b.contains("andesite") || b.contains("basalt") || b.contains("deepslate") {
                stone += 1;
            }
        }
        let best = [
            (oak, GroveCategory::Oak),
            (spruce, GroveCategory::Spruce),
            (birch, GroveCategory::Birch),
            (cherry, GroveCategory::Cherry),
        ]
        .into_iter()
        .max_by_key(|(c, _)| *c);
        if let Some((cnt, cat)) = best {
            if cnt >= 4 {
                return cat;
            }
        }
        if stone >= self.voxels.len() / 2 && !self.voxels.is_empty() {
            return GroveCategory::Rocks;
        }
        GroveCategory::Custom
    }
}

/// Lightweight scattered prop instance (trees/rocks brushed onto terrain).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlacedObject {
    pub object_id: String,
    pub x: f32,
    pub z: f32,
    pub rotation: u8,
    pub y_offset: i32,
}

impl PlacedObject {
    #[inline]
    pub fn rotate_xz(&self, dx: i32, dz: i32) -> (i32, i32) {
        match self.rotation & 3 {
            0 => (dx, dz),
            1 => (-dz, dx),
            2 => (-dx, -dz),
            _ => (dz, -dx),
        }
    }
}

/// Blender-style live, non-destructive 3D Scene Object inside the Minecraft world!
/// Supports arbitrary 3D position, Pitch/Yaw/Roll rotation, per-axis scale, mirroring,
/// block material remapping, and Tab Edit Mode voxel sculpting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneObject {
    pub uid: u64,
    pub name: String,
    pub source_asset_id: String,
    pub visible: bool,
    pub position: [f32; 3],
    /// Pitch (X), Yaw (Y), Roll (Z) in degrees
    pub rotation_deg: [f32; 3],
    /// Scale multiplier per axis (default [1.0, 1.0, 1.0])
    pub scale: [f32; 3],
    pub mirror_x: bool,
    pub mirror_z: bool,
    /// Live block material remapping (original block ID -> replacement block ID)
    pub block_remaps: HashMap<String, String>,
    /// Populated when edited directly in Blender-style Edit Mode (overrides `source_asset_id` voxels)
    pub custom_voxels: Option<Vec<VoxelCell>>,
}

impl SceneObject {
    pub fn new(uid: u64, name: impl Into<String>, asset_id: impl Into<String>, pos: Vec3) -> Self {
        Self {
            uid,
            name: name.into(),
            source_asset_id: asset_id.into(),
            visible: true,
            position: [pos.x.round(), pos.y.round(), pos.z.round()],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            mirror_x: false,
            mirror_z: false,
            block_remaps: HashMap::new(),
            custom_voxels: None,
        }
    }

    pub fn base_voxels<'a>(&'a self, library: &'a HashMap<String, VoxelObject>) -> &'a [VoxelCell] {
        if let Some(ref custom) = self.custom_voxels {
            custom.as_slice()
        } else if let Some(asset) = library.get(&self.source_asset_id) {
            asset.voxels.as_slice()
        } else {
            &[]
        }
    }

    pub fn ensure_custom_voxels(&mut self, library: &HashMap<String, VoxelObject>) {
        if self.custom_voxels.is_none() {
            let src = library
                .get(&self.source_asset_id)
                .map(|a| a.voxels.clone())
                .unwrap_or_default();
            self.custom_voxels = Some(src);
        }
    }

    /// Model-to-world transform matrix for this scene object.
    pub fn model_matrix(&self) -> Mat4 {
        let sx = self.scale[0].clamp(0.1, 10.0) * if self.mirror_x { -1.0 } else { 1.0 };
        let sy = self.scale[1].clamp(0.1, 10.0);
        let sz = self.scale[2].clamp(0.1, 10.0) * if self.mirror_z { -1.0 } else { 1.0 };
        let rot = glam::Quat::from_euler(
            EulerRot::YXZ,
            self.rotation_deg[1].to_radians(),
            self.rotation_deg[0].to_radians(),
            self.rotation_deg[2].to_radians(),
        );
        Mat4::from_scale_rotation_translation(
            Vec3::new(sx, sy, sz),
            rot,
            Vec3::from_array(self.position),
        )
    }

    /// Compute transformed world-space integer voxels `(wx, wy, wz, block_id)` using inverse-mapping
    /// so arbitrary rotations & scaling never leave holes between blocks!
    pub fn resolve_world_voxels(
        &self,
        library: &HashMap<String, VoxelObject>,
    ) -> Vec<(i32, i32, i32, String)> {
        let src = self.base_voxels(library);
        if src.is_empty() {
            return Vec::new();
        }

        let is_identity_rot_scale = self.rotation_deg[0].abs() < 0.01
            && self.rotation_deg[1].abs() < 0.01
            && self.rotation_deg[2].abs() < 0.01
            && (self.scale[0] - 1.0).abs() < 0.01
            && (self.scale[1] - 1.0).abs() < 0.01
            && (self.scale[2] - 1.0).abs() < 0.01
            && !self.mirror_x
            && !self.mirror_z;

        let remap = |bid: &str| -> String {
            self.block_remaps
                .get(bid)
                .cloned()
                .unwrap_or_else(|| bid.to_string())
        };

        if is_identity_rot_scale {
            let ox = self.position[0].round() as i32;
            let oy = self.position[1].round() as i32;
            let oz = self.position[2].round() as i32;
            return src
                .iter()
                .map(|c| (ox + c.x, oy + c.y, oz + c.z, remap(&c.block_id)))
                .collect();
        }

        // Build lookup map of local voxels and compute local AABB
        let mut local_map: HashMap<(i32, i32, i32), &str> = HashMap::with_capacity(src.len());
        let mut min_l = Vec3::splat(f32::MAX);
        let mut max_l = Vec3::splat(f32::MIN);
        for c in src {
            local_map.insert((c.x, c.y, c.z), c.block_id.as_str());
            min_l = min_l.min(Vec3::new(c.x as f32, c.y as f32, c.z as f32));
            max_l = max_l.max(Vec3::new(c.x as f32, c.y as f32, c.z as f32));
        }

        let mat = self.model_matrix();
        let inv = mat.inverse();

        // Transform the 8 corners of the local AABB to find tight world AABB
        let mut w_min = Vec3::splat(f32::MAX);
        let mut w_max = Vec3::splat(f32::MIN);
        for &cx in &[min_l.x - 0.5, max_l.x + 0.5] {
            for &cy in &[min_l.y - 0.5, max_l.y + 0.5] {
                for &cz in &[min_l.z - 0.5, max_l.z + 0.5] {
                    let wp = mat.transform_point3(Vec3::new(cx, cy, cz));
                    w_min = w_min.min(wp);
                    w_max = w_max.max(wp);
                }
            }
        }

        let min_x = w_min.x.floor() as i32;
        let max_x = w_max.x.ceil() as i32;
        let min_y = w_min.y.floor() as i32;
        let max_y = w_max.y.ceil() as i32;
        let min_z = w_min.z.floor() as i32;
        let max_z = w_max.z.ceil() as i32;

        // Safety cap on volume iteration for giant scale factors
        let vol = ((max_x - min_x + 1).max(0) as i64)
            * ((max_y - min_y + 1).max(0) as i64)
            * ((max_z - min_z + 1).max(0) as i64);

        if vol > 2_000_000 {
            // Forward-splat fallback if user scaled an enormous object to 10x
            let mut dedup: HashMap<(i32, i32, i32), String> = HashMap::new();
            for c in src {
                let wp = mat.transform_point3(Vec3::new(c.x as f32, c.y as f32, c.z as f32));
                dedup.insert(
                    (wp.x.round() as i32, wp.y.round() as i32, wp.z.round() as i32),
                    remap(&c.block_id),
                );
            }
            return dedup
                .into_iter()
                .map(|((x, y, z), b)| (x, y, z, b))
                .collect();
        }

        let mut out = Vec::with_capacity(src.len());
        for wy in min_y..=max_y {
            for wz in min_z..=max_z {
                for wx in min_x..=max_x {
                    let lp = inv.transform_point3(Vec3::new(wx as f32, wy as f32, wz as f32));
                    let key = (lp.x.round() as i32, lp.y.round() as i32, lp.z.round() as i32);
                    if let Some(&bid) = local_map.get(&key) {
                        out.push((wx, wy, wz, remap(bid)));
                    }
                }
            }
        }
        out
    }

    /// World-space bounding box `(min, max)` for selection wireframe & gizmo positioning.
    pub fn world_bounds(&self, library: &HashMap<String, VoxelObject>) -> (Vec3, Vec3) {
        let src = self.base_voxels(library);
        if src.is_empty() {
            let p = Vec3::from_array(self.position);
            return (p - Vec3::splat(1.0), p + Vec3::splat(1.0));
        }
        let mut min_l = Vec3::splat(f32::MAX);
        let mut max_l = Vec3::splat(f32::MIN);
        for c in src {
            min_l = min_l.min(Vec3::new(c.x as f32, c.y as f32, c.z as f32));
            max_l = max_l.max(Vec3::new(c.x as f32 + 1.0, c.y as f32 + 1.0, c.z as f32 + 1.0));
        }
        let mat = self.model_matrix();
        let mut w_min = Vec3::splat(f32::MAX);
        let mut w_max = Vec3::splat(f32::MIN);
        for &cx in &[min_l.x, max_l.x] {
            for &cy in &[min_l.y, max_l.y] {
                for &cz in &[min_l.z, max_l.z] {
                    let wp = mat.transform_point3(Vec3::new(cx, cy, cz));
                    w_min = w_min.min(wp);
                    w_max = w_max.max(wp);
                }
            }
        }
        (w_min, w_max)
    }

    /// Edit Mode: set or add a voxel in local object coordinates.
    pub fn edit_set_voxel(
        &mut self,
        library: &HashMap<String, VoxelObject>,
        lx: i32,
        ly: i32,
        lz: i32,
        block_id: String,
    ) {
        self.ensure_custom_voxels(library);
        if let Some(ref mut vox) = self.custom_voxels {
            if let Some(existing) = vox.iter_mut().find(|c| c.x == lx && c.y == ly && c.z == lz) {
                existing.block_id = block_id;
            } else {
                vox.push(VoxelCell {
                    x: lx,
                    y: ly,
                    z: lz,
                    block_id,
                });
            }
        }
    }

    /// Edit Mode: remove a voxel in local object coordinates.
    pub fn edit_remove_voxel(
        &mut self,
        library: &HashMap<String, VoxelObject>,
        lx: i32,
        ly: i32,
        lz: i32,
    ) -> bool {
        self.ensure_custom_voxels(library);
        if let Some(ref mut vox) = self.custom_voxels {
            let before = vox.len();
            vox.retain(|c| !(c.x == lx && c.y == ly && c.z == lz));
            return vox.len() != before;
        }
        false
    }

    /// Edit Mode: flood-replace all connected voxels matching the clicked block material.
    pub fn edit_flood_replace(
        &mut self,
        library: &HashMap<String, VoxelObject>,
        start: (i32, i32, i32),
        new_block: &str,
    ) -> usize {
        self.ensure_custom_voxels(library);
        let Some(ref mut vox) = self.custom_voxels else {
            return 0;
        };
        let mut idx_map: HashMap<(i32, i32, i32), usize> = HashMap::with_capacity(vox.len());
        for (i, c) in vox.iter().enumerate() {
            idx_map.insert((c.x, c.y, c.z), i);
        }
        let Some(&start_idx) = idx_map.get(&start) else {
            return 0;
        };
        let target_block = vox[start_idx].block_id.clone();
        if target_block == new_block {
            return 0;
        }

        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(start);
        visited.insert(start);
        let mut replaced = 0usize;

        while let Some((x, y, z)) = queue.pop_front() {
            if let Some(&i) = idx_map.get(&(x, y, z)) {
                if vox[i].block_id == target_block {
                    vox[i].block_id = new_block.to_string();
                    replaced += 1;
                    for (dx, dy, dz) in [
                        (1, 0, 0),
                        (-1, 0, 0),
                        (0, 1, 0),
                        (0, -1, 0),
                        (0, 0, 1),
                        (0, 0, -1),
                    ] {
                        let nb = (x + dx, y + dy, z + dz);
                        if !visited.contains(&nb) && idx_map.contains_key(&nb) {
                            visited.insert(nb);
                            queue.push_back(nb);
                        }
                    }
                }
            }
        }
        replaced
    }

    /// Raycast in world space against this object's transformed voxels.
    /// Returns `(world_voxel_pos, hit_face_normal, local_voxel_pos, block_id)`.
    pub fn raycast_voxels(
        &self,
        library: &HashMap<String, VoxelObject>,
        origin: Vec3,
        dir: Vec3,
    ) -> Option<([i32; 3], [i32; 3], [i32; 3], String)> {
        let dir = dir.normalize_or_zero();
        if dir.length_squared() < 1e-6 {
            return None;
        }
        let inv = self.model_matrix().inverse();
        let src = self.base_voxels(library);
        let mut local_map: HashMap<(i32, i32, i32), &str> = HashMap::with_capacity(src.len());
        for c in src {
            local_map.insert((c.x, c.y, c.z), c.block_id.as_str());
        }

        let (bmin, bmax) = self.world_bounds(library);
        let expanded_min = bmin - Vec3::splat(2.0);
        let expanded_max = bmax + Vec3::splat(2.0);

        let (t_start, t_end) = ray_aabb_intersect(origin, dir, expanded_min, expanded_max)?;
        let mut t = t_start.max(0.1);
        let step = 0.25f32;
        let mut prev_world = [i32::MIN; 3];

        while t <= t_end {
            let p = origin + dir * t;
            let wx = p.x.floor() as i32;
            let wy = p.y.floor() as i32;
            let wz = p.z.floor() as i32;
            let lp = inv.transform_point3(Vec3::new(wx as f32, wy as f32, wz as f32));
            let lx = lp.x.round() as i32;
            let ly = lp.y.round() as i32;
            let lz = lp.z.round() as i32;
            if let Some(&bid) = local_map.get(&(lx, ly, lz)) {
                let normal = if prev_world[0] != i32::MIN {
                    [
                        (prev_world[0] - wx).clamp(-1, 1),
                        (prev_world[1] - wy).clamp(-1, 1),
                        (prev_world[2] - wz).clamp(-1, 1),
                    ]
                } else {
                    [0, 1, 0]
                };
                let effective = self
                    .block_remaps
                    .get(bid)
                    .cloned()
                    .unwrap_or_else(|| bid.to_string());
                return Some(([wx, wy, wz], normal, [lx, ly, lz], effective));
            }
            prev_world = [wx, wy, wz];
            t += step;
        }
        None
    }

    /// Collect all unique block IDs used in this object (for the Material Remapper UI).
    pub fn unique_block_ids(&self, library: &HashMap<String, VoxelObject>) -> Vec<String> {
        let mut set: HashSet<&str> = HashSet::new();
        for c in self.base_voxels(library) {
            set.insert(c.block_id.as_str());
        }
        let mut out: Vec<String> = set.into_iter().map(|s| s.to_string()).collect();
        out.sort();
        out
    }
}

pub fn ray_aabb_intersect(origin: Vec3, dir: Vec3, bmin: Vec3, bmax: Vec3) -> Option<(f32, f32)> {
    let mut tmin = 0.0f32;
    let mut tmax = 5000.0f32;
    for i in 0..3 {
        let o = origin[i];
        let d = dir[i];
        if d.abs() < 1e-6 {
            if o < bmin[i] || o > bmax[i] {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (bmin[i] - o) * inv_d;
            let mut t2 = (bmax[i] - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some((tmin, tmax))
}

/// Build the rich built-in procedural 3D object library (trees, rocks, ruins, structures).
pub fn builtin_voxel_objects() -> Vec<VoxelObject> {
    vec![
        generate_alpine_spruce("alpine_spruce", "Alpine Spruce Pine", 101),
        generate_oak_tree("custom_oak", "Ancient Broadleaf Oak", 202),
        generate_birch_tree("silver_birch", "Silver Birch Tree", 252),
        generate_cherry_tree("cherry_blossom", "Cherry Blossom Tree", 303),
        generate_jungle_giant("jungle_canopy", "Jungle Canopy Giant", 404),
        generate_mossy_boulder("mossy_boulder", "Mossy Granite Boulder", 505),
        generate_basalt_spire("basalt_spire", "Volcanic Basalt Spire", 606),
        generate_ancient_ruin("ancient_arch", "Ancient Stone Ruin Arch", 707),
        generate_watchtower("stone_watchtower", "Medieval Watchtower", 808),
        generate_giant_mushroom("giant_mushroom", "Fantasy Giant Mushroom", 909),
        generate_amethyst_cluster("amethyst_cluster", "Amethyst Crystal Spire", 1010),
    ]
}

fn generate_birch_tree(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let height = 11;
    for y in -1..height {
        voxels.push(VoxelCell {
            x: 0,
            y,
            z: 0,
            block_id: "minecraft:birch_log".into(),
        });
    }
    for dy in -3..=3i32 {
        let rad: f32 = match dy {
            -3 => 2.2,
            -2 | -1 => 2.9,
            0 | 1 => 2.4,
            2 => 1.6,
            _ => 0.9,
        };
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dz in -r..=r {
                if dx == 0 && dz == 0 && dy < 1 {
                    continue;
                }
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= rad + rng.gen_range(-0.25..0.25) {
                    voxels.push(VoxelCell {
                        x: dx,
                        y: height - 1 + dy,
                        z: dz,
                        block_id: "minecraft:birch_leaves[persistent=true]".into(),
                    });
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in", voxels)
}

fn generate_alpine_spruce(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let height = 16;

    for y in -2..height {
        voxels.push(VoxelCell {
            x: 0,
            y,
            z: 0,
            block_id: "minecraft:spruce_log".into(),
        });
    }
    for (rx, rz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        voxels.push(VoxelCell { x: rx, y: 0, z: rz, block_id: "minecraft:spruce_log".into() });
        voxels.push(VoxelCell { x: rx, y: -1, z: rz, block_id: "minecraft:spruce_log".into() });
    }

    for y in 3..=height + 2 {
        let t = (y - 3) as f32 / (height as f32);
        let tier_wave = if y % 2 == 0 { 1.0 } else { 0.68 };
        let radius = ((1.0 - t) * 4.4 * tier_wave).max(0.4);
        let r_ceil = radius.ceil() as i32;
        for dx in -r_ceil..=r_ceil {
            for dz in -r_ceil..=r_ceil {
                if dx == 0 && dz == 0 && y < height {
                    continue;
                }
                let dist = ((dx * dx + dz * dz) as f32).sqrt();
                if dist <= radius + rng.gen_range(-0.25..0.25) {
                    voxels.push(VoxelCell {
                        x: dx,
                        y,
                        z: dz,
                        block_id: "minecraft:spruce_leaves[persistent=true]".into(),
                    });
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in", voxels)
}

fn generate_oak_tree(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    for y in -2..8 {
        voxels.push(VoxelCell { x: 0, y, z: 0, block_id: "minecraft:oak_log".into() });
        if y <= 2 {
            for (rx, rz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                if y <= 0 || rng.gen_bool(0.45) {
                    voxels.push(VoxelCell { x: rx, y, z: rz, block_id: "minecraft:oak_log".into() });
                }
            }
        }
    }

    let crowns = [
        (0, 9, 0, 3.6f32),
        (-2, 7, 1, 2.7),
        (2, 8, -1, 2.8),
        (1, 7, 2, 2.5),
        (-1, 8, -2, 2.4),
    ];
    for &(cx, cy, cz, rad) in &crowns {
        let steps = 4;
        for s in 1..=steps {
            let bx = (cx * s) / steps;
            let by = 5 + ((cy - 5) * s) / steps;
            let bz = (cz * s) / steps;
            voxels.push(VoxelCell { x: bx, y: by, z: bz, block_id: "minecraft:oak_log".into() });
        }
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    let dist = ((dx * dx + (dy * dy) * 2 + dz * dz) as f32).sqrt();
                    if dist <= rad + rng.gen_range(-0.35..0.25) {
                        let leaf = if rng.gen_bool(0.82) {
                            "minecraft:oak_leaves[persistent=true]"
                        } else {
                            "minecraft:azalea_leaves[persistent=true]"
                        };
                        voxels.push(VoxelCell {
                            x: cx + dx,
                            y: cy + dy,
                            z: cz + dz,
                            block_id: leaf.into(),
                        });
                    }
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in", voxels)
}

fn generate_cherry_tree(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    for y in -1..7 {
        let lean_x = if y > 3 { 1 } else { 0 };
        voxels.push(VoxelCell {
            x: lean_x,
            y,
            z: 0,
            block_id: "minecraft:cherry_log".into(),
        });
    }
    let canopies = [(1, 8, 0, 3.4f32), (-2, 7, 1, 2.7), (3, 7, -1, 2.6), (0, 6, 2, 2.3)];
    for &(cx, cy, cz, rad) in &canopies {
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dy in -2..=2 {
                for dz in -r..=r {
                    let dist = ((dx * dx + dy * dy * 3 + dz * dz) as f32).sqrt();
                    if dist <= rad + rng.gen_range(-0.2..0.3) {
                        voxels.push(VoxelCell {
                            x: cx + dx,
                            y: cy + dy,
                            z: cz + dz,
                            block_id: "minecraft:cherry_leaves[persistent=true]".into(),
                        });
                    }
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in", voxels)
}

fn generate_jungle_giant(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    for y in -2..19 {
        for dx in 0..=1 {
            for dz in 0..=1 {
                voxels.push(VoxelCell {
                    x: dx,
                    y,
                    z: dz,
                    block_id: "minecraft:jungle_log".into(),
                });
            }
        }
    }
    for dy in -1..=3 {
        let rad = match dy {
            -1 => 4.2f32,
            0 => 5.6,
            1 => 5.0,
            2 => 3.5,
            _ => 2.0,
        };
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dz in -r..=r {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= rad + rng.gen_range(-0.35..0.35) {
                    voxels.push(VoxelCell {
                        x: dx,
                        y: 18 + dy,
                        z: dz,
                        block_id: "minecraft:jungle_leaves[persistent=true]".into(),
                    });
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in", voxels)
}

fn generate_mossy_boulder(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    for dx in -3..=3 {
        for dy in -2..=3 {
            for dz in -3..=3 {
                let dist = ((dx * dx) as f32 / 8.5 + (dy * dy) as f32 / 5.0 + (dz * dz) as f32 / 7.5).sqrt();
                if dist <= 1.0 + rng.gen_range(-0.12..0.12) {
                    let block = if dy >= 2 {
                        "minecraft:moss_block"
                    } else if rng.gen_bool(0.35) {
                        "minecraft:mossy_cobblestone"
                    } else if rng.gen_bool(0.5) {
                        "minecraft:andesite"
                    } else {
                        "minecraft:stone"
                    };
                    voxels.push(VoxelCell { x: dx, y: dy, z: dz, block_id: block.into() });
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Rock, "Built-in", voxels)
}

fn generate_basalt_spire(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let h = 13;
    for y in -2..h {
        let t = (y + 2) as f32 / (h + 2) as f32;
        let rad = (1.0 - t) * 2.6 + 0.5;
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dz in -r..=r {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= rad + rng.gen_range(-0.2..0.2) {
                    let blk = if y < 2 && rng.gen_bool(0.25) {
                        "minecraft:magma_block"
                    } else if rng.gen_bool(0.6) {
                        "minecraft:basalt"
                    } else {
                        "minecraft:blackstone"
                    };
                    voxels.push(VoxelCell { x: dx, y, z: dz, block_id: blk.into() });
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Rock, "Built-in", voxels)
}

fn generate_ancient_ruin(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let pick_brick = |rng: &mut StdRng| -> String {
        match rng.gen_range(0..4) {
            0 => "minecraft:mossy_stone_bricks".into(),
            1 => "minecraft:cracked_stone_bricks".into(),
            _ => "minecraft:stone_bricks".into(),
        }
    };

    for &px in &[-3, 3] {
        for y in -2..=7 {
            for dx in 0..=1 {
                for dz in 0..=1 {
                    if y == 7 && rng.gen_bool(0.35) {
                        continue;
                    }
                    voxels.push(VoxelCell {
                        x: px + dx,
                        y,
                        z: dz,
                        block_id: pick_brick(&mut rng),
                    });
                }
            }
        }
    }
    for x in -3..=4 {
        for y in 6..=8 {
            if y == 8 && (x == 0 || x == 1) {
                continue;
            }
            voxels.push(VoxelCell { x, y, z: 0, block_id: pick_brick(&mut rng) });
            if rng.gen_bool(0.75) {
                voxels.push(VoxelCell { x, y, z: 1, block_id: pick_brick(&mut rng) });
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Ruin, "Built-in", voxels)
}

fn generate_watchtower(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    for y in -2i32..=12 {
        let half: i32 = if y >= 10 { 3 } else { 2 };
        for x in -half..=half {
            for z in -half..=half {
                let is_edge = x.abs() == half || z.abs() == half;
                let is_floor = y == 0 || y == 5 || y == 10;
                if y == 12 && !((x + z).rem_euclid(2) == 0 && is_edge) {
                    continue;
                }
                if is_edge || is_floor {
                    if x == 0 && z == half && (1..=2).contains(&y) {
                        continue;
                    }
                    let blk = if is_floor && !is_edge {
                        "minecraft:spruce_planks"
                    } else if y < 2 {
                        "minecraft:deepslate_bricks"
                    } else if rng.gen_bool(0.25) {
                        "minecraft:mossy_stone_bricks"
                    } else {
                        "minecraft:stone_bricks"
                    };
                    voxels.push(VoxelCell { x, y, z, block_id: blk.into() });
                }
            }
        }
    }
    voxels.push(VoxelCell { x: 0, y: 11, z: 0, block_id: "minecraft:lantern".into() });

    VoxelObject::from_voxels(id, name, ObjectCategory::Structure, "Built-in", voxels)
}

fn generate_giant_mushroom(id: &str, name: &str, _seed: u64) -> VoxelObject {
    let mut voxels = Vec::new();
    for y in -1..7 {
        voxels.push(VoxelCell { x: 0, y, z: 0, block_id: "minecraft:mushroom_stem".into() });
    }
    for dx in -3..=3 {
        for dz in -3..=3 {
            let d = ((dx * dx + dz * dz) as f32).sqrt();
            if d <= 3.2 {
                let y = if d <= 1.8 { 8 } else { 7 };
                voxels.push(VoxelCell {
                    x: dx,
                    y,
                    z: dz,
                    block_id: "minecraft:red_mushroom_block".into(),
                });
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in", voxels)
}

fn generate_amethyst_cluster(id: &str, name: &str, _seed: u64) -> VoxelObject {
    let mut voxels = Vec::new();
    let shards = [(0, 0, 8, 1.4f32), (-2, 1, 5, 1.0), (2, -1, 6, 1.1), (1, 2, 4, 0.9)];
    for &(sx, sz, h, rad) in &shards {
        for y in -1..h {
            let r = ((1.0 - (y as f32 / h as f32)) * rad).ceil() as i32;
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx * dx + dz * dz <= r * r {
                        voxels.push(VoxelCell {
                            x: sx + dx,
                            y,
                            z: sz + dz,
                            block_id: "minecraft:amethyst_block".into(),
                        });
                    }
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Rock, "Built-in", voxels)
}
