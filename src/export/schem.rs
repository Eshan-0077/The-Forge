use crate::export::anvil::MinecraftVersion;
use crate::export::nbt::{read_nbt_auto, write_nbt_gzip, CompoundBuilder, NbtTag};
use crate::world::blocks::normalize_block_id;
use crate::world::objects::{ObjectCategory, VoxelCell, VoxelObject};
use crate::world::terrain::TerrainWorld;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

/// Export the terrain (or a cropped center box if very large) to a WorldEdit/FAWE Sponge Schematic v2 (`.schem`).
pub fn export_sponge_schem(
    world: &TerrainWorld,
    path: &Path,
    version: MinecraftVersion,
    max_extent: usize,
) -> Result<(usize, usize, usize), String> {
    let w = world.width.min(max_extent);
    let l = world.depth.min(max_extent);
    let start_x = (world.width - w) / 2;
    let start_z = (world.depth - l) / 2;

    // Determine tight vertical bounds
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    for dz in 0..l {
        for dx in 0..w {
            let h = world.height_at(start_x + dx, start_z + dz).round() as i32;
            let wl = world.water_levels[(start_z + dz) * world.width + (start_x + dx)]
                .max(world.sea_level)
                .round() as i32;
            min_y = min_y.min(h - 6);
            max_y = max_y.max(h.max(wl) + 2);
        }
    }
    // Include placed objects height
    for inst in &world.placed_objects {
        if let Some(obj) = world.objects.get(&inst.object_id) {
            let bx = inst.x.round() as i32;
            let bz = inst.z.round() as i32;
            if bx >= start_x as i32
                && bx < (start_x + w) as i32
                && bz >= start_z as i32
                && bz < (start_z + l) as i32
            {
                let base_y = world.sample_height_bilinear(inst.x, inst.z).round() as i32 + inst.y_offset;
                max_y = max_y.max(base_y + obj.max_bounds[1] + 1);
            }
        }
    }

    min_y = min_y.max(world.min_y);
    max_y = max_y.min(world.max_y - 1);
    let h = ((max_y - min_y + 1).max(1)) as usize;

    let mut palette_map: HashMap<String, i32> = HashMap::new();
    let mut palette_nbt: BTreeMap<String, NbtTag> = BTreeMap::new();
    let mut intern = |blk: &str| -> i32 {
        let norm = normalize_block_id(blk);
        if let Some(&id) = palette_map.get(&norm) {
            id
        } else {
            let id = palette_map.len() as i32;
            palette_map.insert(norm.clone(), id);
            palette_nbt.insert(norm, NbtTag::Int(id));
            id
        }
    };

    let air_id = intern("minecraft:air");
    let mut grid = vec![air_id; w * h * l];

    for dz in 0..l {
        for dx in 0..w {
            let wx = start_x + dx;
            let wz = start_z + dz;
            let surf_y = world.height_at(wx, wz).round() as i32;
            let wat_y = world.effective_water_level(wx, wz).round() as i32;
            let resolved = world.resolve_column(wx, wz);

            let surf_pid = intern(&resolved.surface_block);
            let sub_pid = intern(&resolved.subsurface_block);
            let stone_pid = intern("minecraft:stone");
            let water_pid = intern("minecraft:water");

            let top = surf_y.max(wat_y).min(max_y);
            for wy in min_y..=top {
                let ly = (wy - min_y) as usize;
                let pid = if wy > surf_y {
                    water_pid
                } else if wy == surf_y {
                    surf_pid
                } else if wy >= surf_y - resolved.subsurface_depth as i32 {
                    sub_pid
                } else {
                    stone_pid
                };
                // Sponge schematic index order: (y * length + z) * width + x
                grid[(ly * l + dz) * w + dx] = pid;
            }
        }
    }

    // Stamp 3D voxel edits (paths, retaining walls, bridges)
    for (&(wx, wy, wz), bid) in &world.voxel_edits {
        if wx >= start_x as i32
            && wx < (start_x + w) as i32
            && wz >= start_z as i32
            && wz < (start_z + l) as i32
            && wy >= min_y
            && wy <= max_y
        {
            let lx = (wx - start_x as i32) as usize;
            let ly = (wy - min_y) as usize;
            let lz = (wz - start_z as i32) as usize;
            grid[(ly * l + lz) * w + lx] = intern(bid);
        }
    }

    // Stamp placed voxel objects & Blender SceneObjects inside schematic bounds
    for inst in &world.placed_objects {
        if let Some(obj) = world.objects.get(&inst.object_id) {
            let base_x = inst.x.round() as i32;
            let base_z = inst.z.round() as i32;
            let base_y = world.sample_height_bilinear(inst.x, inst.z).round() as i32 + inst.y_offset + 1;
            for cell in &obj.voxels {
                let (rx, rz) = inst.rotate_xz(cell.x, cell.z);
                let wx = base_x + rx;
                let wy = base_y + cell.y;
                let wz = base_z + rz;
                if wx >= start_x as i32
                    && wx < (start_x + w) as i32
                    && wz >= start_z as i32
                    && wz < (start_z + l) as i32
                    && wy >= min_y
                    && wy <= max_y
                {
                    let lx = (wx - start_x as i32) as usize;
                    let ly = (wy - min_y) as usize;
                    let lz = (wz - start_z as i32) as usize;
                    grid[(ly * l + lz) * w + lx] = intern(&cell.block_id);
                }
            }
        }
    }

    for sobj in &world.scene_objects {
        if !sobj.visible {
            continue;
        }
        for (wx, wy, wz, bid) in sobj.resolve_world_voxels(&world.objects) {
            if wx >= start_x as i32
                && wx < (start_x + w) as i32
                && wz >= start_z as i32
                && wz < (start_z + l) as i32
                && wy >= min_y
                && wy <= max_y
            {
                let lx = (wx - start_x as i32) as usize;
                let ly = (wy - min_y) as usize;
                let lz = (wz - start_z as i32) as usize;
                grid[(ly * l + lz) * w + lx] = intern(&bid);
            }
        }
    }

    // Encode BlockData using VarInt bytes
    let mut block_data: Vec<i8> = Vec::with_capacity(grid.len());
    for mut id in grid {
        while (id & !0x7F) != 0 {
            block_data.push(((id & 0x7F) | 0x80) as u8 as i8);
            id = ((id as u32) >> 7) as i32;
        }
        block_data.push((id & 0x7F) as u8 as i8);
    }

    let metadata = CompoundBuilder::new()
        .insert("Name", NbtTag::String(world.name.clone()))
        .insert("Author", NbtTag::String("The Forge".into()))
        .insert("WEOffsetX", NbtTag::Int(-(w as i32 / 2)))
        .insert("WEOffsetY", NbtTag::Int(0))
        .insert("WEOffsetZ", NbtTag::Int(-(l as i32 / 2)))
        .build();

    let root = CompoundBuilder::new()
        .insert("Version", NbtTag::Int(2))
        .insert("DataVersion", NbtTag::Int(version.data_version()))
        .insert("Width", NbtTag::Short(w as i16))
        .insert("Height", NbtTag::Short(h as i16))
        .insert("Length", NbtTag::Short(l as i16))
        .insert("PaletteMax", NbtTag::Int(palette_map.len() as i32))
        .insert("Palette", NbtTag::Compound(palette_nbt))
        .insert("BlockData", NbtTag::ByteArray(block_data))
        .insert("Offset", NbtTag::IntArray(vec![0, min_y, 0]))
        .insert("Metadata", metadata)
        .build();

    let gz = write_nbt_gzip("Schematic", &root)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create dir error: {e}"))?;
    }
    fs::write(path, gz).map_err(|e| format!("Write .schem error: {e}"))?;
    Ok((w, h, l))
}

