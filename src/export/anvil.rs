use crate::export::nbt::{
    pack_non_spanning_longs, write_nbt_gzip, write_nbt_zlib, CompoundBuilder, NbtTag,
};
use crate::world::biomes::biome_by_index;
use crate::world::blocks::normalize_block_id;
use crate::world::terrain::TerrainWorld;
use byteorder::{BigEndian, WriteBytesExt};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinecraftVersion {
    Java1204,
    Java1211,
    Java1214,
}

impl MinecraftVersion {
    pub fn all() -> &'static [Self] {
        &[Self::Java1204, Self::Java1211, Self::Java1214]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Java1204 => "Java 1.20.4 (Anvil 3700)",
            Self::Java1211 => "Java 1.21.1 (Anvil 3955)",
            Self::Java1214 => "Java 1.21.4 (Anvil 4189)",
        }
    }

    pub fn data_version(self) -> i32 {
        match self {
            Self::Java1204 => 3700,
            Self::Java1211 => 3955,
            Self::Java1214 => 4189,
        }
    }

    pub fn version_name(self) -> &'static str {
        match self {
            Self::Java1204 => "1.20.4",
            Self::Java1211 => "1.21.1",
            Self::Java1214 => "1.21.4",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub world_name: String,
    pub version: MinecraftVersion,
    pub creative_mode: bool,
    pub allow_cheats: bool,
    pub export_zip: bool,
    pub bedrock_floor: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            world_name: "The_Forge_World".to_string(),
            version: MinecraftVersion::Java1211,
            creative_mode: true,
            allow_cheats: true,
            export_zip: false,
            bedrock_floor: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportReport {
    pub output_path: PathBuf,
    pub chunks_written: usize,
    pub regions_written: usize,
    pub placed_voxels: usize,
    pub elapsed_ms: u128,
}

/// Detect the default `.minecraft/saves` directory on Windows, macOS, or Linux.
pub fn detect_minecraft_saves_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let p = PathBuf::from(appdata).join(".minecraft").join("saves");
            if p.exists() {
                return Some(p);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let p = PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("minecraft")
                .join("saves");
            if p.exists() {
                return Some(p);
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let p = PathBuf::from(home).join(".minecraft").join("saves");
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// Parse a block state string like `"minecraft:oak_leaves[persistent=true,distance=1]"` into
/// `(name, Vec<(key, value)>)`.
fn parse_block_state(raw: &str) -> (String, Vec<(String, String)>) {
    let normalized = normalize_block_id(raw);
    if let Some((name, rest)) = normalized.split_once('[') {
        let props_str = rest.trim_end_matches(']');
        let mut props = Vec::new();
        for pair in props_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                props.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
        (name.to_string(), props)
    } else {
        (normalized, Vec::new())
    }
}

fn block_state_to_nbt(raw: &str) -> NbtTag {
    let (name, props) = parse_block_state(raw);
    let mut b = CompoundBuilder::new().insert("Name", NbtTag::String(name));
    if !props.is_empty() {
        let mut pmap = BTreeMap::new();
        for (k, v) in props {
            pmap.insert(k, NbtTag::String(v));
        }
        b = b.insert("Properties", NbtTag::Compound(pmap));
    }
    b.build()
}

/// Multithreaded Minecraft Java Edition 1.20.4 / 1.21+ Anvil world exporter.
/// Streams one 32×32-chunk `.mca` region at a time so huge worlds up to 32,768×32,768 blocks
/// export with constant low memory usage.
pub fn export_anvil_world(
    world: &TerrainWorld,
    destination: &Path,
    opts: &ExportOptions,
) -> Result<ExportReport, String> {
    export_anvil_world_with_progress(world, destination, opts, |_, _| {})
}

/// Same as `export_anvil_world`, invoking `on_progress(fraction_0_to_1, detail_label)` after each region.
pub fn export_anvil_world_with_progress<F>(
    world: &TerrainWorld,
    destination: &Path,
    opts: &ExportOptions,
    mut on_progress: F,
) -> Result<ExportReport, String>
where
    F: FnMut(f32, String),
{
    let start = std::time::Instant::now();
    on_progress(0.02, "Indexing blocks & structures...".to_string());
    let scale = world.world_scale.max(1);
    let total_w = world.world_block_width();
    let total_d = world.world_block_depth();

    // 1. Pre-index 3D voxel edits (paths, bridges), scattered objects, and Blender SceneObjects per chunk
    let mut chunk_voxels: HashMap<(i32, i32), Vec<(usize, i32, usize, String)>> = HashMap::new();
    let mut scaled_grid_edits: HashMap<(usize, usize), Vec<(i32, &str)>> = HashMap::new();
    let mut placed_voxel_count = 0usize;

    let mut push_voxel = |wx: i32, wy: i32, wz: i32, bid: String| {
        if wx < 0
            || wx >= total_w as i32
            || wz < 0
            || wz >= total_d as i32
            || wy < world.min_y
            || wy >= world.max_y
        {
            return;
        }
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        let lx = wx.rem_euclid(16) as usize;
        let lz = wz.rem_euclid(16) as usize;
        chunk_voxels.entry((cx, cz)).or_default().push((lx, wy, lz, bid));
        placed_voxel_count += 1;
    };

    let mut scaled_edit_voxels = 0usize;
    if scale == 1 {
        for (&(wx, wy, wz), bid) in &world.voxel_edits {
            push_voxel(wx, wy, wz, bid.clone());
        }
    } else {
        for (&(gx, wy, gz), bid) in &world.voxel_edits {
            if gx >= 0
                && gx < world.width as i32
                && gz >= 0
                && gz < world.depth as i32
                && wy >= world.min_y
                && wy < world.max_y
            {
                scaled_grid_edits
                    .entry((gx as usize, gz as usize))
                    .or_default()
                    .push((wy, bid.as_str()));
                scaled_edit_voxels += scale * scale;
            }
        }
    }

    for inst in &world.placed_objects {
        if let Some(obj) = world.objects.get(&inst.object_id) {
            let base_x = (inst.x * scale as f32).round() as i32;
            let base_z = (inst.z * scale as f32).round() as i32;
            let base_y =
                world.sample_height_bilinear(inst.x, inst.z).round() as i32 + inst.y_offset + 1;
            for cell in &obj.voxels {
                let (rx, rz) = inst.rotate_xz(cell.x, cell.z);
                push_voxel(
                    base_x + rx,
                    base_y + cell.y,
                    base_z + rz,
                    cell.block_id.clone(),
                );
            }
        }
    }

    for sobj in &world.scene_objects {
        if !sobj.visible {
            continue;
        }
        let shift_x = if scale == 1 {
            0
        } else {
            (sobj.position[0] * (scale as f32 - 1.0)).round() as i32
        };
        let shift_z = if scale == 1 {
            0
        } else {
            (sobj.position[2] * (scale as f32 - 1.0)).round() as i32
        };
        for (wx, wy, wz, bid) in sobj.resolve_world_voxels(&world.objects) {
            push_voxel(wx + shift_x, wy, wz + shift_z, bid);
        }
    }
    drop(push_voxel);
    placed_voxel_count += scaled_edit_voxels;

    // 2. Compute chunk and 32×32 region counts across full exported block dimensions
    let chunks_x = (total_w + 15) / 16;
    let chunks_z = (total_d + 15) / 16;
    let regions_x = (chunks_x + 31) / 32;
    let regions_z = (chunks_z + 31) / 32;
    let chunks_written = chunks_x * chunks_z;
    let regions_written = regions_x * regions_z;

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);

    // 3. Build `level.dat`
    let spawn_x = (total_w / 2) as i32;
    let spawn_z = (total_d / 2) as i32;
    let spawn_y = if scale == 1 {
        (world
            .height_at(spawn_x as usize, spawn_z as usize)
            .max(world.sea_level)
            .ceil() as i32)
            + 2
    } else {
        (world
            .sample_height_bilinear(spawn_x as f32 / scale as f32, spawn_z as f32 / scale as f32)
            .max(world.sea_level)
            .ceil() as i32)
            + 2
    };
    let level_dat_nbt = build_level_dat(opts, spawn_x, spawn_y, spawn_z, world.sea_level as i32);
    let level_dat_bytes = write_nbt_gzip("", &level_dat_nbt)?;

    let scaled_edits_ref = if scale > 1 && !scaled_grid_edits.is_empty() {
        Some(&scaled_grid_edits)
    } else {
        None
    };

    // Helper to build & pack one 32×32-chunk `.mca` region in parallel using Rayon
    let build_region = |rx: i32, rz: i32| -> Result<Vec<u8>, String> {
        let cx_start = rx * 32;
        let cx_end = ((rx + 1) * 32).min(chunks_x as i32);
        let cz_start = rz * 32;
        let cz_end = ((rz + 1) * 32).min(chunks_z as i32);
        let mut region_coords =
            Vec::with_capacity(((cx_end - cx_start) * (cz_end - cz_start)) as usize);
        for cz in cz_start..cz_end {
            for cx in cx_start..cx_end {
                region_coords.push((cx, cz));
            }
        }
        let encoded_chunks: Result<Vec<((i32, i32), Vec<u8>)>, String> = region_coords
            .par_iter()
            .map(|&(cx, cz)| {
                let overlays = chunk_voxels.get(&(cx, cz)).map(|v| v.as_slice());
                let chunk_nbt =
                    build_chunk_nbt(world, cx, cz, opts, overlays, scaled_edits_ref);
                let compressed = write_nbt_zlib("", &chunk_nbt)?;
                Ok(((cx, cz), compressed))
            })
            .collect();
        let encoded_chunks = encoded_chunks?;
        pack_region_mca(&encoded_chunks, now_secs)
    };

    // 4. Stream regions one at a time directly into ZIP or world folder (O(1 region) RAM)
    let output_path = if opts.export_zip {
        let zip_path = if destination.extension().is_some_and(|e| e == "zip") {
            destination.to_path_buf()
        } else {
            destination.with_extension("zip")
        };
        if let Some(parent) = zip_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Create dir error: {e}"))?;
        }
        let file = File::create(&zip_path).map_err(|e| format!("Create zip error: {e}"))?;
        let mut zip = ZipWriter::new(file);
        let zip_opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let root_folder = sanitize_folder_name(&opts.world_name);
        zip.start_file(format!("{root_folder}/level.dat"), zip_opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(&level_dat_bytes).map_err(|e| e.to_string())?;

        let mut done_regions = 0usize;
        for rz in 0..regions_z as i32 {
            for rx in 0..regions_x as i32 {
                let mca_bytes = build_region(rx, rz)?;
                let rel_path = format!("region/r.{rx}.{rz}.mca");
                zip.start_file(format!("{root_folder}/{rel_path}"), zip_opts)
                    .map_err(|e| e.to_string())?;
                zip.write_all(&mca_bytes).map_err(|e| e.to_string())?;
                done_regions += 1;
                let frac = 0.05 + 0.94 * (done_regions as f32 / regions_written.max(1) as f32);
                on_progress(
                    frac,
                    format!("Writing region {done_regions} / {regions_written} (r.{rx}.{rz}.mca)"),
                );
            }
        }
        zip.finish().map_err(|e| e.to_string())?;
        on_progress(1.0, "Finalizing world archive...".to_string());
        zip_path
    } else {
        let world_dir = destination.to_path_buf();
        let region_dir = world_dir.join("region");
        fs::create_dir_all(&region_dir).map_err(|e| format!("Create world dir error: {e}"))?;
        fs::write(world_dir.join("level.dat"), &level_dat_bytes)
            .map_err(|e| format!("Write level.dat error: {e}"))?;
        let mut done_regions = 0usize;
        for rz in 0..regions_z as i32 {
            for rx in 0..regions_x as i32 {
                let mca_bytes = build_region(rx, rz)?;
                let rel_path = format!("region/r.{rx}.{rz}.mca");
                let full = world_dir.join(&rel_path);
                fs::write(&full, &mca_bytes)
                    .map_err(|e| format!("Write {rel_path} error: {e}"))?;
                done_regions += 1;
                let frac = 0.05 + 0.94 * (done_regions as f32 / regions_written.max(1) as f32);
                on_progress(
                    frac,
                    format!("Writing region {done_regions} / {regions_written} (r.{rx}.{rz}.mca)"),
                );
            }
        }
        on_progress(1.0, "World export complete!".to_string());
        world_dir
    };

    Ok(ExportReport {
        output_path,
        chunks_written,
        regions_written,
        placed_voxels: placed_voxel_count,
        elapsed_ms: start.elapsed().as_millis(),
    })
}

fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "The_Forge_World".to_string()
    } else {
        cleaned
    }
}

