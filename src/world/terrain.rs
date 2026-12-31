use crate::world::biomes::biome_by_index;
use crate::world::generators::{generate_heightfield, TerrainPreset};
use crate::world::layers::{apply_layer_to_world, LayerKind, WorldLayer};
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

/// Snapshot for full Undo/Redo across base terrain sculpting, non-destructive layers, and 3D objects.
#[derive(Clone)]
pub struct TerrainSnapshot {
    pub base_heights: Vec<f32>,
    pub base_water_levels: Vec<f32>,
    pub base_biomes: Vec<u8>,
    pub base_painted_blocks: Vec<Option<String>>,
    pub base_voxel_edits: HashMap<(i32, i32, i32), String>,
    pub base_placed_objects: Vec<PlacedObject>,
    pub layers: Vec<WorldLayer>,
    pub scene_objects: Vec<SceneObject>,
}

/// Minimum selectable Minecraft world span (128 × 128 blocks = 2^7).
pub const MIN_WORLD_SIZE: usize = 128;
/// Maximum selectable Minecraft world span (32,768 × 32,768 blocks = 2^15, closest power of two to 30k × 30k).
pub const MAX_WORLD_SIZE: usize = 32_768;
/// Exponent range for power-of-two world sizes (`2^7 = 128` ..= `2^15 = 32,768`).
pub const MIN_WORLD_SIZE_EXP: u32 = 7;
pub const MAX_WORLD_SIZE_EXP: u32 = 15;
/// Maximum live interactive voxel grid dimension in the 3D viewport.
/// Worlds larger than 512 × 512 edit on a 512 × 512 live canvas paired with `world_scale`
/// so RAM stays ~40 MB and editing remains 60 FPS while Anvil export streams full block dimensions.
pub const MAX_LIVE_GRID_SIZE: usize = 512;

fn default_world_scale() -> usize {
    1
}

/// Snap any block dimension to the closest power of two in `[MIN_WORLD_SIZE, MAX_WORLD_SIZE]`.
/// Ties round up to the higher power of two (e.g. `3000 -> 2048`, `3500 -> 4096`, `30000 -> 32768`).
pub fn snap_world_size_pow2(value: usize) -> usize {
    if value <= MIN_WORLD_SIZE {
        return MIN_WORLD_SIZE;
    }
    if value >= MAX_WORLD_SIZE {
        return MAX_WORLD_SIZE;
    }
    let next = value.next_power_of_two().min(MAX_WORLD_SIZE);
    let prev = (next / 2).max(MIN_WORLD_SIZE);
    if value - prev < next - value {
        prev
    } else {
        next
    }
}

/// Convert a requested Minecraft block span (snapped to power of two) into `(live_grid_size, world_scale)`.
pub fn world_grid_and_scale(target_blocks: usize) -> (usize, usize) {
    let snapped = snap_world_size_pow2(target_blocks);
    if snapped <= MAX_LIVE_GRID_SIZE {
        (snapped, 1)
    } else {
        (MAX_LIVE_GRID_SIZE, snapped / MAX_LIVE_GRID_SIZE)
    }
}

/// Serializable `.forge` project file (backwards-compatible with V2 files via serde defaults).
#[derive(Serialize, Deserialize)]
pub struct ProjectFile {
    pub version: u32,
    pub name: String,
    pub width: usize,
    pub depth: usize,
    #[serde(default = "default_world_scale")]
    pub world_scale: usize,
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
    #[serde(default)]
    pub layers: Vec<WorldLayer>,
}

/// Resolved per-column block info computed by the rule-based auto-texturing engine.
#[derive(Debug, Clone)]
pub struct ResolvedColumn {
    pub surface_block: String,
    pub subsurface_block: String,
    pub subsurface_depth: u8,
    pub biome: u8,
}

/// Main editable Minecraft voxel world state with Non-Destructive Layer Stack.
#[derive(Clone)]
pub struct TerrainWorld {
    pub name: String,
    pub width: usize,
    pub depth: usize,
    /// Horizontal blocks per live grid cell (1 for <=512×512, 2..=64 for 1024..=32,768 worlds).
    pub world_scale: usize,
    pub min_y: i32,
    pub max_y: i32,
    pub sea_level: f32,
    /// WorldPainter-style auto-ocean: any terrain lowered below `sea_level` fills with water & seabed!
    pub auto_ocean: bool,

    // --- Sculpted Base Canvas (preserved non-destructively underneath `layers`) ---
    pub base_heights: Vec<f32>,
    pub base_water_levels: Vec<f32>,
    pub base_biomes: Vec<u8>,
    pub base_painted_blocks: Vec<Option<String>>,
    pub base_voxel_edits: HashMap<(i32, i32, i32), String>,
    pub base_placed_objects: Vec<PlacedObject>,