/// Parse a Sponge Schematic v2/v3 (`.schem`) or legacy MCEdit (`.schematic`) binary buffer into a `VoxelObject`.
pub fn parse_schematic_bytes(
    bytes: &[u8],
    id: impl Into<String>,
    name: impl Into<String>,
    source: impl Into<String>,
) -> Result<VoxelObject, String> {
    let (_root_name, root_tag) = read_nbt_auto(bytes)?;
    let root = root_tag
        .as_compound()
        .ok_or_else(|| "Schematic root is not an NBT compound".to_string())?;

    // Sponge v3 nests under `Schematic`
    let comp = root
        .get("Schematic")
        .and_then(|t| t.as_compound())
        .unwrap_or(root);

    let width = comp
        .get("Width")
        .and_then(|t| t.as_short())
        .ok_or_else(|| "Missing Width in schematic".to_string())? as usize;
    let height = comp
        .get("Height")
        .and_then(|t| t.as_short())
        .ok_or_else(|| "Missing Height in schematic".to_string())? as usize;
    let length = comp
        .get("Length")
        .and_then(|t| t.as_short())
        .ok_or_else(|| "Missing Length in schematic".to_string())? as usize;

    let mut voxels = Vec::new();
    let cx = (width / 2) as i32;
    let cz = (length / 2) as i32;

    // Sponge v3 (`Blocks` compound with `Palette` + `Data`) or Sponge v2 (`Palette` + `BlockData`)
    let (palette_opt, data_opt) = if let Some(blocks_comp) = comp.get("Blocks").and_then(|t| t.as_compound()) {
        (
            blocks_comp.get("Palette").and_then(|t| t.as_compound()),
            blocks_comp.get("Data").and_then(|t| t.as_byte_array()),
        )
    } else {
        (
            comp.get("Palette").and_then(|t| t.as_compound()),
            comp.get("BlockData").and_then(|t| t.as_byte_array()),
        )
    };

    if let (Some(palette), Some(block_data)) = (palette_opt, data_opt) {
        let mut id_to_block: HashMap<i32, String> = HashMap::new();
        for (block_name, tag) in palette {
            if let Some(pid) = tag.as_int() {
                id_to_block.insert(pid, normalize_block_id(block_name));
            }
        }

        // Decode VarInt stream
        let mut idx = 0usize;
        let mut cursor = 0usize;
        let total = width * height * length;
        while cursor < block_data.len() && idx < total {
            let mut val: i32 = 0;
            let mut shift = 0;
            loop {
                if cursor >= block_data.len() {
                    break;
                }
                let b = block_data[cursor] as u8;
                cursor += 1;
                val |= ((b & 0x7F) as i32) << shift;
                if (b & 0x80) == 0 {
                    break;
                }
                shift += 7;
                if shift > 35 {
                    break;
                }
            }

            if let Some(blk) = id_to_block.get(&val) {
                if !is_air_block(blk) {
                    let y = idx / (width * length);
                    let rem = idx % (width * length);
                    let z = rem / width;
                    let x = rem % width;
                    voxels.push(VoxelCell {
                        x: x as i32 - cx,
                        y: y as i32,
                        z: z as i32 - cz,
                        block_id: blk.clone(),
                    });
                }
            }
            idx += 1;
        }
    } else if let Some(legacy_blocks) = comp.get("Blocks").and_then(|t| t.as_byte_array()) {
        // Legacy MCEdit `.schematic` numeric block IDs
        let data_bytes = comp.get("Data").and_then(|t| t.as_byte_array());
        let total = (width * height * length).min(legacy_blocks.len());
        for idx in 0..total {
            let bid = legacy_blocks[idx] as u8;
            if bid == 0 {
                continue;
            }
            let meta = data_bytes.and_then(|d| d.get(idx)).copied().unwrap_or(0) as u8;
            let mapped = legacy_block_id_to_modern(bid, meta);
            let y = idx / (width * length);
            let rem = idx % (width * length);
            let z = rem / width;
            let x = rem % width;
            voxels.push(VoxelCell {
                x: x as i32 - cx,
                y: y as i32,
                z: z as i32 - cz,
                block_id: mapped.to_string(),
            });
        }
    } else {
        return Err("Unsupported schematic format (no Palette/BlockData or Blocks array found)".into());
    }

    if voxels.is_empty() {
        return Err("Schematic contained zero non-air blocks".into());
    }

    Ok(VoxelObject::from_voxels(
        id,
        name,
        ObjectCategory::CustomSchematic,
        source,
        voxels,
    ))
}

