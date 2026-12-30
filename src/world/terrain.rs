use crate::world::biomes::{biome_by_index, BiomeDef};
use crate::world::blocks::block_color;
use crate::world::generators::{generate_heightfield, TerrainPreset};
use crate::world::material_rules::{
    builtin_material_palettes, fast_value_noise, MaterialPalettePreset, MaterialRule,
};
use crate::world::objects::{builtin_voxel_objects, PlacedObject, VoxelObject};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use glam::Vec3;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

/// Visual overlay mode for the 3D terrain viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportOverlay {
    MinecraftBlocks,
    SlopeHeatmap,
    HeightContour,
    BiomeMap,
    Curvature,
}

impl ViewportOverlay {
    pub fn label(self) -> &'static str {
        match self {
            Self::MinecraftBlocks => "Block Palette (Live)",
            Self::SlopeHeatmap => "Slope Heatmap",
            Self::HeightContour => "Elevation Contours",
            Self::BiomeMap => "Biomes",
            Self::Curvature => "Curvature / Ridges",
        }
    }
}

/// Snapshot for fast undo/redo of terrain sculpting and painting.
#[derive(Clone)]
pub struct TerrainSnapshot {
    pub heights: Vec<f32>,
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    pub painted_blocks: Vec<Option<String>>,
    pub placed_objects: Vec<PlacedObject>,
}

/// Serializable `.tforge` project file.
#[derive(Serialize, Deserialize)]
pub struct ProjectFile {
    pub version: u32,
    pub name: String,
    pub width: usize,
    pub depth: usize,
    pub sea_level: f32,
    pub heights: Vec<f32>,
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    pub painted_blocks: Vec<Option<String>>,
    pub rules: Vec<MaterialRule>,
    pub custom_objects: Vec<VoxelObject>,
    pub placed_objects: Vec<PlacedObject>,
}

/// Resolved per-column block info computed by the rule-based auto-texturing engine.
#[derive(Debug, Clone)]
pub struct ResolvedColumn {
    pub surface_block: String,
    pub subsurface_block: String,
    pub subsurface_depth: u8,
    pub biome: u8,
}

/// Main editable Minecraft world state.
pub struct TerrainWorld {
    pub name: String,
    pub width: usize,
    pub depth: usize,
    pub min_y: i32,
    pub max_y: i32,
    pub sea_level: f32,

    pub heights: Vec<f32>,
    /// Local water table per column (allows mountain lakes & rivers above sea_level)
    pub water_levels: Vec<f32>,
    pub biomes: Vec<u8>,
    /// Manual painted block overrides; `None` lets the auto-texturing rule stack decide
    pub painted_blocks: Vec<Option<String>>,
    pub rules: Vec<MaterialRule>,

    /// Reusable 3D voxel objects (built-in + 1-click web imported `.schem` / `.bo2`)
    pub objects: HashMap<String, VoxelObject>,
    pub object_order: Vec<String>,
    pub placed_objects: Vec<PlacedObject>,

    /// Cached geometry & shading buffers for real-time 3D viewport
    pub normals: Vec<[f32; 3]>,
    pub slopes_deg: Vec<f32>,
    pub curvatures: Vec<f32>,
    pub preview_colors: Vec<[f32; 3]>,
    pub overlay: ViewportOverlay,
    /// Incremented whenever GPU mesh should re-upload
    pub mesh_revision: u64,
    /// Incremented whenever placed object preview instances change
    pub objects_revision: u64,

    undo_stack: VecDeque<TerrainSnapshot>,
    redo_stack: VecDeque<TerrainSnapshot>,
}

