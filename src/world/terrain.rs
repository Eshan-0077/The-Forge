use crate::world::biomes::biome_by_index;
use crate::world::generators::{generate_heightfield, TerrainPreset};
use crate::world::material_rules::{
    builtin_material_palettes, fast_value_noise, MaterialPalettePreset, MaterialRule,
};
use crate::world::objects::{builtin_voxel_objects, PlacedObject, SceneObject, VoxelObject};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use glam::Vec3;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

/// Visual overlay mode for the 3D Minecraft voxel viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportOverlay {
    MinecraftBlocks,
    SlopeHeatmap,
    HeightContour,
    BiomeMap,
}

impl ViewportOverlay {
    pub fn label(self) -> &'static str {
        match self {
            Self::MinecraftBlocks => "Minecraft Textures",
            Self::SlopeHeatmap => "Slope Heatmap",
            Self::HeightContour => "Elevation Bands",
            Self::BiomeMap => "Biome Map",
        }
    }
}

/// Weather preview override in the 3D viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherMode {
    AutoByBiome,
    Clear,
    Rain,
    Snow,
    CherryPetals,
}

impl WeatherMode {
    pub fn all() -> &'static [Self] {
        &[
            Self::AutoByBiome,
            Self::Clear,
            Self::Rain,
            Self::Snow,
            Self::CherryPetals,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AutoByBiome => "Auto (By Biome)",
            Self::Clear => "Clear Sky",
            Self::Rain => "Rain",
            Self::Snow => "Snowfall",
            Self::CherryPetals => "Cherry Petals",
        }
    }
}

/// Snapshot for fast undo/redo of terrain sculpting, paths, bridges, and 3D scene edits.
#[derive(Clone)]
pub struct TerrainSnapshot {
    pub heights: Vec<f32>,
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    pub painted_blocks: Vec<Option<String>>,
    pub voxel_edits: HashMap<(i32, i32, i32), String>,
    pub placed_objects: Vec<PlacedObject>,
    pub scene_objects: Vec<SceneObject>,
}

/// Serializable `.forge` project file.
#[derive(Serialize, Deserialize)]
pub struct ProjectFile {
    pub version: u32,
    pub name: String,
    pub width: usize,
    pub depth: usize,
    pub sea_level: f32,
    pub auto_ocean: bool,
    pub heights: Vec<f32>,
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    pub painted_blocks: Vec<Option<String>>,
    #[serde(default)]
    pub voxel_edits: Vec<(i32, i32, i32, String)>,
    pub rules: Vec<MaterialRule>,
    pub custom_objects: Vec<VoxelObject>,
    pub placed_objects: Vec<PlacedObject>,
    #[serde(default)]
    pub scene_objects: Vec<SceneObject>,
}

/// Resolved per-column block info computed by the rule-based auto-texturing engine.
#[derive(Debug, Clone)]
pub struct ResolvedColumn {
    pub surface_block: String,
    pub subsurface_block: String,
    pub subsurface_depth: u8,
    pub biome: u8,
}

/// Main editable Minecraft voxel world state.
pub struct TerrainWorld {
    pub name: String,
    pub width: usize,
    pub depth: usize,
    pub min_y: i32,
    pub max_y: i32,
    pub sea_level: f32,
    /// WorldPainter-style auto-ocean: any terrain lowered below `sea_level` fills with water & seabed!
    pub auto_ocean: bool,

    pub heights: Vec<f32>,
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    pub painted_blocks: Vec<Option<String>>,
    /// Arbitrary 3D voxel edits layered over terrain (paths, stairs, retaining walls, arched bridges, lanterns, carved caves)
    pub voxel_edits: HashMap<(i32, i32, i32), String>,
    pub rules: Vec<MaterialRule>,

    /// Reusable 3D voxel asset library (built-in trees/structures + imported `.obj`/`.glb`/`.stl`/`.schem`/`.bo2`)
    pub objects: HashMap<String, VoxelObject>,
    pub object_order: Vec<String>,
    /// Scattered decorative props (forests/rocks)
    pub placed_objects: Vec<PlacedObject>,
    /// Blender-style live, selectable, transformable & editable 3D scene objects!
    pub scene_objects: Vec<SceneObject>,
    pub next_scene_uid: u64,
    pub selected_scene_uid: Option<u64>,