    // --- Non-Destructive Layer Stack ---
    pub layers: Vec<WorldLayer>,
    pub next_layer_uid: u64,
    pub selected_layer_uid: Option<u64>,

    // --- Active Composed Buffers (fed into 16x16 Cubic Voxel Mesher & Minecraft .mca/.schem Exporters) ---
    pub heights: Vec<f32>,
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    pub painted_blocks: Vec<Option<String>>,
    pub voxel_edits: HashMap<(i32, i32, i32), String>,
    pub rules: Vec<MaterialRule>,

    /// Reusable 3D voxel asset library (built-in trees/structures + imported `.obj`/`.glb`/`.stl`/`.schem`/`.bo2`)
    pub objects: HashMap<String, VoxelObject>,
    pub object_order: Vec<String>,
    /// Composed scattered decorative props (base + layers)
    pub placed_objects: Vec<PlacedObject>,
    /// Blender-style live, selectable, transformable & editable 3D scene objects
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
    pub fn new(width: usize, depth: usize, preset: TerrainPreset, seed: u32) -> Self {
        Self::new_configured(
            width,
            depth,
            preset,
            seed,
            62.0,
            true,
            preset.recommended_biome(),
        )
    }

    /// Create a Minecraft world targeting `target_blocks × target_blocks` (snapped to closest power of two up to 32,768).
    /// Sizes <= 512 run 1:1 natively; larger sizes edit on a 512×512 live canvas paired with `world_scale`.
    pub fn new_sized(
        target_blocks: usize,
        preset: TerrainPreset,
        seed: u32,
        sea_level: f32,
        auto_ocean: bool,
        default_biome: u8,
    ) -> Self {
        let (grid, scale) = world_grid_and_scale(target_blocks);
        let mut world = Self::new_configured(
            grid,
            grid,
            preset,
            seed,
            sea_level,
            auto_ocean,
            default_biome,
        );
        world.world_scale = scale;
        world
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
        let water_vec = vec![water_init; len];
        let biome_vec = vec![default_biome; len];
        let painted_vec = vec![None; len];

        let mut world = Self {
            name: "The_Forge_World".to_string(),
            width,
            depth,
            world_scale: 1,
            min_y: -64,
            max_y: 320,
            sea_level,
            auto_ocean,
            base_heights: heights.clone(),
            base_water_levels: water_vec.clone(),
            base_biomes: biome_vec.clone(),
            base_painted_blocks: painted_vec.clone(),
            base_voxel_edits: HashMap::new(),
            base_placed_objects: Vec::new(),
            layers: Vec::new(),
            next_layer_uid: 1,
            selected_layer_uid: None,
            heights,
            water_levels: water_vec,
            biomes: biome_vec,
            painted_blocks: painted_vec,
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

    /// Total exported Minecraft block width (`width * world_scale`).
    #[inline]
    pub fn world_block_width(&self) -> usize {
        self.width * self.world_scale.max(1)
    }

    /// Total exported Minecraft block depth (`depth * world_scale`).
    #[inline]
    pub fn world_block_depth(&self) -> usize {
        self.depth * self.world_scale.max(1)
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

    #[inline]
    pub fn sample_water_bilinear(&self, fx: f32, fz: f32) -> f32 {
        let x = fx.clamp(0.0, (self.width - 1) as f32);
        let z = fz.clamp(0.0, (self.depth - 1) as f32);
        let x0 = x.floor() as usize;
        let z0 = z.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let tx = x - x0 as f32;
        let tz = z - z0 as f32;

        let w00 = self.effective_water_level(x0, z0);
        let w10 = self.effective_water_level(x1, z0);
        let w01 = self.effective_water_level(x0, z1);
        let w11 = self.effective_water_level(x1, z1);
        let a = w00 + (w10 - w00) * tx;
        let b = w01 + (w11 - w01) * tx;
        a + (b - a) * tz
    }

    /// Add a new non-destructive layer to the stack, compose it immediately, and select it.
    pub fn add_layer(&mut self, name: impl Into<String>, kind: LayerKind, seed: u64) -> u64 {
        self.push_undo_snapshot();
        let uid = self.next_layer_uid;
        self.next_layer_uid += 1;
        let layer = WorldLayer::new(uid, name, kind, seed);
        self.layers.push(layer);
        self.selected_layer_uid = Some(uid);
        self.recompose_layers();
        uid
    }

    /// Toggle a layer's visibility non-destructively and recompose.
    pub fn toggle_layer(&mut self, uid: u64) {
        self.push_undo_snapshot();
        if let Some(l) = self.layers.iter_mut().find(|l| l.uid == uid) {
            l.enabled = !l.enabled;
        }
        self.recompose_layers();
    }

    /// Remove a non-destructive layer and restore the underlying world cleanly.
    pub fn remove_layer(&mut self, uid: u64) {
        self.push_undo_snapshot();
        self.layers.retain(|l| l.uid != uid);
        if self.selected_layer_uid == Some(uid) {
            self.selected_layer_uid = None;
        }
        self.recompose_layers();
    }

    /// Reorder a layer in the stack and recompose.
    pub fn swap_layers(&mut self, a: usize, b: usize) {
        if a < self.layers.len() && b < self.layers.len() && a != b {
            self.push_undo_snapshot();
            self.layers.swap(a, b);
            self.recompose_layers();
        }
    }

    /// Flatten all enabled layers permanently into the base canvas and clear the layer stack.
    pub fn flatten_layers_into_base(&mut self) {
        self.push_undo_snapshot();
        self.base_heights = self.heights.clone();
        self.base_water_levels = self.water_levels.clone();
        self.base_biomes = self.biomes.clone();
        self.base_painted_blocks = self.painted_blocks.clone();
        self.base_voxel_edits = self.voxel_edits.clone();
        self.base_placed_objects = self.placed_objects.clone();
        self.layers.clear();
        self.selected_layer_uid = None;
        self.recompute_all_cached();
    }

    /// Copy the current active buffers back into `base_*` (used after direct global erosion/heightmap edits when no layers override them).
    pub fn sync_active_to_base(&mut self) {
        self.base_heights.clone_from(&self.heights);
        self.base_water_levels.clone_from(&self.water_levels);
        self.base_biomes.clone_from(&self.biomes);
        self.base_painted_blocks.clone_from(&self.painted_blocks);
        self.base_voxel_edits.clone_from(&self.voxel_edits);
        self.base_placed_objects.clone_from(&self.placed_objects);
    }

    /// Non-destructively recompose active world buffers from `base_*` + all enabled `layers` in stack order!
    pub fn recompose_layers(&mut self) {
        self.heights.clone_from(&self.base_heights);
        self.water_levels.clone_from(&self.base_water_levels);
        self.biomes.clone_from(&self.base_biomes);
        self.painted_blocks.clone_from(&self.base_painted_blocks);
        self.voxel_edits.clone_from(&self.base_voxel_edits);
        self.placed_objects.clone_from(&self.base_placed_objects);

        if !self.layers.is_empty() {
            // Compute base slopes first so obstacle-avoiding paths & auto-polish see accurate slopes
            self.recompute_geometry_only();
            let layers_snapshot = self.layers.clone();
            for layer in &layers_snapshot {
                if layer.enabled {
                    apply_layer_to_world(self, layer);
                    self.recompute_geometry_only();
                }
            }
        }

        self.recompute_all_cached();
        self.objects_revision += 1;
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
        let bid = block_id.into();
        self.base_voxel_edits.insert((x, y, z), bid.clone());
        self.voxel_edits.insert((x, y, z), bid);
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

    /// Bake a Blender-style `SceneObject` permanently into the world's base voxels and remove it from the outliner.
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
        if self.layers.is_empty() {
            self.sync_active_to_base();
        }
        if self.undo_stack.len() >= 25 {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(TerrainSnapshot {
            base_heights: self.base_heights.clone(),
            base_water_levels: self.base_water_levels.clone(),
            base_biomes: self.base_biomes.clone(),
            base_painted_blocks: self.base_painted_blocks.clone(),
            base_voxel_edits: self.base_voxel_edits.clone(),
            base_placed_objects: self.base_placed_objects.clone(),
            layers: self.layers.clone(),
            scene_objects: self.scene_objects.clone(),
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if self.layers.is_empty() {
            self.sync_active_to_base();
        }
        if let Some(prev) = self.undo_stack.pop_back() {
            self.redo_stack.push_back(TerrainSnapshot {
                base_heights: std::mem::replace(&mut self.base_heights, prev.base_heights),
                base_water_levels: std::mem::replace(&mut self.base_water_levels, prev.base_water_levels),
                base_biomes: std::mem::replace(&mut self.base_biomes, prev.base_biomes),
                base_painted_blocks: std::mem::replace(&mut self.base_painted_blocks, prev.base_painted_blocks),
                base_voxel_edits: std::mem::replace(&mut self.base_voxel_edits, prev.base_voxel_edits),
                base_placed_objects: std::mem::replace(&mut self.base_placed_objects, prev.base_placed_objects),
                layers: std::mem::replace(&mut self.layers, prev.layers),
                scene_objects: std::mem::replace(&mut self.scene_objects, prev.scene_objects),
            });
            self.recompose_layers();
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop_back() {
            self.undo_stack.push_back(TerrainSnapshot {
                base_heights: std::mem::replace(&mut self.base_heights, next.base_heights),
                base_water_levels: std::mem::replace(&mut self.base_water_levels, next.base_water_levels),
                base_biomes: std::mem::replace(&mut self.base_biomes, next.base_biomes),
                base_painted_blocks: std::mem::replace(&mut self.base_painted_blocks, next.base_painted_blocks),
                base_voxel_edits: std::mem::replace(&mut self.base_voxel_edits, next.base_voxel_edits),
                base_placed_objects: std::mem::replace(&mut self.base_placed_objects, next.base_placed_objects),
                layers: std::mem::replace(&mut self.layers, next.layers),
                scene_objects: std::mem::replace(&mut self.scene_objects, next.scene_objects),
            });
            self.recompose_layers();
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
            self.base_water_levels.fill(self.sea_level);
        }
        self.base_biomes.fill(palette.default_biome);
        self.recompose_layers();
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

        self.base_heights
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

        self.recompose_layers();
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

        if h >= water && slope < 5.0 && self.rules.first().is_some_and(|r| r.name.contains("Glacier")) {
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

    pub fn recompute_geometry_only(&mut self) {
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
    }

    pub fn recompute_all_cached(&mut self) {
        self.recompute_geometry_only();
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

    pub fn recompute_colors_only(&mut self) {
        self.recompute_resolved_blocks_all();
    }

    /// Raycast against the blocky voxel terrain (including voxel_edits & bridges).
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

    /// Save the entire project (base canvas + non-destructive layers + 3D objects) to a compressed `.forge` file.
    pub fn save_project(&self, path: &Path) -> Result<(), String> {
        let custom_objects = self.objects.values().cloned().collect();
        let use_active = self.layers.is_empty();
        let src_voxels = if use_active {
            &self.voxel_edits
        } else {
            &self.base_voxel_edits
        };
        let voxel_edits = src_voxels
            .iter()
            .map(|(&(x, y, z), b)| (x, y, z, b.clone()))
            .collect();
        let proj = ProjectFile {
            version: 3,
            name: self.name.clone(),
            width: self.width,
            depth: self.depth,
            world_scale: self.world_scale.max(1),
            sea_level: self.sea_level,
            auto_ocean: self.auto_ocean,
            heights: if use_active {
                self.heights.clone()
            } else {
                self.base_heights.clone()
            },
            water_levels: if use_active {
                self.water_levels.clone()
            } else {
                self.base_water_levels.clone()
            },
            biomes: if use_active {
                self.biomes.clone()
            } else {
                self.base_biomes.clone()
            },
            painted_blocks: if use_active {
                self.painted_blocks.clone()
            } else {
                self.base_painted_blocks.clone()
            },
            voxel_edits,
            rules: self.rules.clone(),
            custom_objects,
            placed_objects: if use_active {
                self.placed_objects.clone()
            } else {
                self.base_placed_objects.clone()
            },
            scene_objects: self.scene_objects.clone(),
            layers: self.layers.clone(),
        };
        let json = serde_json::to_vec(&proj).map_err(|e| format!("Serialize error: {e}"))?;
        let file = File::create(path).map_err(|e| format!("Create file error: {e}"))?;
        let mut enc = GzEncoder::new(file, Compression::fast());
        enc.write_all(&json).map_err(|e| format!("Write error: {e}"))?;
        enc.finish().map_err(|e| format!("Finish gzip error: {e}"))?;
        Ok(())
    }

    /// Load a compressed `.forge` project file (V1, V2, or V3 with non-destructive layers).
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
        let mut base_voxel_edits = HashMap::new();
        for (x, y, z, b) in proj.voxel_edits {
            base_voxel_edits.insert((x, y, z), b);
        }
        let next_uid = proj
            .scene_objects
            .iter()
            .map(|o| o.uid)
            .max()
            .unwrap_or(0)
            + 1;
        let next_layer_uid = proj.layers.iter().map(|l| l.uid).max().unwrap_or(0) + 1;

        let mut world = Self {
            name: proj.name,
            width: proj.width,
            depth: proj.depth,
            world_scale: proj.world_scale.max(1),
            min_y: -64,
            max_y: 320,
            sea_level: proj.sea_level,
            auto_ocean: proj.auto_ocean,
            base_heights: proj.heights.clone(),
            base_water_levels: proj.water_levels.clone(),
            base_biomes: proj.biomes.clone(),
            base_painted_blocks: proj.painted_blocks.clone(),
            base_voxel_edits: base_voxel_edits.clone(),
            base_placed_objects: proj.placed_objects.clone(),
            layers: proj.layers,
            next_layer_uid,
            selected_layer_uid: None,
            heights: proj.heights,
            water_levels: proj.water_levels,
            biomes: proj.biomes,
            painted_blocks: proj.painted_blocks,
            voxel_edits: base_voxel_edits,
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
        world.recompose_layers();
        Ok(world)
    }
}
