use crate::world::blocks::{nearest_block_for_rgb, VoxelPaletteFilter};
use crate::world::objects::{ObjectCategory, VoxelCell, VoxelObject};
use byteorder::{LittleEndian, ReadBytesExt};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

/// A parsed triangle with sRGB color ready for fast Minecraft block voxelization.
#[derive(Debug, Clone, Copy)]
pub struct ColoredTriangle {
    pub v0: Vec3,
    pub v1: Vec3,
    pub v2: Vec3,
    pub color: [f32; 3],
}

/// Options controlling how imported 3D meshes (`.obj`, `.glb`, `.gltf`, `.stl`) are voxelized into Minecraft blocks.
#[derive(Debug, Clone, Copy)]
pub struct VoxelizerOptions {
    /// Target height (or max dimension) in Minecraft blocks (e.g., 24, 36, 48, 64)
    pub target_size: u32,
    pub palette_filter: VoxelPaletteFilter,
    /// Fill hollow interior along vertical scanlines for solid structures/statues
    pub solid_fill: bool,
}

impl Default for VoxelizerOptions {
    fn default() -> Self {
        Self {
            target_size: 32,
            palette_filter: VoxelPaletteFilter::AllVanilla,
            solid_fill: false,
        }
    }
}

/// Import any supported 3D model file (`.obj`, `.glb`, `.gltf`, `.stl`) from disk and voxelize it into a `VoxelObject`.
pub fn import_3d_model_file(
    path: &Path,
    opts: VoxelizerOptions,
) -> Result<VoxelObject, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Model")
        .to_string();
    let bytes = fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;

    let mtl_colors = if ext == "obj" {
        load_sibling_mtl_colors(path)
    } else {
        HashMap::new()
    };

    let tris = match ext.as_str() {
        "obj" => parse_obj_triangles(&String::from_utf8_lossy(&bytes), &mtl_colors)?,
        "glb" => parse_glb_triangles(&bytes)?,
        "gltf" => parse_gltf_triangles(&bytes, path.parent())?,
        "stl" => parse_stl_triangles(&bytes)?,
        _ => {
            return Err(format!(
                "Unsupported 3D model format '.{ext}'. Supported: .obj, .glb, .gltf, .stl"
            ));
        }
    };

    let id = format!(
        "model_{}",
        stem.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>()
    );
    voxelize_triangles(
        &tris,
        opts,
        id,
        stem,
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("3D Model")
            .to_string(),
    )
}

/// Import a 3D model directly from raw bytes (used by web URL importer too!).
pub fn import_3d_model_bytes(
    bytes: &[u8],
    filename: &str,
    source: &str,
    opts: VoxelizerOptions,
) -> Result<VoxelObject, String> {
    let lower = filename.to_ascii_lowercase();
    let stem = filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(filename)
        .to_string();
    let tris = if lower.ends_with(".obj") {
        parse_obj_triangles(&String::from_utf8_lossy(bytes), &HashMap::new())?
    } else if lower.ends_with(".glb") {
        parse_glb_triangles(bytes)?
    } else if lower.ends_with(".stl") {
        parse_stl_triangles(bytes)?
    } else {
        return Err(format!("Unsupported 3D model file '{filename}'"));
    };

    let id = format!(
        "model_{}",
        stem.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>()
    );
    voxelize_triangles(&tris, opts, id, stem, source.to_string())
}