impl TerrainWorld {
    pub fn new(width: usize, depth: usize, preset: TerrainPreset, seed: u32) -> Self {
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

        let mut world = Self {
            name: "TerraForge_Alpine_World".to_string(),
            width,
            depth,
            min_y: -64,
            max_y: 320,
            sea_level: initial_palette.sea_level,
            heights,
            water_levels: vec![initial_palette.sea_level; len],
            biomes: vec![initial_palette.default_biome; len],
            painted_blocks: vec![None; len],
            rules: initial_palette.rules,
            objects,
            object_order,
            placed_objects: Vec::new(),
            normals: vec![[0.0, 1.0, 0.0]; len],
            slopes_deg: vec![0.0; len],
            curvatures: vec![0.0; len],
            preview_colors: vec![[0.4, 0.6, 0.3]; len],
            overlay: ViewportOverlay::MinecraftBlocks,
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

    pub fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= 25 {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(TerrainSnapshot {
            heights: self.heights.clone(),
            water_levels: self.water_levels.clone(),
            biomes: self.biomes.clone(),
            painted_blocks: self.painted_blocks.clone(),
            placed_objects: self.placed_objects.clone(),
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
                placed_objects: std::mem::replace(&mut self.placed_objects, prev.placed_objects),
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
                placed_objects: std::mem::replace(&mut self.placed_objects, next.placed_objects),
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

    /// Apply a 1-click Material Palette preset to the world.
    pub fn apply_material_palette(&mut self, palette: &MaterialPalettePreset) {
        self.rules = palette.rules.clone();
        self.sea_level = palette.sea_level;
        for wl in &mut self.water_levels {
            *wl = self.sea_level;
        }
        self.biomes.fill(palette.default_biome);
        self.recompute_colors_only();
    }

    /// Register or replace a 3D VoxelObject in the library (used by 1-click web imports).
    pub fn register_object(&mut self, obj: VoxelObject) -> String {
        let id = obj.id.clone();
        if !self.objects.contains_key(&id) {
            self.object_order.push(id.clone());
        }
        self.objects.insert(id.clone(), obj);
        id
    }

    /// Apply a normalized `[0.0, 1.0]` heightmap (from real-world DEM or PNG) onto the entire terrain.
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

    /// Resolve the exact Minecraft surface/subsurface blocks and biome for column `(x, z)`.
    pub fn resolve_column(&self, x: usize, z: usize) -> ResolvedColumn {
        let idx = z * self.width + x;
        let h = self.heights[idx];
        let slope = self.slopes_deg[idx];
        let curv = self.curvatures[idx];
        let water = self.water_levels[idx].max(self.sea_level);
        let base_biome = self.biomes[idx];

        if let Some(ref manual_block) = self.painted_blocks[idx] {
            return ResolvedColumn {
                surface_block: manual_block.clone(),
                subsurface_block: "minecraft:dirt".to_string(),
                subsurface_depth: 3,
                biome: base_biome,
            };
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
                    biome: rule.auto_biome.unwrap_or(base_biome),
                };
            }
        }

        ResolvedColumn {
            surface_block: "minecraft:stone".to_string(),
            subsurface_block: "minecraft:stone".to_string(),
            subsurface_depth: 3,
            biome: base_biome,
        }
    }

    /// Recompute analytical normals, slopes, curvatures, and colors in parallel.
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
                // Discrete Laplacian for convex/concave curvature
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

        self.recompute_colors_only();
    }

    /// Fast parallel recomputation of preview vertex colors from rules & overlay mode.
    pub fn recompute_colors_only(&mut self) {
        let w = self.width;
        let overlay = self.overlay;
        let heights = &self.heights;
        let water_levels = &self.water_levels;
        let sea_level = self.sea_level;
        let slopes = &self.slopes_deg;
        let curvatures = &self.curvatures;
        let biomes = &self.biomes;
        let painted = &self.painted_blocks;
        let rules = &self.rules;

        self.preview_colors = (0..self.len())
            .into_par_iter()
            .map(|idx| {
                let x = idx % w;
                let z = idx / w;
                let h = heights[idx];
                let slope = slopes[idx];
                let curv = curvatures[idx];
                let water = water_levels[idx].max(sea_level);
                let b_idx = biomes[idx];

                match overlay {
                    ViewportOverlay::MinecraftBlocks => {
                        let (block_id, effective_biome) = if let Some(ref manual) = painted[idx] {
                            (manual.as_str(), b_idx)
                        } else {
                            let mut chosen = ("minecraft:stone", b_idx);
                            for rule in rules {
                                let n = if rule.noise_threshold > 0.0 {
                                    fast_value_noise(x as f32, z as f32, rule.noise_scale)
                                } else {
                                    1.0
                                };
                                if rule.matches(h, slope, curv, water, b_idx, n) {
                                    chosen = (
                                        rule.pick_surface_block(x, z),
                                        rule.auto_biome.unwrap_or(b_idx),
                                    );
                                    break;
                                }
                            }
                            chosen
                        };
                        let mut c = block_color(block_id);
                        // Subtle biome foliage tint on grass_block
                        if block_id == "minecraft:grass_block" {
                            let bdef: &BiomeDef = biome_by_index(effective_biome);
                            c = [
                                c[0] * 0.45 + bdef.foliage_tint[0] * 0.55,
                                c[1] * 0.45 + bdef.foliage_tint[1] * 0.55,
                                c[2] * 0.45 + bdef.foliage_tint[2] * 0.55,
                            ];
                        }
                        // Darken underwater seabed slightly for water depth cue
                        if h < water {
                            let depth_t = ((water - h) / 28.0).clamp(0.0, 1.0);
                            c = [
                                c[0] * (1.0 - 0.55 * depth_t) + 0.06 * depth_t,
                                c[1] * (1.0 - 0.42 * depth_t) + 0.16 * depth_t,
                                c[2] * (1.0 - 0.20 * depth_t) + 0.34 * depth_t,
                            ];
                        }
                        c
                    }
                    ViewportOverlay::SlopeHeatmap => {
                        let t = (slope / 65.0).clamp(0.0, 1.0);
                        if t < 0.5 {
                            let k = t * 2.0;
                            [0.15 + 0.80 * k, 0.72 + 0.18 * k, 0.25 * (1.0 - k)]
                        } else {
                            let k = (t - 0.5) * 2.0;
                            [0.95, 0.90 * (1.0 - k), 0.10]
                        }
                    }
                    ViewportOverlay::HeightContour => {
                        let t = ((h - 20.0) / 180.0).clamp(0.0, 1.0);
                        let contour = if (h.rem_euclid(10.0)) < 0.65 { 0.65 } else { 1.0 };
                        [
                            (0.15 + 0.78 * t) * contour,
                            (0.32 + 0.55 * (1.0 - (t - 0.5).abs() * 1.8)) * contour,
                            (0.75 * (1.0 - t) + 0.20) * contour,
                        ]
                    }
                    ViewportOverlay::BiomeMap => {
                        let col = biome_by_index(b_idx).color;
                        col
                    }
                    ViewportOverlay::Curvature => {
                        let t = (curv * 3.0).clamp(-1.0, 1.0);
                        if t >= 0.0 {
                            [0.5 + 0.45 * t, 0.5 + 0.15 * t, 0.5 - 0.35 * t]
                        } else {
                            let k = -t;
                            [0.5 - 0.35 * k, 0.5 + 0.15 * k, 0.5 + 0.45 * k]
                        }
                    }
                }
            })
            .collect();

        self.mesh_revision += 1;
    }

    /// Ray-march against the terrain heightfield to find exact 3D hit point for sculpting.
    pub fn raycast(&self, origin: Vec3, dir: Vec3) -> Option<Vec3> {
        let dir = dir.normalize_or_zero();
        if dir.length_squared() < 1e-6 {
            return None;
        }
        let max_dist = (self.width.max(self.depth) as f32) * 3.2;
        let mut t = 0.5f32;
        let step = 1.25f32;
        let mut prev_above = true;
        let mut prev_t = t;

        while t < max_dist {
            let p = origin + dir * t;
            if p.x >= 0.0
                && p.x <= (self.width - 1) as f32
                && p.z >= 0.0
                && p.z <= (self.depth - 1) as f32
            {
                let ground_y = self.sample_height_bilinear(p.x, p.z);
                let above = p.y >= ground_y;
                if !above && prev_above {
                    // Binary refine intersection for crisp cursor placement
                    let mut lo = prev_t;
                    let mut hi = t;
                    for _ in 0..8 {
                        let mid = 0.5 * (lo + hi);
                        let mp = origin + dir * mid;
                        let my = self.sample_height_bilinear(mp.x, mp.z);
                        if mp.y >= my {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    let hit = origin + dir * (0.5 * (lo + hi));
                    return Some(Vec3::new(
                        hit.x.clamp(0.0, (self.width - 1) as f32),
                        self.sample_height_bilinear(hit.x, hit.z),
                        hit.z.clamp(0.0, (self.depth - 1) as f32),
                    ));
                }
                prev_above = above;
            }
            prev_t = t;
            t += step;
        }
        None
    }

    /// Save the entire project to a compressed `.tforge` file.
    pub fn save_project(&self, path: &Path) -> Result<(), String> {
        let custom_objects = self.objects.values().cloned().collect();
        let proj = ProjectFile {
            version: 1,
            name: self.name.clone(),
            width: self.width,
            depth: self.depth,
            sea_level: self.sea_level,
            heights: self.heights.clone(),
            water_levels: self.water_levels.clone(),
            biomes: self.biomes.clone(),
            painted_blocks: self.painted_blocks.clone(),
            rules: self.rules.clone(),
            custom_objects,
            placed_objects: self.placed_objects.clone(),
        };
        let json = serde_json::to_vec(&proj).map_err(|e| format!("Serialize error: {e}"))?;
        let file = File::create(path).map_err(|e| format!("Create file error: {e}"))?;
        let mut enc = GzEncoder::new(file, Compression::fast());
        enc.write_all(&json).map_err(|e| format!("Write error: {e}"))?;
        enc.finish().map_err(|e| format!("Finish gzip error: {e}"))?;
        Ok(())
    }

    /// Load a compressed `.tforge` project file.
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

        let mut world = Self {
            name: proj.name,
            width: proj.width,
            depth: proj.depth,
            min_y: -64,
            max_y: 320,
            sea_level: proj.sea_level,
            heights: proj.heights,
            water_levels: proj.water_levels,
            biomes: proj.biomes,
            painted_blocks: proj.painted_blocks,
            rules: proj.rules,
            objects,
            object_order,
            placed_objects: proj.placed_objects,
            normals: vec![[0.0, 1.0, 0.0]; len],
            slopes_deg: vec![0.0; len],
            curvatures: vec![0.0; len],
            preview_colors: vec![[0.4, 0.6, 0.3]; len],
            overlay: ViewportOverlay::MinecraftBlocks,
            mesh_revision: 1,
            objects_revision: 1,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
        };
        world.recompute_all_cached();
        Ok(world)
    }
}