/// Build a full Minecraft 1.18+ / 1.20+ / 1.21 chunk compound for `(cx, cz)`.
fn build_chunk_nbt<'a>(
    world: &TerrainWorld,
    cx: i32,
    cz: i32,
    opts: &ExportOptions,
    extra_voxels: Option<&'a [(usize, i32, usize, String)]>,
    scaled_grid_edits: Option<&'a HashMap<(usize, usize), Vec<(i32, &'a str)>>>,
) -> NbtTag {
    let min_y = world.min_y; // -64
    let max_y = world.max_y; // 320
    let total_h = (max_y - min_y) as usize; // 384
    let num_sections = total_h / 16; // 24
    let scale = world.world_scale.max(1);
    let total_w = world.world_block_width();
    let total_d = world.world_block_depth();

    // Resolve the 16x16 columns once
    let mut col_surface_y = [0i32; 256];
    let mut col_water_y = [0i32; 256];
    let mut col_surface_blk: Vec<String> = Vec::with_capacity(256);
    let mut col_sub_blk: Vec<String> = Vec::with_capacity(256);
    let mut col_sub_depth = [0u8; 256];
    let mut col_biome = [0u8; 256];

    // Group extra object voxels by section index
    let mut section_extras: Vec<Vec<(usize, usize, usize, &str)>> = vec![Vec::new(); num_sections];

    for lz in 0..16usize {
        for lx in 0..16usize {
            let cidx = lz * 16 + lx;
            if scale == 1 {
                let wx = (cx * 16 + lx as i32).clamp(0, (world.width - 1) as i32) as usize;
                let wz = (cz * 16 + lz as i32).clamp(0, (world.depth - 1) as i32) as usize;
                let resolved = world.resolve_column(wx, wz);
                let h = world.height_at(wx, wz).round() as i32;
                let w_lvl = world.effective_water_level(wx, wz).round() as i32;

                col_surface_y[cidx] = h.clamp(min_y + 1, max_y - 2);
                col_water_y[cidx] = w_lvl.clamp(min_y, max_y - 2);
                col_surface_blk.push(resolved.surface_block);
                col_sub_blk.push(resolved.subsurface_block);
                col_sub_depth[cidx] = resolved.subsurface_depth;
                col_biome[cidx] = resolved.biome;
            } else {
                let bx = (cx * 16 + lx as i32).clamp(0, (total_w - 1) as i32) as usize;
                let bz = (cz * 16 + lz as i32).clamp(0, (total_d - 1) as i32) as usize;
                let fx = bx as f32 / scale as f32;
                let fz = bz as f32 / scale as f32;
                let gx_mat = (fx.round() as usize).min(world.width - 1);
                let gz_mat = (fz.round() as usize).min(world.depth - 1);
                let resolved = world.resolve_column(gx_mat, gz_mat);
                let h = world.sample_height_bilinear(fx, fz).round() as i32;
                let w_lvl = world.sample_water_bilinear(fx, fz).round() as i32;

                col_surface_y[cidx] = h.clamp(min_y + 1, max_y - 2);
                col_water_y[cidx] = w_lvl.clamp(min_y, max_y - 2);
                col_surface_blk.push(resolved.surface_block);
                col_sub_blk.push(resolved.subsurface_block);
                col_sub_depth[cidx] = resolved.subsurface_depth;
                col_biome[cidx] = resolved.biome;

                if let Some(grid_edits) = scaled_grid_edits {
                    let gx = (bx / scale).min(world.width - 1);
                    let gz = (bz / scale).min(world.depth - 1);
                    if let Some(col_edits) = grid_edits.get(&(gx, gz)) {
                        for &(wy, bid) in col_edits {
                            if wy >= min_y && wy < max_y {
                                let rel_y = (wy - min_y) as usize;
                                let sec_idx = rel_y / 16;
                                let ly = rel_y % 16;
                                section_extras[sec_idx].push((lx, ly, lz, bid));
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(voxels) = extra_voxels {
        for (lx, wy, lz, bid) in voxels {
            if *wy >= min_y && *wy < max_y {
                let rel_y = (*wy - min_y) as usize;
                let sec_idx = rel_y / 16;
                let ly = rel_y % 16;
                section_extras[sec_idx].push((*lx, ly, *lz, bid.as_str()));
            }
        }
    }

    // Track exact heightmaps across all sections (including placed trees/structures!)
    let mut motion_blocking = [0u32; 256];
    let mut world_surface = [0u32; 256];
    let mut ocean_floor = [0u32; 256];

    let mut sections_nbt = Vec::with_capacity(num_sections);

    for sec_idx in 0..num_sections {
        let sec_y_coord = (min_y / 16) + sec_idx as i32; // -4..19
        let base_wy = sec_y_coord * 16;

        let mut palette_map: HashMap<&str, u32> = HashMap::new();
        let mut palette_list: Vec<&str> = Vec::new();
        fn intern_block<'a>(
            blk: &'a str,
            map: &mut HashMap<&'a str, u32>,
            list: &mut Vec<&'a str>,
        ) -> u32 {
            if let Some(&id) = map.get(blk) {
                id
            } else {
                let id = list.len() as u32;
                list.push(blk);
                map.insert(blk, id);
                id
            }
        }

        let air_id = intern_block("minecraft:air", &mut palette_map, &mut palette_list);
        let mut blocks = [air_id; 4096];

        // Fill base terrain strata for this 16x16x16 section
        for ly in 0..16usize {
            let wy = base_wy + ly as i32;
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let cidx = lz * 16 + lx;
                    let surf_y = col_surface_y[cidx];
                    let wat_y = col_water_y[cidx];

                    let blk_str: &str = if opts.bedrock_floor && wy <= min_y {
                        "minecraft:bedrock"
                    } else if wy > surf_y {
                        if wy <= wat_y {
                            "minecraft:water"
                        } else {
                            continue; // Already air
                        }
                    } else if wy == surf_y {
                        col_surface_blk[cidx].as_str()
                    } else if wy >= surf_y - col_sub_depth[cidx] as i32 {
                        col_sub_blk[cidx].as_str()
                    } else if wy < 0 {
                        "minecraft:deepslate"
                    } else {
                        "minecraft:stone"
                    };

                    let pid = intern_block(blk_str, &mut palette_map, &mut palette_list);
                    blocks[(ly << 8) | (lz << 4) | lx] = pid;
                }
            }
        }

        // Stamp any placed 3D schematic/tree/rock voxels in this section
        for &(lx, ly, lz, bid) in &section_extras[sec_idx] {
            let pid = intern_block(bid, &mut palette_map, &mut palette_list);
            blocks[(ly << 8) | (lz << 4) | lx] = pid;
        }

        // Update chunk heightmaps from actual written blocks
        for ly in 0..16usize {
            let height_val = ((sec_idx * 16 + ly) + 1) as u32;
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let pid = blocks[(ly << 8) | (lz << 4) | lx];
                    if pid != air_id {
                        let cidx = lz * 16 + lx;
                        let name = palette_list[pid as usize];
                        if height_val > world_surface[cidx] {
                            world_surface[cidx] = height_val;
                        }
                        if height_val > motion_blocking[cidx] {
                            motion_blocking[cidx] = height_val;
                        }
                        if name != "minecraft:water" && height_val > ocean_floor[cidx] {
                            ocean_floor[cidx] = height_val;
                        }
                    }
                }
            }
        }

        // Build `block_states` compound
        let palette_nbt: Vec<NbtTag> = palette_list
            .iter()
            .map(|&name| block_state_to_nbt(name))
            .collect();
        let mut bs_builder = CompoundBuilder::new().insert("palette", NbtTag::List(palette_nbt));
        if palette_list.len() > 1 {
            let bits = (usize::BITS - (palette_list.len() - 1).leading_zeros()).max(4) as usize;
            let packed = pack_non_spanning_longs(&blocks, bits);
            bs_builder = bs_builder.insert("data", NbtTag::LongArray(packed));
        }

        // Build `biomes` compound (4x4x4 cells)
        let mut biome_palette_map: HashMap<&str, u32> = HashMap::new();
        let mut biome_palette: Vec<&str> = Vec::new();
        let mut biome_cells = [0u32; 64];
        for by in 0..4usize {
            for bz in 0..4usize {
                for bx in 0..4usize {
                    let sample_idx = (bz * 4 + 2) * 16 + (bx * 4 + 2);
                    let b_str = biome_by_index(col_biome[sample_idx]).id.as_str();
                    let bid = if let Some(&id) = biome_palette_map.get(b_str) {
                        id
                    } else {
                        let id = biome_palette.len() as u32;
                        biome_palette.push(b_str);
                        biome_palette_map.insert(b_str, id);
                        id
                    };
                    biome_cells[(by << 4) | (bz << 2) | bx] = bid;
                }
            }
        }
        let biome_palette_nbt: Vec<NbtTag> = biome_palette
            .iter()
            .map(|&s| NbtTag::String(s.to_string()))
            .collect();
        let mut biome_builder =
            CompoundBuilder::new().insert("palette", NbtTag::List(biome_palette_nbt));
        if biome_palette.len() > 1 {
            let bits = (usize::BITS - (biome_palette.len() - 1).leading_zeros()).max(1) as usize;
            let packed = pack_non_spanning_longs(&biome_cells, bits);
            biome_builder = biome_builder.insert("data", NbtTag::LongArray(packed));
        }

        let section = CompoundBuilder::new()
            .insert("Y", NbtTag::Byte(sec_y_coord as i8))
            .insert("block_states", bs_builder.build())
            .insert("biomes", biome_builder.build())
            .build();
        sections_nbt.push(section);
    }

    let heightmaps = CompoundBuilder::new()
        .insert(
            "MOTION_BLOCKING",
            NbtTag::LongArray(pack_non_spanning_longs(&motion_blocking, 9)),
        )
        .insert(
            "WORLD_SURFACE",
            NbtTag::LongArray(pack_non_spanning_longs(&world_surface, 9)),
        )
        .insert(
            "OCEAN_FLOOR",
            NbtTag::LongArray(pack_non_spanning_longs(&ocean_floor, 9)),
        )
        .build();

    CompoundBuilder::new()
        .insert("DataVersion", NbtTag::Int(opts.version.data_version()))
        .insert("xPos", NbtTag::Int(cx))
        .insert("yPos", NbtTag::Int(min_y / 16))
        .insert("zPos", NbtTag::Int(cz))
        .insert("Status", NbtTag::String("minecraft:full".to_string()))
        .insert("LastUpdate", NbtTag::Long(0))
        .insert("InhabitedTime", NbtTag::Long(0))
        .insert("isLightOn", NbtTag::Byte(0))
        .insert("sections", NbtTag::List(sections_nbt))
        .insert("Heightmaps", heightmaps)
        .insert("block_entities", NbtTag::List(Vec::new()))
        .insert("block_ticks", NbtTag::List(Vec::new()))
        .insert("fluid_ticks", NbtTag::List(Vec::new()))
        .build()
}

/// Pack compressed chunk payloads into a 4 KiB sector-aligned `.mca` Anvil region binary.
fn pack_region_mca(
    chunks: &[((i32, i32), Vec<u8>)],
    timestamp: u32,
) -> Result<Vec<u8>, String> {
    let mut locations = [0u32; 1024];
    let mut timestamps = [0u32; 1024];
    let mut body = Vec::new();
    let mut current_sector = 2u32; // Sectors 0 and 1 are header tables

    for ((cx, cz), payload) in chunks {
        let idx = (cx.rem_euclid(32) + cz.rem_euclid(32) * 32) as usize;
        let total_bytes = 4 + 1 + payload.len();
        let sector_count = ((total_bytes + 4095) / 4096) as u32;
        if sector_count > 255 {
            return Err(format!("Chunk ({cx}, {cz}) exceeds max 1 MiB Anvil limit"));
        }

        locations[idx] = (current_sector << 8) | (sector_count & 0xFF);
        timestamps[idx] = timestamp;
        current_sector += sector_count;

        // Write 4-byte length (compression byte + payload), 1-byte compression type (2 = Zlib)
        body.write_u32::<BigEndian>((payload.len() + 1) as u32)
            .map_err(|e| e.to_string())?;
        body.write_u8(2).map_err(|e| e.to_string())?;
        body.extend_from_slice(payload);

        let pad = (sector_count as usize * 4096) - total_bytes;
        body.resize(body.len() + pad, 0);
    }

    let mut out = Vec::with_capacity(8192 + body.len());
    for loc in locations {
        out.write_u32::<BigEndian>(loc).map_err(|e| e.to_string())?;
    }
    for ts in timestamps {
        out.write_u32::<BigEndian>(ts).map_err(|e| e.to_string())?;
    }
    out.extend_from_slice(&body);
    Ok(out)
}

/// Build a clean Minecraft Java 1.20.4 / 1.21+ `level.dat` compound.
fn build_level_dat(
    opts: &ExportOptions,
    spawn_x: i32,
    spawn_y: i32,
    spawn_z: i32,
    sea_level: i32,
) -> NbtTag {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let water_height = (sea_level + 63).clamp(1, 128);
    let flat_layers = vec![
        CompoundBuilder::new()
            .insert("block", NbtTag::String("minecraft:bedrock".into()))
            .insert("height", NbtTag::Int(1))
            .build(),
        CompoundBuilder::new()
            .insert("block", NbtTag::String("minecraft:water".into()))
            .insert("height", NbtTag::Int(water_height))
            .build(),
    ];

    let flat_settings = CompoundBuilder::new()
        .insert("biome", NbtTag::String("minecraft:ocean".into()))
        .insert("lakes", NbtTag::Byte(0))
        .insert("features", NbtTag::Byte(0))
        .insert("layers", NbtTag::List(flat_layers))
        .build();

    let overworld_gen = CompoundBuilder::new()
        .insert("type", NbtTag::String("minecraft:flat".into()))
        .insert("settings", flat_settings)
        .build();

    let overworld = CompoundBuilder::new()
        .insert("type", NbtTag::String("minecraft:overworld".into()))
        .insert("generator", overworld_gen)
        .build();

    let dimensions = CompoundBuilder::new()
        .insert("minecraft:overworld", overworld)
        .build();

    let world_gen_settings = CompoundBuilder::new()
        .insert("bonus_chest", NbtTag::Byte(0))
        .insert("generate_features", NbtTag::Byte(0))
        .insert("seed", NbtTag::Long(123456789))
        .insert("dimensions", dimensions)
        .build();

    let version_info = CompoundBuilder::new()
        .insert("Id", NbtTag::Int(opts.version.data_version()))
        .insert(
            "Name",
            NbtTag::String(opts.version.version_name().to_string()),
        )
        .insert("Series", NbtTag::String("main".into()))
        .insert("Snapshot", NbtTag::Byte(0))
        .build();

    let data_packs = CompoundBuilder::new()
        .insert(
            "Enabled",
            NbtTag::List(vec![NbtTag::String("vanilla".into())]),
        )
        .insert("Disabled", NbtTag::List(Vec::new()))
        .build();

    let data = CompoundBuilder::new()
        .insert("DataVersion", NbtTag::Int(opts.version.data_version()))
        .insert("version", NbtTag::Int(19133))
        .insert("Version", version_info)
        .insert("LevelName", NbtTag::String(opts.world_name.clone()))
        .insert(
            "GameType",
            NbtTag::Int(if opts.creative_mode { 1 } else { 0 }),
        )
        .insert(
            "allowCommands",
            NbtTag::Byte(if opts.allow_cheats { 1 } else { 0 }),
        )
        .insert("Difficulty", NbtTag::Byte(2))
        .insert("DifficultyLocked", NbtTag::Byte(0))
        .insert("hardcore", NbtTag::Byte(0))
        .insert("initialized", NbtTag::Byte(1))
        .insert("SpawnX", NbtTag::Int(spawn_x))
        .insert("SpawnY", NbtTag::Int(spawn_y))
        .insert("SpawnZ", NbtTag::Int(spawn_z))
        .insert("SpawnAngle", NbtTag::Float(0.0))
        .insert("Time", NbtTag::Long(6000))
        .insert("DayTime", NbtTag::Long(6000))
        .insert("LastPlayed", NbtTag::Long(now_ms))
        .insert("raining", NbtTag::Byte(0))
        .insert("rainTime", NbtTag::Int(100000))
        .insert("thundering", NbtTag::Byte(0))
        .insert("thunderTime", NbtTag::Int(100000))
        .insert("BorderCenterX", NbtTag::Double(spawn_x as f64))
        .insert("BorderCenterZ", NbtTag::Double(spawn_z as f64))
        .insert("BorderSize", NbtTag::Double(60000000.0))
        .insert("DataPacks", data_packs)
        .insert("WorldGenSettings", world_gen_settings)
        .build();

    CompoundBuilder::new().insert("Data", data).build()
}