    /// Cached surface geometry & resolved column blocks for fast cubic voxel chunk meshing
    pub normals: Vec<[f32; 3]>,
    pub slopes_deg: Vec<f32>,
    pub curvatures: Vec<f32>,
    pub resolved_surface: Vec<String>,
    pub resolved_subsurface: Vec<String>,
    pub overlay: ViewportOverlay,
    pub weather_mode: WeatherMode,

    /// Incremental dirty-chunk tracking for 60 FPS voxel remeshing
    pub dirty_chunks: HashSet<(usize, usize)>,
    pub all_chunks_dirty: bool,
    pub mesh_revision: u64,
    pub objects_revision: u64,

    undo_stack: VecDeque<TerrainSnapshot>,
    redo_stack: VecDeque<TerrainSnapshot>,
}

impl TerrainWorld {
    /// Create a new world (defaults to Flat Y=64 Grass with Auto-Ocean at Y=62 when using `FlatGrassY64`).
    pub fn new(width: usize, depth: usize, preset: TerrainPreset, seed: u32) -> Self {
        Self::new_configured(width, depth, preset, seed, 62.0, true, 0)
    }

    pub fn new_configured(
        width: usize,
        depth: usize,
        preset: TerrainPreset,
        seed: u32,
        sea_level: f32,
        auto_ocean: bool,
        default_biome: u8,
    ) -> Self {
        let len = width * depth;
        let palettes = builtin_material_palettes();
        let initial_palette = palettes.into_iter().next().unwrap();
        let heights = generate_heightfield(width, depth, preset, seed);

        let mut objects = HashMap::new();
        let mut object_order = Vec::new();
        for obj in builtin_voxel_objects() {
            object_order.push(obj.id.clone());
            objects.insert(obj.id.clone(), obj);
        }

        let water_init = if auto_ocean { sea_level } else { -64.0 };
        let mut world = Self {
            name: "The_Forge_World".to_string(),
            width,
            depth,
            min_y: -64,
            max_y: 320,
            sea_level,
            auto_ocean,
            heights,
            water_levels: vec![water_init; len],
            biomes: vec![default_biome; len],
            painted_blocks: vec![None; len],
            voxel_edits: HashMap::new(),
            rules: initial_palette.rules,
            objects,
            object_order,
            placed_objects: Vec::new(),
            scene_objects: Vec::new(),
            next_scene_uid: 1,
            selected_scene_uid: None,
            normals: vec![[0.0, 1.0, 0.0]; len],
            slopes_deg: vec![0.0; len],
            curvatures: vec![0.0; len],
            resolved_surface: vec!["minecraft:grass_block".to_string(); len],
            resolved_subsurface: vec!["minecraft:dirt".to_string(); len],
            overlay: ViewportOverlay::MinecraftBlocks,
            weather_mode: WeatherMode::AutoByBiome,
            dirty_chunks: HashSet::new(),
            all_chunks_dirty: true,
            mesh_revision: 1,
            objects_revision: 1,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
        };

        world.recompute_all_cached();
        world
    }

    pub fn len(&self) -> usize {
        self.width * self.depth
    }

    #[inline]
    pub fn idx(&self, x: usize, z: usize) -> usize {
        z * self.width + x
    }

    #[inline]
    pub fn height_at(&self, x: usize, z: usize) -> f32 {
        let cx = x.min(self.width - 1);
        let cz = z.min(self.depth - 1);
        self.heights[cz * self.width + cx]
    }

    #[inline]
    pub fn effective_water_level(&self, x: usize, z: usize) -> f32 {
        let idx = z.min(self.depth - 1) * self.width + x.min(self.width - 1);
        let local = self.water_levels[idx];
        if self.auto_ocean {
            local.max(self.sea_level)
        } else {
            local
        }
    }