/// Parse a WorldPainter / TerrainControl `.bo2` text object file into a `VoxelObject`.
pub fn parse_bo2_text(
    text: &str,
    id: impl Into<String>,
    name: impl Into<String>,
    source: impl Into<String>,
) -> Result<VoxelObject, String> {
    let mut in_data = false;
    let mut voxels = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.eq_ignore_ascii_case("[DATA]") {
            in_data = true;
            continue;
        }
        if line.starts_with('[') {
            in_data = false;
            continue;
        }
        if !in_data {
            continue;
        }
        // Format: x,z,y:blockId[.meta]  (note BO2 uses x,z,y!)
        if let Some((coords, block_part)) = line.split_once(':') {
            let parts: Vec<&str> = coords.split(',').collect();
            if parts.len() == 3 {
                if let (Ok(x), Ok(z), Ok(y)) = (
                    parts[0].trim().parse::<i32>(),
                    parts[1].trim().parse::<i32>(),
                    parts[2].trim().parse::<i32>(),
                ) {
                    let block_id = if let Some((id_str, meta_str)) = block_part.trim().split_once('.') {
                        if let Ok(num_id) = id_str.parse::<u8>() {
                            let meta = meta_str.parse::<u8>().unwrap_or(0);
                            legacy_block_id_to_modern(num_id, meta).to_string()
                        } else {
                            normalize_block_id(id_str)
                        }
                    } else if let Ok(num_id) = block_part.trim().parse::<u8>() {
                        legacy_block_id_to_modern(num_id, 0).to_string()
                    } else {
                        normalize_block_id(block_part)
                    };

                    if !is_air_block(&block_id) {
                        voxels.push(VoxelCell { x, y, z, block_id });
                    }
                }
            }
        }
    }

    if voxels.is_empty() {
        return Err("No valid blocks found in [DATA] section of .bo2 file".into());
    }

    Ok(VoxelObject::from_voxels(
        id,
        name,
        ObjectCategory::CustomSchematic,
        source,
        voxels,
    ))
}

