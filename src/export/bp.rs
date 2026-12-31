use crate::export::nbt::{read_nbt_auto, NbtTag};
use crate::world::objects::{ObjectCategory, VoxelCell, VoxelObject};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// JSON representation supported for `.bp` blueprint files (lightweight custom/community format).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BpJsonFile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    palette: Vec<String>,
    /// Compact `[x, y, z, palette_idx]` entries
    #[serde(default)]
    voxels: Vec<[i32; 4]>,
    /// Alternative explicit block list
    #[serde(default)]
    blocks: Vec<BpJsonBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BpJsonBlock {
    x: i32,
    y: i32,
    z: i32,
    block: String,
}

/// Parse a `.bp` (Minecraft Blueprint) file into a ground-anchored `VoxelObject`.
/// Supports:
/// 1. Axiom / NBT `.bp` blueprints (gzip/zlib/raw NBT with `BlockRegion` / `Palette`+`BlockData` or `blocks`+`palette`)
/// 2. JSON `.bp` blueprints (`palette` + `voxels` or `blocks` array)
/// 3. Plain-text line blueprints (`x,y,z:minecraft:block_id` or `x y z minecraft:block_id`)
pub fn parse_bp_bytes(
    bytes: &[u8],
    id: impl Into<String>,
    name: impl Into<String>,
    source: impl Into<String>,
) -> Result<VoxelObject, String> {
    let id = id.into();
    let default_name = name.into();
    let source = source.into();

    // 1. Try JSON `.bp` format first if input looks like JSON text
    if let Ok(text) = std::str::from_utf8(bytes) {
        let trimmed = text.trim();
        if trimmed.starts_with('{') {
            if let Ok(parsed) = serde_json::from_str::<BpJsonFile>(trimmed) {
                let mut cells = Vec::new();
                for [x, y, z, pi] in parsed.voxels {
                    if let Some(bid) = parsed.palette.get(pi as usize) {
                        if !is_air(bid) {
                            cells.push(VoxelCell {
                                x,
                                y,
                                z,
                                block_id: normalize_block_id(bid),
                            });
                        }
                    }
                }
                for b in parsed.blocks {
                    if !is_air(&b.block) {
                        cells.push(VoxelCell {
                            x: b.x,
                            y: b.y,
                            z: b.z,
                            block_id: normalize_block_id(&b.block),
                        });
                    }
                }
                if !cells.is_empty() {
                    let final_name = parsed.name.unwrap_or(default_name);
                    return Ok(build_centered_bp(id, final_name, source, cells));
                }
            }
        }
    }

    // 2. Try binary/compressed NBT `.bp` format (Axiom / Sponge-like / Structure-like NBT)
    if let Ok((_, root_tag)) = read_nbt_auto(bytes) {
        if let Some(root) = root_tag.as_compound() {
            if let Some(cells) = extract_nbt_blueprint_voxels(root) {
                if !cells.is_empty() {
                    let bp_name = root
                        .get("Header")
                        .and_then(|t| t.as_compound())
                        .and_then(|h| h.get("Name"))
                        .and_then(|n| n.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or(default_name);
                    return Ok(build_centered_bp(id, bp_name, source, cells));
                }
            }
        }
    }

    // 3. Fallback: plain-text coordinate lines (`x,y,z:minecraft:oak_log` or `x y z oak_log`)
    if let Ok(text) = std::str::from_utf8(bytes) {
        let mut cells = Vec::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            if let Some((coords, block_part)) = line.split_once(':') {
                let parts: Vec<&str> = coords.split(',').collect();
                if parts.len() == 3 {
                    if let (Ok(x), Ok(y), Ok(z)) = (
                        parts[0].trim().parse::<i32>(),
                        parts[1].trim().parse::<i32>(),
                        parts[2].trim().parse::<i32>(),
                    ) {
                        let bid = normalize_block_id(block_part.trim());
                        if !is_air(&bid) {
                            cells.push(VoxelCell { x, y, z, block_id: bid });
                        }
                        continue;
                    }
                }
            }
            let ws: Vec<&str> = line.split_whitespace().collect();
            if ws.len() >= 4 {
                if let (Ok(x), Ok(y), Ok(z)) = (
                    ws[0].parse::<i32>(),
                    ws[1].parse::<i32>(),
                    ws[2].parse::<i32>(),
                ) {
                    let bid = normalize_block_id(ws[3]);
                    if !is_air(&bid) {
                        cells.push(VoxelCell { x, y, z, block_id: bid });
                    }
                }
            }
        }
        if !cells.is_empty() {
            return Ok(build_centered_bp(id, default_name, source, cells));
        }
    }

    Err("Unrecognized or empty .bp blueprint file".into())
}