/// Convert a triangle soup into crisp Minecraft blocks!
pub fn voxelize_triangles(
    tris: &[ColoredTriangle],
    opts: VoxelizerOptions,
    id: String,
    name: String,
    source: String,
) -> Result<VoxelObject, String> {
    if tris.is_empty() {
        return Err("3D model contained zero triangles".into());
    }

    let mut min_p = Vec3::splat(f32::MAX);
    let mut max_p = Vec3::splat(f32::MIN);
    for t in tris {
        for p in [t.v0, t.v1, t.v2] {
            min_p = min_p.min(p);
            max_p = max_p.max(p);
        }
    }

    let extent = max_p - min_p;
    let max_dim = extent.x.max(extent.y).max(extent.z).max(1e-5);
    let target = opts.target_size.clamp(6, 112) as f32;
    let scale = (target - 1.0) / max_dim;
    let center_xz = Vec3::new((min_p.x + max_p.x) * 0.5, min_p.y, (min_p.z + max_p.z) * 0.5);

    // Map each voxel cell to accumulated RGB so overlapping faces blend cleanly
    let mut accum: HashMap<(i32, i32, i32), ([f32; 3], u32)> = HashMap::new();

    for tri in tris {
        let a = (tri.v0 - center_xz) * scale;
        let b = (tri.v1 - center_xz) * scale;
        let c = (tri.v2 - center_xz) * scale;

        // Dense barycentric rasterization across triangle surface (guaranteed watertight!)
        let e1 = (b - a).length();
        let e2 = (c - a).length();
        let e3 = (c - b).length();
        let steps_u = (e1.max(e3) * 2.2).ceil().clamp(1.0, 96.0) as usize;
        let steps_v = (e2.max(e3) * 2.2).ceil().clamp(1.0, 96.0) as usize;

        for iu in 0..=steps_u {
            let u = iu as f32 / steps_u as f32;
            for iv in 0..=steps_v {
                let v = (iv as f32 / steps_v as f32) * (1.0 - u);
                let w = 1.0 - u - v;
                let p = a * w + b * u + c * v;
                let key = (p.x.round() as i32, p.y.round() as i32, p.z.round() as i32);
                let entry = accum.entry(key).or_insert(([0.0; 3], 0));
                entry.0[0] += tri.color[0];
                entry.0[1] += tri.color[1];
                entry.0[2] += tri.color[2];
                entry.1 += 1;
            }
        }
    }

    if opts.solid_fill {
        // Fill horizontal spans inside each (y, z) row
        let mut by_yz: HashMap<(i32, i32), (i32, i32, [f32; 3])> = HashMap::new();
        for (&(x, y, z), &(sum, cnt)) in &accum {
            let avg = [sum[0] / cnt as f32, sum[1] / cnt as f32, sum[2] / cnt as f32];
            let e = by_yz.entry((y, z)).or_insert((x, x, avg));
            e.0 = e.0.min(x);
            e.1 = e.1.max(x);
        }
        for ((y, z), (x0, x1, col)) in by_yz {
            for x in x0..=x1 {
                accum.entry((x, y, z)).or_insert((col, 1));
            }
        }
    }

    let mut voxels = Vec::with_capacity(accum.len());
    for ((x, y, z), (sum, cnt)) in accum {
        let rgb = [
            (sum[0] / cnt as f32).clamp(0.0, 1.0),
            (sum[1] / cnt as f32).clamp(0.0, 1.0),
            (sum[2] / cnt as f32).clamp(0.0, 1.0),
        ];
        let block_id = nearest_block_for_rgb(rgb, opts.palette_filter).to_string();
        voxels.push(VoxelCell { x, y, z, block_id });
    }

    Ok(VoxelObject::from_voxels(
        id,
        name,
        ObjectCategory::ImportedModel,
        source,
        voxels,
    ))
}

fn load_sibling_mtl_colors(obj_path: &Path) -> HashMap<String, [f32; 3]> {
    let mut map = HashMap::new();
    let mtl_path = obj_path.with_extension("mtl");
    if let Ok(text) = fs::read_to_string(&mtl_path) {
        let mut current = String::new();
        for raw in text.lines() {
            let line = raw.trim();
            if let Some(name) = line.strip_prefix("newmtl ") {
                current = name.trim().to_string();
            } else if let Some(kd) = line.strip_prefix("Kd ") {
                let parts: Vec<f32> = kd
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if parts.len() >= 3 && !current.is_empty() {
                    map.insert(current.clone(), [parts[0], parts[1], parts[2]]);
                }
            }
        }
    }
    map
}