fn is_air_block(id: &str) -> bool {
    let base = id.split('[').next().unwrap_or(id);
    matches!(
        base,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "air"
    )
}

fn legacy_block_id_to_modern(id: u8, meta: u8) -> &'static str {
    match id {
        1 => match meta {
            1 | 2 => "minecraft:granite",
            3 | 4 => "minecraft:diorite",
            5 | 6 => "minecraft:andesite",
            _ => "minecraft:stone",
        },
        2 => "minecraft:grass_block",
        3 => match meta {
            1 => "minecraft:coarse_dirt",
            2 => "minecraft:podzol",
            _ => "minecraft:dirt",
        },
        4 => "minecraft:cobblestone",
        5 => match meta {
            1 => "minecraft:spruce_planks",
            _ => "minecraft:oak_planks",
        },
        12 => if meta == 1 { "minecraft:red_sand" } else { "minecraft:sand" },
        13 => "minecraft:gravel",
        17 => match meta & 3 {
            1 => "minecraft:spruce_log",
            2 => "minecraft:birch_log",
            3 => "minecraft:jungle_log",
            _ => "minecraft:oak_log",
        },
        18 => match meta & 3 {
            1 => "minecraft:spruce_leaves[persistent=true]",
            2 => "minecraft:birch_leaves[persistent=true]",
            3 => "minecraft:jungle_leaves[persistent=true]",
            _ => "minecraft:oak_leaves[persistent=true]",
        },
        24 => "minecraft:sandstone",
        48 => "minecraft:mossy_cobblestone",
        49 => "minecraft:obsidian",
        80 => "minecraft:snow_block",
        98 => match meta {
            1 => "minecraft:mossy_stone_bricks",
            2 => "minecraft:cracked_stone_bricks",
            _ => "minecraft:stone_bricks",
        },
        161 => "minecraft:oak_leaves[persistent=true]",
        162 => "minecraft:dark_oak_log",
        _ => "minecraft:stone",
    }
}