/// Serialize a `VoxelObject` into a compact JSON `.bp` blueprint string.
pub fn serialize_bp_json(obj: &VoxelObject) -> Result<String, String> {
    let mut palette: Vec<String> = Vec::new();
    let mut index_map: BTreeMap<String, i32> = BTreeMap::new();
    let mut voxels: Vec<[i32; 4]> = Vec::with_capacity(obj.voxels.len());

    for cell in &obj.voxels {
        let idx = *index_map.entry(cell.block_id.clone()).or_insert_with(|| {
            let next = palette.len() as i32;
            palette.push(cell.block_id.clone());
            next
        });
        voxels.push([cell.x, cell.y, cell.z, idx]);
    }

    let file = BpJsonFile {
        name: Some(obj.name.clone()),
        palette,
        voxels,
        blocks: Vec::new(),
    };
    serde_json::to_string(&file).map_err(|e| format!("Serialize .bp error: {e}"))
}

fn extract_nbt_blueprint_voxels(root: &BTreeMap<String, NbtTag>) -> Option<Vec<VoxelCell>> {
    // Format A: Vanilla Structure / Blueprint style (`palette` + `blocks` list of {pos, state})
    if let (Some(pal_list), Some(blk_list)) = (
        root.get("palette")
            .or_else(|| root.get("Palette"))
            .and_then(|t| t.as_list()),
        root.get("blocks")
            .or_else(|| root.get("Blocks"))
            .and_then(|t| t.as_list()),
    ) {
        let mut palette = Vec::with_capacity(pal_list.len());
        for entry in pal_list {
            if let Some(comp) = entry.as_compound() {
                if let Some(name) = comp.get("Name").and_then(|n| n.as_str()) {
                    palette.push(format_block_state_from_nbt(name, comp.get("Properties")));
                    continue;
                }
            }
            if let Some(s) = entry.as_str() {
                palette.push(normalize_block_id(s));
            } else {
                palette.push("minecraft:stone".to_string());
            }
        }

        let mut cells = Vec::new();
        for b in blk_list {
            let Some(bc) = b.as_compound() else {
                continue;
            };
            let state = bc.get("state").and_then(|t| t.as_int()).unwrap_or(-1);
            let Some(bid) = palette.get(state as usize) else {
                continue;
            };
            if is_air(bid) {
                continue;
            }
            if let Some(pos) = bc.get("pos").and_then(|t| t.as_list()) {
                if pos.len() == 3 {
                    let x = pos[0].as_int().unwrap_or(0);
                    let y = pos[1].as_int().unwrap_or(0);
                    let z = pos[2].as_int().unwrap_or(0);
                    cells.push(VoxelCell {
                        x,
                        y,
                        z,
                        block_id: bid.clone(),
                    });
                }
            }
        }
        if !cells.is_empty() {
            return Some(cells);
        }
    }

    // Format B: Axiom `BlockRegion` chunked section list (`BlockRegion: [ { X, Y, Z, BlockStates: { palette, data } } ]`)
    if let Some(regions) = root.get("BlockRegion").and_then(|t| t.as_list()) {
        let mut cells = Vec::new();
        for sec in regions {
            let Some(sc) = sec.as_compound() else {
                continue;
            };
            let sx = sc.get("X").and_then(|t| t.as_int()).unwrap_or(0) * 16;
            let sy = sc.get("Y").and_then(|t| t.as_int()).unwrap_or(0) * 16;
            let sz = sc.get("Z").and_then(|t| t.as_int()).unwrap_or(0) * 16;
            let Some(bs) = sc.get("BlockStates").and_then(|t| t.as_compound()) else {
                continue;
            };
            let Some(pal_list) = bs.get("palette").and_then(|t| t.as_list()) else {
                continue;
            };
            let mut palette = Vec::with_capacity(pal_list.len());
            for entry in pal_list {
                if let Some(comp) = entry.as_compound() {
                    let name = comp
                        .get("Name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("minecraft:air");
                    palette.push(format_block_state_from_nbt(name, comp.get("Properties")));
                } else {
                    palette.push("minecraft:air".to_string());
                }
            }
            if palette.is_empty() {
                continue;
            }
            if palette.len() == 1 {
                if !is_air(&palette[0]) {
                    for ly in 0..16 {
                        for lz in 0..16 {
                            for lx in 0..16 {
                                cells.push(VoxelCell {
                                    x: sx + lx,
                                    y: sy + ly,
                                    z: sz + lz,
                                    block_id: palette[0].clone(),
                                });
                            }
                        }
                    }
                }
                continue;
            }
            if let Some(longs) = bs.get("data").and_then(|t| t.as_long_array()) {
                let bits = ((palette.len() - 1).ilog2() as usize + 1).max(4);
                let per_long = 64 / bits;
                let mask = (1u64 << bits) - 1;
                for idx in 0..4096usize {
                    let li = idx / per_long;
                    let off = (idx % per_long) * bits;
                    if let Some(&raw) = longs.get(li) {
                        let pi = (((raw as u64) >> off) & mask) as usize;
                        if let Some(bid) = palette.get(pi) {
                            if !is_air(bid) {
                                let lx = (idx & 15) as i32;
                                let lz = ((idx >> 4) & 15) as i32;
                                let ly = ((idx >> 8) & 15) as i32;
                                cells.push(VoxelCell {
                                    x: sx + lx,
                                    y: sy + ly,
                                    z: sz + lz,
                                    block_id: bid.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }
        if !cells.is_empty() {
            return Some(cells);
        }
    }

    None
}

fn format_block_state_from_nbt(name: &str, props: Option<&NbtTag>) -> String {
    let base = normalize_block_id(name);
    if let Some(pc) = props.and_then(|p| p.as_compound()) {
        if !pc.is_empty() {
            let mut pairs = Vec::with_capacity(pc.len());
            for (k, v) in pc {
                if let Some(vs) = v.as_str() {
                    pairs.push(format!("{k}={vs}"));
                }
            }
            if !pairs.is_empty() {
                return format!("{base}[{}]", pairs.join(","));
            }
        }
    }
    base
}

fn normalize_block_id(raw: &str) -> String {
    if raw.contains(':') {
        raw.to_string()
    } else {
        format!("minecraft:{raw}")
    }
}

fn is_air(bid: &str) -> bool {
    matches!(
        bid,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "air"
    )
}

fn build_centered_bp(
    id: String,
    name: String,
    source: String,
    mut cells: Vec<VoxelCell>,
) -> VoxelObject {
    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut min_z = i32::MAX;
    let mut max_z = i32::MIN;

    for c in &cells {
        min_x = min_x.min(c.x);
        max_x = max_x.max(c.x);
        min_y = min_y.min(c.y);
        min_z = min_z.min(c.z);
        max_z = max_z.max(c.z);
    }

    let cx = (min_x + max_x) / 2;
    let cz = (min_z + max_z) / 2;
    for c in &mut cells {
        c.x -= cx;
        c.y -= min_y;
        c.z -= cz;
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::CustomSchematic, source, cells)
}