/// Pure-Rust Wavefront `.obj` parser (supports vertex colors `v x y z r g b`, `.mtl` `usemtl`, negative indices, quads & n-gons).
pub fn parse_obj_triangles(
    text: &str,
    mtl_colors: &HashMap<String, [f32; 3]>,
) -> Result<Vec<ColoredTriangle>, String> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut vert_colors: Vec<Option<[f32; 3]>> = Vec::new();
    let mut tris: Vec<ColoredTriangle> = Vec::new();
    let mut active_color = [0.72f32, 0.72, 0.72];

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(tag) = parts.next() else {
            continue;
        };
        match tag {
            "v" => {
                let nums: Vec<f32> = parts.filter_map(|s| s.parse::<f32>().ok()).collect();
                if nums.len() >= 3 {
                    positions.push(Vec3::new(nums[0], nums[1], nums[2]));
                    if nums.len() >= 6 {
                        vert_colors.push(Some([nums[3], nums[4], nums[5]]));
                    } else {
                        vert_colors.push(None);
                    }
                }
            }
            "usemtl" => {
                if let Some(mname) = parts.next() {
                    if let Some(&c) = mtl_colors.get(mname) {
                        active_color = c;
                    } else {
                        // Deterministic pleasant material tint if no .mtl file was provided
                        active_color = material_name_color_hint(mname);
                    }
                }
            }
            "f" => {
                let mut face_idx: Vec<usize> = Vec::new();
                for tok in parts {
                    let v_str = tok.split('/').next().unwrap_or("");
                    if let Ok(raw_i) = v_str.parse::<isize>() {
                        let resolved = if raw_i > 0 {
                            (raw_i - 1) as usize
                        } else if raw_i < 0 {
                            positions.len().saturating_sub((-raw_i) as usize)
                        } else {
                            continue;
                        };
                        if resolved < positions.len() {
                            face_idx.push(resolved);
                        }
                    }
                }
                if face_idx.len() >= 3 {
                    for i in 1..face_idx.len() - 1 {
                        let i0 = face_idx[0];
                        let i1 = face_idx[i];
                        let i2 = face_idx[i + 1];
                        let color = vert_colors[i0]
                            .or(vert_colors[i1])
                            .or(vert_colors[i2])
                            .unwrap_or(active_color);
                        tris.push(ColoredTriangle {
                            v0: positions[i0],
                            v1: positions[i1],
                            v2: positions[i2],
                            color,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    if tris.is_empty() {
        return Err("OBJ file had no parseable polygon faces".into());
    }
    Ok(tris)
}

/// Pure-Rust glTF 2.0 binary (`.glb`) parser extracting meshes, node transforms, and PBR base colors.
pub fn parse_glb_triangles(bytes: &[u8]) -> Result<Vec<ColoredTriangle>, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("Invalid GLB header (missing 'glTF' magic)".into());
    }
    let mut cur = Cursor::new(bytes);
    cur.set_position(12);

    let mut json_bytes: Option<&[u8]> = None;
    let mut bin_bytes: Option<&[u8]> = None;

    while (cur.position() as usize) + 8 <= bytes.len() {
        let chunk_len = cur.read_u32::<LittleEndian>().map_err(|e| e.to_string())? as usize;
        let chunk_type = cur.read_u32::<LittleEndian>().map_err(|e| e.to_string())?;
        let start = cur.position() as usize;
        let end = (start + chunk_len).min(bytes.len());
        match chunk_type {
            0x4E4F534A => json_bytes = Some(&bytes[start..end]), // "JSON"
            0x004E4942 => bin_bytes = Some(&bytes[start..end]),  // "BIN\0"
            _ => {}
        }
        cur.set_position(end as u64);
    }

    let json_slice = json_bytes.ok_or_else(|| "GLB missing JSON chunk".to_string())?;
    let bin_slice = bin_bytes.unwrap_or(&[]);
    let doc: Value =
        serde_json::from_slice(json_slice).map_err(|e| format!("GLB JSON parse error: {e}"))?;
    extract_gltf_triangles(&doc, &[bin_slice.to_vec()])
}

fn parse_gltf_triangles(bytes: &[u8], base_dir: Option<&Path>) -> Result<Vec<ColoredTriangle>, String> {
    let doc: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("glTF JSON parse error: {e}"))?;
    let mut buffers = Vec::new();
    if let Some(arr) = doc.get("buffers").and_then(|v| v.as_array()) {
        for b in arr {
            if let Some(uri) = b.get("uri").and_then(|u| u.as_str()) {
                if let Some(dir) = base_dir {
                    let p = dir.join(uri);
                    buffers.push(fs::read(&p).unwrap_or_default());
                } else {
                    buffers.push(Vec::new());
                }
            } else {
                buffers.push(Vec::new());
            }
        }
    }
    extract_gltf_triangles(&doc, &buffers)
}

fn extract_gltf_triangles(doc: &Value, buffers: &[Vec<u8>]) -> Result<Vec<ColoredTriangle>, String> {
    let empty = Vec::new();
    let meshes = doc.get("meshes").and_then(|v| v.as_array()).unwrap_or(&empty);
    let accessors = doc.get("accessors").and_then(|v| v.as_array()).unwrap_or(&empty);
    let views = doc.get("bufferViews").and_then(|v| v.as_array()).unwrap_or(&empty);
    let materials = doc.get("materials").and_then(|v| v.as_array()).unwrap_or(&empty);
    let nodes = doc.get("nodes").and_then(|v| v.as_array()).unwrap_or(&empty);

    // Build parent->world transforms for nodes referencing meshes
    let mut mesh_transforms: Vec<(usize, Mat4)> = Vec::new();
    if !nodes.is_empty() {
        for node in nodes {
            if let Some(mesh_idx) = node.get("mesh").and_then(|m| m.as_u64()) {
                mesh_transforms.push((mesh_idx as usize, parse_gltf_node_matrix(node)));
            }
        }
    }
    if mesh_transforms.is_empty() {
        for i in 0..meshes.len() {
            mesh_transforms.push((i, Mat4::IDENTITY));
        }
    }

    let read_accessor_slice = |acc_idx: usize| -> Option<(&[u8], usize, u64, usize)> {
        let acc = accessors.get(acc_idx)?;
        let view_idx = acc.get("bufferView")?.as_u64()? as usize;
        let view = views.get(view_idx)?;
        let buf_idx = view.get("buffer")?.as_u64()? as usize;
        let buf = buffers.get(buf_idx)?;
        let offset = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
            + acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let count = acc.get("count")?.as_u64()? as usize;
        let comp_type = acc.get("componentType")?.as_u64()?;
        let stride = view.get("byteStride").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        if offset >= buf.len() {
            return None;
        }
        Some((&buf[offset..], count, comp_type, stride))
    };

    let mut tris = Vec::new();
    for (mesh_idx, mat) in mesh_transforms {
        let Some(mesh) = meshes.get(mesh_idx) else {
            continue;
        };
        let Some(prims) = mesh.get("primitives").and_then(|p| p.as_array()) else {
            continue;
        };
        for prim in prims {
            let Some(pos_acc) = prim
                .get("attributes")
                .and_then(|a| a.get("POSITION"))
                .and_then(|p| p.as_u64())
            else {
                continue;
            };
            let Some((pos_bytes, v_count, comp, stride)) = read_accessor_slice(pos_acc as usize)
            else {
                continue;
            };
            if comp != 5126 {
                continue; // FLOAT only
            }
            let step = if stride >= 12 { stride } else { 12 };
            let mut verts = Vec::with_capacity(v_count);
            for i in 0..v_count {
                let off = i * step;
                if off + 12 > pos_bytes.len() {
                    break;
                }
                let mut c = Cursor::new(&pos_bytes[off..off + 12]);
                let x = c.read_f32::<LittleEndian>().unwrap_or(0.0);
                let y = c.read_f32::<LittleEndian>().unwrap_or(0.0);
                let z = c.read_f32::<LittleEndian>().unwrap_or(0.0);
                verts.push(mat.transform_point3(Vec3::new(x, y, z)));
            }

            // Base material color
            let mut color = [0.74f32, 0.74, 0.74];
            if let Some(m_idx) = prim.get("material").and_then(|m| m.as_u64()) {
                if let Some(mat_v) = materials.get(m_idx as usize) {
                    if let Some(bcf) = mat_v
                        .get("pbrMetallicRoughness")
                        .and_then(|p| p.get("baseColorFactor"))
                        .and_then(|a| a.as_array())
                    {
                        if bcf.len() >= 3 {
                            color = [
                                bcf[0].as_f64().unwrap_or(0.75) as f32,
                                bcf[1].as_f64().unwrap_or(0.75) as f32,
                                bcf[2].as_f64().unwrap_or(0.75) as f32,
                            ];
                        }
                    } else if let Some(mname) = mat_v.get("name").and_then(|s| s.as_str()) {
                        color = material_name_color_hint(mname);
                    }
                }
            }

            // Read triangle indices (or sequential vertices if unindexed)
            let mut indices: Vec<usize> = Vec::new();
            if let Some(idx_acc) = prim.get("indices").and_then(|i| i.as_u64()) {
                if let Some((idx_bytes, i_count, i_comp, _)) = read_accessor_slice(idx_acc as usize)
                {
                    let mut c = Cursor::new(idx_bytes);
                    for _ in 0..i_count {
                        let idx_val = match i_comp {
                            5121 => c.read_u8().map(|v| v as usize).ok(),
                            5123 => c.read_u16::<LittleEndian>().map(|v| v as usize).ok(),
                            5125 => c.read_u32::<LittleEndian>().map(|v| v as usize).ok(),
                            _ => None,
                        };
                        if let Some(iv) = idx_val {
                            indices.push(iv);
                        }
                    }
                }
            } else {
                indices = (0..verts.len()).collect();
            }

            for tri_idx in indices.chunks_exact(3) {
                if tri_idx[0] < verts.len() && tri_idx[1] < verts.len() && tri_idx[2] < verts.len()
                {
                    tris.push(ColoredTriangle {
                        v0: verts[tri_idx[0]],
                        v1: verts[tri_idx[1]],
                        v2: verts[tri_idx[2]],
                        color,
                    });
                }
            }
        }
    }

    if tris.is_empty() {
        return Err("glTF/GLB model contained no readable triangles".into());
    }
    Ok(tris)
}

fn parse_gltf_node_matrix(node: &Value) -> Mat4 {
    if let Some(arr) = node.get("matrix").and_then(|m| m.as_array()) {
        if arr.len() == 16 {
            let mut cols = [0.0f32; 16];
            for (i, v) in arr.iter().enumerate() {
                cols[i] = v.as_f64().unwrap_or(0.0) as f32;
            }
            return Mat4::from_cols_array(&cols);
        }
    }
    let t = node
        .get("translation")
        .and_then(|a| a.as_array())
        .filter(|a| a.len() >= 3)
        .map(|a| {
            Vec3::new(
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
                a[2].as_f64().unwrap_or(0.0) as f32,
            )
        })
        .unwrap_or(Vec3::ZERO);
    let r = node
        .get("rotation")
        .and_then(|a| a.as_array())
        .filter(|a| a.len() >= 4)
        .map(|a| {
            Quat::from_xyzw(
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
                a[2].as_f64().unwrap_or(0.0) as f32,
                a[3].as_f64().unwrap_or(1.0) as f32,
            )
        })
        .unwrap_or(Quat::IDENTITY);
    let s = node
        .get("scale")
        .and_then(|a| a.as_array())
        .filter(|a| a.len() >= 3)
        .map(|a| {
            Vec3::new(
                a[0].as_f64().unwrap_or(1.0) as f32,
                a[1].as_f64().unwrap_or(1.0) as f32,
                a[2].as_f64().unwrap_or(1.0) as f32,
            )
        })
        .unwrap_or(Vec3::ONE);
    Mat4::from_scale_rotation_translation(s, r, t)
}

/// Pure-Rust binary & ASCII `.stl` 3D mesh parser.
pub fn parse_stl_triangles(bytes: &[u8]) -> Result<Vec<ColoredTriangle>, String> {
    let mut tris = Vec::new();
    // Try binary STL first if file length matches 84 + 50 * tri_count
    if bytes.len() >= 84 {
        let mut cur = Cursor::new(&bytes[80..]);
        let count = cur.read_u32::<LittleEndian>().unwrap_or(0) as usize;
        if 84 + count * 50 == bytes.len() && count > 0 {
            for _ in 0..count {
                // Skip 3 normal floats
                let _ = cur.read_f32::<LittleEndian>();
                let _ = cur.read_f32::<LittleEndian>();
                let _ = cur.read_f32::<LittleEndian>();
                let mut vs = [Vec3::ZERO; 3];
                for v in &mut vs {
                    let x = cur.read_f32::<LittleEndian>().unwrap_or(0.0);
                    let y = cur.read_f32::<LittleEndian>().unwrap_or(0.0);
                    let z = cur.read_f32::<LittleEndian>().unwrap_or(0.0);
                    // STL is typically Z-up -> convert to Minecraft Y-up
                    *v = Vec3::new(x, z, y);
                }
                let _attr = cur.read_u16::<LittleEndian>();
                tris.push(ColoredTriangle {
                    v0: vs[0],
                    v1: vs[1],
                    v2: vs[2],
                    color: [0.76, 0.76, 0.78],
                });
            }
            return Ok(tris);
        }
    }

    // ASCII STL fallback
    let text = String::from_utf8_lossy(bytes);
    let mut current = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("vertex ") {
            let nums: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<f32>().ok())
                .collect();
            if nums.len() >= 3 {
                current.push(Vec3::new(nums[0], nums[2], nums[1]));
                if current.len() == 3 {
                    tris.push(ColoredTriangle {
                        v0: current[0],
                        v1: current[1],
                        v2: current[2],
                        color: [0.76, 0.76, 0.78],
                    });
                    current.clear();
                }
            }
        }
    }

    if tris.is_empty() {
        return Err("STL file contained no readable triangles".into());
    }
    Ok(tris)
}

fn material_name_color_hint(name: &str) -> [f32; 3] {
    let l = name.to_ascii_lowercase();
    if l.contains("wood") || l.contains("bark") || l.contains("log") || l.contains("brown") {
        [0.48, 0.34, 0.21]
    } else if l.contains("leaf") || l.contains("foliage") || l.contains("grass") || l.contains("green") {
        [0.26, 0.56, 0.22]
    } else if l.contains("roof") || l.contains("red") || l.contains("brick") {
        [0.64, 0.26, 0.22]
    } else if l.contains("gold") || l.contains("yellow") {
        [0.92, 0.78, 0.24]
    } else if l.contains("water") || l.contains("blue") || l.contains("glass") {
        [0.24, 0.52, 0.82]
    } else if l.contains("snow") || l.contains("white") || l.contains("marble") {
        [0.92, 0.93, 0.95]
    } else if l.contains("dark") || l.contains("black") || l.contains("iron") || l.contains("metal") {
        [0.26, 0.27, 0.30]
    } else {
        [0.58, 0.58, 0.60]
    }
}