    #[inline]
    pub fn sample_height_bilinear(&self, fx: f32, fz: f32) -> f32 {
        let x = fx.clamp(0.0, (self.width - 1) as f32);
        let z = fz.clamp(0.0, (self.depth - 1) as f32);
        let x0 = x.floor() as usize;
        let z0 = z.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let tx = x - x0 as f32;
        let tz = z - z0 as f32;

        let h00 = self.heights[z0 * self.width + x0];
        let h10 = self.heights[z0 * self.width + x1];
        let h01 = self.heights[z1 * self.width + x0];
        let h11 = self.heights[z1 * self.width + x1];
        let a = h00 + (h10 - h00) * tx;
        let b = h01 + (h11 - h01) * tx;
        a + (b - a) * tz
    }

    pub fn mark_region_dirty(&mut self, min_x: usize, max_x: usize, min_z: usize, max_z: usize) {
        let cx0 = min_x.saturating_sub(1) / 16;
        let cx1 = (max_x + 1).min(self.width - 1) / 16;
        let cz0 = min_z.saturating_sub(1) / 16;
        let cz1 = (max_z + 1).min(self.depth - 1) / 16;
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                self.dirty_chunks.insert((cx, cz));
            }
        }
        self.mesh_revision += 1;
    }

    pub fn mark_all_dirty(&mut self) {
        self.all_chunks_dirty = true;
        self.mesh_revision += 1;
    }

    pub fn set_voxel_edit(&mut self, x: i32, y: i32, z: i32, block_id: impl Into<String>) {
        if x < 0 || x >= self.width as i32 || z < 0 || z >= self.depth as i32 {
            return;
        }
        if y < self.min_y || y >= self.max_y {
            return;
        }
        self.voxel_edits.insert((x, y, z), block_id.into());
        self.mark_region_dirty(x as usize, x as usize, z as usize, z as usize);
    }

    pub fn spawn_scene_object(&mut self, asset_id: &str, position: Vec3) -> Option<u64> {
        let asset_name = self.objects.get(asset_id)?.name.clone();
        self.push_undo_snapshot();
        let uid = self.next_scene_uid;
        self.next_scene_uid += 1;
        let obj = SceneObject::new(uid, format!("{asset_name} #{uid}"), asset_id, position);
        self.scene_objects.push(obj);
        self.selected_scene_uid = Some(uid);
        self.objects_revision += 1;
        Some(uid)
    }

    pub fn selected_scene_object(&self) -> Option<&SceneObject> {
        let uid = self.selected_scene_uid?;
        self.scene_objects.iter().find(|o| o.uid == uid)
    }

    pub fn selected_scene_object_mut(&mut self) -> Option<&mut SceneObject> {
        let uid = self.selected_scene_uid?;
        self.scene_objects.iter_mut().find(|o| o.uid == uid)
    }

    /// Bake a Blender-style `SceneObject` permanently into the world's `voxel_edits` and remove it from the outliner.
    pub fn bake_scene_object(&mut self, uid: u64) -> bool {
        let Some(pos) = self.scene_objects.iter().position(|o| o.uid == uid) else {
            return false;
        };
        self.push_undo_snapshot();
        let obj = self.scene_objects.remove(pos);
        let voxels = obj.resolve_world_voxels(&self.objects);
        for (wx, wy, wz, bid) in voxels {
            self.set_voxel_edit(wx, wy, wz, bid);
        }
        if self.selected_scene_uid == Some(uid) {
            self.selected_scene_uid = None;
        }
        self.objects_revision += 1;
        true
    }

    pub fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= 25 {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(TerrainSnapshot {
            heights: self.heights.clone(),
            water_levels: self.water_levels.clone(),
            biomes: self.biomes.clone(),
            painted_blocks: self.painted_blocks.clone(),
            voxel_edits: self.voxel_edits.clone(),
            placed_objects: self.placed_objects.clone(),
            scene_objects: self.scene_objects.clone(),
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop_back() {
            self.redo_stack.push_back(TerrainSnapshot {
                heights: std::mem::replace(&mut self.heights, prev.heights),
                water_levels: std::mem::replace(&mut self.water_levels, prev.water_levels),
                biomes: std::mem::replace(&mut self.biomes, prev.biomes),
                painted_blocks: std::mem::replace(&mut self.painted_blocks, prev.painted_blocks),
                voxel_edits: std::mem::replace(&mut self.voxel_edits, prev.voxel_edits),
                placed_objects: std::mem::replace(&mut self.placed_objects, prev.placed_objects),
                scene_objects: std::mem::replace(&mut self.scene_objects, prev.scene_objects),
            });
            self.recompute_all_cached();
            self.objects_revision += 1;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop_back() {
            self.undo_stack.push_back(TerrainSnapshot {
                heights: std::mem::replace(&mut self.heights, next.heights),
                water_levels: std::mem::replace(&mut self.water_levels, next.water_levels),
                biomes: std::mem::replace(&mut self.biomes, next.biomes),
                painted_blocks: std::mem::replace(&mut self.painted_blocks, next.painted_blocks),
                voxel_edits: std::mem::replace(&mut self.voxel_edits, next.voxel_edits),
                placed_objects: std::mem::replace(&mut self.placed_objects, next.placed_objects),
                scene_objects: std::mem::replace(&mut self.scene_objects, next.scene_objects),
            });
            self.recompute_all_cached();
            self.objects_revision += 1;
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn apply_material_palette(&mut self, palette: &MaterialPalettePreset) {
        self.rules = palette.rules.clone();
        self.sea_level = palette.sea_level;
        if self.auto_ocean {
            self.water_levels.fill(self.sea_level);
        }
        self.biomes.fill(palette.default_biome);
        self.recompute_resolved_blocks_all();
    }

    pub fn register_object(&mut self, obj: VoxelObject) -> String {
        let id = obj.id.clone();
        if !self.objects.contains_key(&id) {
            self.object_order.push(id.clone());
        }
        self.objects.insert(id.clone(), obj);
        id
    }

    pub fn apply_heightmap_image(
        &mut self,
        src_w: usize,
        src_h: usize,
        data: &[f32],
        min_height: f32,
        max_height: f32,
    ) {
        self.push_undo_snapshot();
        let w = self.width;
        let d = self.depth;
        let range = max_height - min_height;

        self.heights
            .par_iter_mut()
            .enumerate()
            .for_each(|(idx, out)| {
                let x = idx % w;
                let z = idx / w;
                let u = (x as f32 / (w - 1).max(1) as f32) * (src_w - 1).max(1) as f32;
                let v = (z as f32 / (d - 1).max(1) as f32) * (src_h - 1).max(1) as f32;
                let x0 = u.floor() as usize;
                let y0 = v.floor() as usize;
                let x1 = (x0 + 1).min(src_w - 1);
                let y1 = (y0 + 1).min(src_h - 1);
                let tx = u - x0 as f32;
                let ty = v - y0 as f32;

                let s00 = data[y0 * src_w + x0];
                let s10 = data[y0 * src_w + x1];
                let s01 = data[y1 * src_w + x0];
                let s11 = data[y1 * src_w + x1];
                let a = s00 + (s10 - s00) * tx;
                let b = s01 + (s11 - s01) * tx;
                let val = a + (b - a) * ty;
                *out = (min_height + val * range).clamp(-56.0, 308.0);
            });

        self.recompute_all_cached();
    }

    /// Resolve exact Minecraft surface/subsurface blocks and biome for column `(x, z)`.
    pub fn resolve_column(&self, x: usize, z: usize) -> ResolvedColumn {
        let idx = z * self.width + x;
        let h = self.heights[idx];
        let slope = self.slopes_deg[idx];
        let curv = self.curvatures[idx];
        let water = self.effective_water_level(x, z);
        let base_biome = self.biomes[idx];

        if let Some(ref manual_block) = self.painted_blocks[idx] {
            return ResolvedColumn {
                surface_block: manual_block.clone(),
                subsurface_block: "minecraft:dirt".to_string(),
                subsurface_depth: 3,
                biome: base_biome,
            };
        }

        // Preserve flat grass purity cleanly on flat Y=64 plains above water
        if h >= water && slope < 5.0 && self.rules.first().is_some_and(|r| r.name.contains("Glacier")) {
            // Let rules still run, except biome-painted desert/badlands/snowy_peaks naturally adapt!
            let b_id = biome_by_index(base_biome).id.as_str();
            if b_id == "minecraft:desert" && h < 120.0 {
                return ResolvedColumn {
                    surface_block: "minecraft:sand".into(),
                    subsurface_block: "minecraft:sandstone".into(),
                    subsurface_depth: 4,
                    biome: base_biome,
                };
            }
            if b_id == "minecraft:badlands" && h < 140.0 {
                return ResolvedColumn {
                    surface_block: "minecraft:red_sand".into(),
                    subsurface_block: "minecraft:terracotta".into(),
                    subsurface_depth: 4,
                    biome: base_biome,
                };
            }
            if b_id == "minecraft:mushroom_fields" {
                return ResolvedColumn {
                    surface_block: "minecraft:mycelium".into(),
                    subsurface_block: "minecraft:dirt".into(),
                    subsurface_depth: 3,
                    biome: base_biome,
                };
            }
            if matches!(b_id, "minecraft:snowy_peaks" | "minecraft:snowy_taiga") && h > 63.0 {
                return ResolvedColumn {
                    surface_block: "minecraft:snow_block".into(),
                    subsurface_block: "minecraft:dirt".into(),
                    subsurface_depth: 3,
                    biome: base_biome,
                };
            }
        }

        for rule in &self.rules {
            let n = if rule.noise_threshold > 0.0 {
                fast_value_noise(x as f32, z as f32, rule.noise_scale)
            } else {
                1.0
            };
            if rule.matches(h, slope, curv, water, base_biome, n) {
                return ResolvedColumn {
                    surface_block: rule.pick_surface_block(x, z).to_string(),
                    subsurface_block: rule.subsurface_block.clone(),
                    subsurface_depth: rule.subsurface_depth,
                    // Never overwrite user's painted biome unless flat/default
                    biome: base_biome,
                };
            }
        }

        ResolvedColumn {
            surface_block: "minecraft:grass_block".to_string(),
            subsurface_block: "minecraft:dirt".to_string(),
            subsurface_depth: 4,
            biome: base_biome,
        }
    }

    /// Fast localized recomputation inside a brushed bounding box `(min_x..=max_x, min_z..=max_z)`.
    pub fn recompute_region(&mut self, min_x: usize, max_x: usize, min_z: usize, max_z: usize) {
        let x0 = min_x.saturating_sub(2);
        let x1 = (max_x + 2).min(self.width - 1);
        let z0 = min_z.saturating_sub(2);
        let z1 = (max_z + 2).min(self.depth - 1);
        let w = self.width;
        let d = self.depth;

        for z in z0..=z1 {
            for x in x0..=x1 {
                let idx = z * w + x;
                let xl = x.saturating_sub(1);
                let xr = (x + 1).min(w - 1);
                let zd = z.saturating_sub(1);
                let zu = (z + 1).min(d - 1);

                let hl = self.heights[z * w + xl];
                let hr = self.heights[z * w + xr];
                let hd = self.heights[zd * w + x];
                let hu = self.heights[zu * w + x];
                let hc = self.heights[idx];

                let dx = (hr - hl) * 0.5;
                let dz = (hu - hd) * 0.5;
                let n = Vec3::new(-dx, 1.0, -dz).normalize();
                self.normals[idx] = [n.x, n.y, n.z];
                self.slopes_deg[idx] = n.y.clamp(-1.0, 1.0).acos().to_degrees();
                let avg = (hl + hr + hd + hu) * 0.25;
                self.curvatures[idx] = ((hc - avg) * 0.35).clamp(-1.0, 1.0);
            }
        }

        for z in z0..=z1 {
            for x in x0..=x1 {
                let idx = z * w + x;
                let res = self.resolve_column(x, z);
                self.resolved_surface[idx] = res.surface_block;
                self.resolved_subsurface[idx] = res.subsurface_block;
            }
        }

        self.mark_region_dirty(x0, x1, z0, z1);
    }

    /// Parallel full-map recomputation of normals, slopes, curvatures, and resolved surface blocks.
    pub fn recompute_all_cached(&mut self) {
        let w = self.width;
        let d = self.depth;
        let heights = &self.heights;

        let geom: Vec<([f32; 3], f32, f32)> = (0..w * d)
            .into_par_iter()
            .map(|idx| {
                let x = idx % w;
                let z = idx / w;
                let xl = x.saturating_sub(1);
                let xr = (x + 1).min(w - 1);
                let zd = z.saturating_sub(1);
                let zu = (z + 1).min(d - 1);

                let hl = heights[z * w + xl];
                let hr = heights[z * w + xr];
                let hd = heights[zd * w + x];
                let hu = heights[zu * w + x];
                let hc = heights[idx];

                let dx = (hr - hl) * 0.5;
                let dz = (hu - hd) * 0.5;
                let n = Vec3::new(-dx, 1.0, -dz).normalize();
                let slope_deg = n.y.clamp(-1.0, 1.0).acos().to_degrees();
                let avg = (hl + hr + hd + hu) * 0.25;
                let curv = ((hc - avg) * 0.35).clamp(-1.0, 1.0);
                ([n.x, n.y, n.z], slope_deg, curv)
            })
            .collect();

        for (i, (n, s, c)) in geom.into_iter().enumerate() {
            self.normals[i] = n;
            self.slopes_deg[i] = s;
            self.curvatures[i] = c;
        }

        self.recompute_resolved_blocks_all();
    }

    pub fn recompute_resolved_blocks_all(&mut self) {
        let w = self.width;
        let resolved: Vec<(String, String)> = (0..self.len())
            .into_par_iter()
            .map(|idx| {
                let x = idx % w;
                let z = idx / w;
                let r = self.resolve_column(x, z);
                (r.surface_block, r.subsurface_block)
            })
            .collect();

        for (i, (surf, sub)) in resolved.into_iter().enumerate() {
            self.resolved_surface[i] = surf;
            self.resolved_subsurface[i] = sub;
        }
        self.mark_all_dirty();
    }

    /// Backwards-compatible alias used by rule/palette editors.
    pub fn recompute_colors_only(&mut self) {
        self.recompute_resolved_blocks_all();
    }

    /// Raycast against the blocky voxel terrain (including voxel_edits & water surface).
    pub fn raycast(&self, origin: Vec3, dir: Vec3) -> Option<Vec3> {
        let dir = dir.normalize_or_zero();
        if dir.length_squared() < 1e-6 {
            return None;
        }
        let max_dist = (self.width.max(self.depth) as f32) * 3.2;
        let mut t = 0.5f32;
        let step = 0.65f32;
        let mut prev_above = true;
        let mut prev_t = t;

        while t < max_dist {
            let p = origin + dir * t;
            let ix = p.x.floor() as i32;
            let iy = p.y.floor() as i32;
            let iz = p.z.floor() as i32;

            if ix >= 0 && ix < self.width as i32 && iz >= 0 && iz < self.depth as i32 {
                // Check explicit 3D voxel edit first (bridges, walls, stairs!)
                if let Some(bid) = self.voxel_edits.get(&(ix, iy, iz)) {
                    if bid != "minecraft:air" {
                        return Some(Vec3::new(ix as f32 + 0.5, iy as f32 + 1.0, iz as f32 + 0.5));
                    }
                }
                let ground_y = self.height_at(ix as usize, iz as usize).round() + 1.0;
                let above = p.y >= ground_y;
                if !above && prev_above {
                    let mut lo = prev_t;
                    let mut hi = t;
                    for _ in 0..7 {
                        let mid = 0.5 * (lo + hi);
                        let mp = origin + dir * mid;
                        let mx = (mp.x.floor() as i32).clamp(0, self.width as i32 - 1) as usize;
                        let mz = (mp.z.floor() as i32).clamp(0, self.depth as i32 - 1) as usize;
                        let my = self.height_at(mx, mz).round() + 1.0;
                        if mp.y >= my {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    let hit = origin + dir * (0.5 * (lo + hi));
                    let hx = hit.x.clamp(0.0, (self.width - 1) as f32);
                    let hz = hit.z.clamp(0.0, (self.depth - 1) as f32);
                    let hy = self.height_at(hx.round() as usize, hz.round() as usize).round() + 1.0;
                    return Some(Vec3::new(hx, hy, hz));
                }
                prev_above = above;
            }
            prev_t = t;
            t += step;
        }
        None
    }

    /// Save the entire project to a compressed `.forge` file.
    pub fn save_project(&self, path: &Path) -> Result<(), String> {
        let custom_objects = self.objects.values().cloned().collect();
        let voxel_edits = self
            .voxel_edits
            .iter()
            .map(|(&(x, y, z), b)| (x, y, z, b.clone()))
            .collect();
        let proj = ProjectFile {
            version: 2,
            name: self.name.clone(),
            width: self.width,
            depth: self.depth,
            sea_level: self.sea_level,
            auto_ocean: self.auto_ocean,
            heights: self.heights.clone(),
            water_levels: self.water_levels.clone(),
            biomes: self.biomes.clone(),
            painted_blocks: self.painted_blocks.clone(),
            voxel_edits,
            rules: self.rules.clone(),
            custom_objects,
            placed_objects: self.placed_objects.clone(),
            scene_objects: self.scene_objects.clone(),
        };
        let json = serde_json::to_vec(&proj).map_err(|e| format!("Serialize error: {e}"))?;
        let file = File::create(path).map_err(|e| format!("Create file error: {e}"))?;
        let mut enc = GzEncoder::new(file, Compression::fast());
        enc.write_all(&json).map_err(|e| format!("Write error: {e}"))?;
        enc.finish().map_err(|e| format!("Finish gzip error: {e}"))?;
        Ok(())
    }

    /// Load a compressed `.forge` project file.
    pub fn load_project(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Open file error: {e}"))?;
        let mut dec = GzDecoder::new(file);
        let mut buf = Vec::new();
        dec.read_to_end(&mut buf)
            .map_err(|e| format!("Decompress error: {e}"))?;
        let proj: ProjectFile =
            serde_json::from_slice(&buf).map_err(|e| format!("Parse project error: {e}"))?;
        let len = proj.width * proj.depth;
        if proj.heights.len() != len {
            return Err("Invalid project heightmap dimensions".into());
        }

        let mut objects = HashMap::new();
        let mut object_order = Vec::new();
        for obj in proj.custom_objects {
            object_order.push(obj.id.clone());
            objects.insert(obj.id.clone(), obj);
        }
        let mut voxel_edits = HashMap::new();
        for (x, y, z, b) in proj.voxel_edits {
            voxel_edits.insert((x, y, z), b);
        }
        let next_uid = proj
            .scene_objects
            .iter()
            .map(|o| o.uid)
            .max()
            .unwrap_or(0)
            + 1;

        let mut world = Self {
            name: proj.name,
            width: proj.width,
            depth: proj.depth,
            min_y: -64,
            max_y: 320,
            sea_level: proj.sea_level,
            auto_ocean: proj.auto_ocean,
            heights: proj.heights,
            water_levels: proj.water_levels,
            biomes: proj.biomes,
            painted_blocks: proj.painted_blocks,
            voxel_edits,
            rules: proj.rules,
            objects,
            object_order,
            placed_objects: proj.placed_objects,
            scene_objects: proj.scene_objects,
            next_scene_uid: next_uid,
            selected_scene_uid: None,
            normals: vec![[0.0, 1.0, 0.0]; len],
            slopes_deg: vec![0.0; len],
            curvatures: vec![0.0; len],
            resolved_surface: vec!["minecraft:grass_block".to_string(); len],
            resolved_subsurface: vec!["minecraft:dirt".to_string(); len],
            overlay: ViewportOverlay::MinecraftBlocks,
            weather_mode: WeatherMode::AutoByBiome,
            dirty_chunks: HashSet::new(),
            all_chunks_dirty: true,
            mesh_revision: 1,
            objects_revision: 1,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
        };
        world.recompute_all_cached();
        Ok(world)
    }
}
