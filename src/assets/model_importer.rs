use crate::world::blocks::{nearest_block_for_rgb, VoxelPaletteFilter};
use crate::world::objects::{ObjectCategory, VoxelCell, VoxelObject};
use byteorder::{LittleEndian, ReadBytesExt};
use glam::{Mat4, Quat, Vec2, Vec3};
use image::RgbaImage;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

/// A parsed triangle with base color, optional UVs, and optional albedo texture index.
#[derive(Debug, Clone, Copy)]
pub struct ColoredTriangle {
    pub v0: Vec3,
    pub v1: Vec3,
    pub v2: Vec3,
    pub uv0: Vec2,
    pub uv1: Vec2,
    pub uv2: Vec2,
    pub color: [f32; 3],
    pub texture_idx: Option<usize>,
    /// True for OBJ (OpenGL bottom-left UV origin), false for glTF (top-left UV origin)
    pub flip_v: bool,
}

/// Complete parsed 3D mesh + loaded albedo textures ready for pixel-accurate Minecraft voxelization.
pub struct ParsedModel {
    pub tris: Vec<ColoredTriangle>,
    pub textures: Vec<RgbaImage>,
}

/// Options controlling how imported 3D meshes (`.obj`, `.glb`, `.gltf`, `.stl`) are voxelized into Minecraft blocks.
#[derive(Debug, Clone, Copy)]
pub struct VoxelizerOptions {
    /// Target height (or max dimension) in Minecraft blocks (e.g., 24, 36, 48, 64)
    pub target_size: u32,
    pub palette_filter: VoxelPaletteFilter,
    /// Fill hollow interior along horizontal scanlines for solid structures/statues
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

    let parsed = match ext.as_str() {
        "obj" => {
            let (mtl_colors, mtl_tex_idx, textures) = load_sibling_mtl_assets(path);
            let tris = parse_obj_triangles_textured(
                &String::from_utf8_lossy(&bytes),
                &mtl_colors,
                &mtl_tex_idx,
            )?;
            ParsedModel { tris, textures }
        }
        "glb" => parse_glb_model(&bytes)?,
        "gltf" => parse_gltf_model(&bytes, path.parent())?,
        "stl" => ParsedModel {
            tris: parse_stl_triangles(&bytes)?,
            textures: Vec::new(),
        },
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
    voxelize_model(
        &parsed,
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
    let parsed = if lower.ends_with(".obj") {
        ParsedModel {
            tris: parse_obj_triangles(&String::from_utf8_lossy(bytes), &HashMap::new())?,
            textures: Vec::new(),
        }
    } else if lower.ends_with(".glb") {
        parse_glb_model(bytes)?
    } else if lower.ends_with(".stl") {
        ParsedModel {
            tris: parse_stl_triangles(bytes)?,
            textures: Vec::new(),
        }
    } else {
        return Err(format!("Unsupported 3D model file '{filename}'"));
    };

    let id = format!(
        "model_{}",
        stem.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>()
    );
    voxelize_model(&parsed, opts, id, stem, source.to_string())
}

/// Backwards-compatible wrapper for untextured triangle voxelization.
pub fn voxelize_triangles(
    tris: &[ColoredTriangle],
    opts: VoxelizerOptions,
    id: String,
    name: String,
    source: String,
) -> Result<VoxelObject, String> {
    let model = ParsedModel {
        tris: tris.to_vec(),
        textures: Vec::new(),
    };
    voxelize_model(&model, opts, id, name, source)
}

/// Convert a textured or colored 3D model into crisp Minecraft blocks with UV texture sampling!
pub fn voxelize_model(
    model: &ParsedModel,
    opts: VoxelizerOptions,
    id: String,
    name: String,
    source: String,
) -> Result<VoxelObject, String> {
    let tris = &model.tris;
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

    let mut accum: HashMap<(i32, i32, i32), ([f32; 3], u32)> = HashMap::new();

    for tri in tris {
        let a = (tri.v0 - center_xz) * scale;
        let b = (tri.v1 - center_xz) * scale;
        let c = (tri.v2 - center_xz) * scale;

        let tex_opt = tri.texture_idx.and_then(|ti| model.textures.get(ti));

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

                let sample_col = if let Some(img) = tex_opt {
                    let uv = tri.uv0 * w + tri.uv1 * u + tri.uv2 * v;
                    let tex_rgb = sample_texture_rgb(img, uv.x, uv.y, tri.flip_v);
                    [
                        tex_rgb[0] * tri.color[0],
                        tex_rgb[1] * tri.color[1],
                        tex_rgb[2] * tri.color[2],
                    ]
                } else {
                    tri.color
                };

                let key = (p.x.round() as i32, p.y.round() as i32, p.z.round() as i32);
                let entry = accum.entry(key).or_insert(([0.0; 3], 0));
                entry.0[0] += sample_col[0];
                entry.0[1] += sample_col[1];
                entry.0[2] += sample_col[2];
                entry.1 += 1;
            }
        }
    }

    if opts.solid_fill {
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

#[inline]
fn sample_texture_rgb(img: &RgbaImage, u: f32, v: f32, flip_v: bool) -> [f32; 3] {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return [1.0, 1.0, 1.0];
    }
    let su = u.rem_euclid(1.0);
    let sv_raw = v.rem_euclid(1.0);
    let sv = if flip_v { 1.0 - sv_raw } else { sv_raw };
    let px = ((su * (w as f32 - 1.0)).round() as u32).min(w - 1);
    let py = ((sv * (h as f32 - 1.0)).round() as u32).min(h - 1);
    let p = img.get_pixel(px, py);
    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
}

/// Load sibling `.mtl` diffuse colors (`Kd`) AND albedo texture images (`map_Kd`) for an `.obj` file!
fn load_sibling_mtl_assets(
    obj_path: &Path,
) -> (
    HashMap<String, [f32; 3]>,
    HashMap<String, usize>,
    Vec<RgbaImage>,
) {
    let mut colors = HashMap::new();
    let mut tex_map = HashMap::new();
    let mut textures = Vec::new();
    let base_dir = obj_path.parent().unwrap_or_else(|| Path::new("."));

    // Check mtllib directive inside OBJ, plus default <stem>.mtl fallback
    let mut mtl_paths = vec![obj_path.with_extension("mtl")];
    if let Ok(obj_text) = fs::read_to_string(obj_path) {
        for raw in obj_text.lines().take(60) {
            let line = raw.trim();
            if let Some(rest) = line.strip_prefix("mtllib ") {
                let candidate = base_dir.join(rest.trim());
                if !mtl_paths.contains(&candidate) {
                    mtl_paths.insert(0, candidate);
                }
            }
        }
    }

    for mtl_path in mtl_paths {
        let Ok(text) = fs::read_to_string(&mtl_path) else {
            continue;
        };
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
                    colors.insert(current.clone(), [parts[0], parts[1], parts[2]]);
                }
            } else if let Some(tex_rel) = line.strip_prefix("map_Kd ") {
                if !current.is_empty() {
                    // Handle optional MTL flags like `-s 1 1` by taking last path token or full trimmed path
                    let trimmed = tex_rel.trim();
                    let candidate = base_dir.join(trimmed);
                    let fallback = base_dir.join(trimmed.split_whitespace().last().unwrap_or(trimmed));
                    let chosen = if candidate.exists() {
                        candidate
                    } else {
                        fallback
                    };
                    if let Ok(img) = image::open(&chosen) {
                        let idx = textures.len();
                        textures.push(img.to_rgba8());
                        tex_map.insert(current.clone(), idx);
                    }
                }
            }
        }
    }

    (colors, tex_map, textures)
}

/// Pure-Rust Wavefront `.obj` parser (backwards-compatible untextured entry point).
pub fn parse_obj_triangles(
    text: &str,
    mtl_colors: &HashMap<String, [f32; 3]>,
) -> Result<Vec<ColoredTriangle>, String> {
    parse_obj_triangles_textured(text, mtl_colors, &HashMap::new())
}

/// Full Wavefront `.obj` parser supporting `v` (and vertex colors), `vt` UVs, `usemtl`, `.mtl` `Kd` + `map_Kd` textures, negative indices, quads & n-gons.
pub fn parse_obj_triangles_textured(
    text: &str,
    mtl_colors: &HashMap<String, [f32; 3]>,
    mtl_tex_idx: &HashMap<String, usize>,
) -> Result<Vec<ColoredTriangle>, String> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut texcoords: Vec<Vec2> = Vec::new();
    let mut vert_colors: Vec<Option<[f32; 3]>> = Vec::new();
    let mut tris: Vec<ColoredTriangle> = Vec::new();
    let mut active_color = [1.0f32, 1.0, 1.0];
    let mut has_material_color = false;
    let mut active_tex: Option<usize> = None;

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
            "vt" => {
                let nums: Vec<f32> = parts.filter_map(|s| s.parse::<f32>().ok()).collect();
                if nums.len() >= 2 {
                    texcoords.push(Vec2::new(nums[0], nums[1]));
                }
            }
            "usemtl" => {
                if let Some(mname) = parts.next() {
                    active_tex = mtl_tex_idx.get(mname).copied();
                    if let Some(&c) = mtl_colors.get(mname) {
                        active_color = c;
                        has_material_color = true;
                    } else if active_tex.is_some() {
                        active_color = [1.0, 1.0, 1.0];
                        has_material_color = true;
                    } else {
                        active_color = material_name_color_hint(mname);
                        has_material_color = true;
                    }
                }
            }
            "f" => {
                let mut face_verts: Vec<(usize, Option<usize>)> = Vec::new();
                for tok in parts {
                    let mut comps = tok.split('/');
                    let v_str = comps.next().unwrap_or("");
                    let vt_str = comps.next().unwrap_or("");
                    if let Ok(raw_i) = v_str.parse::<isize>() {
                        let resolved_v = if raw_i > 0 {
                            (raw_i - 1) as usize
                        } else if raw_i < 0 {
                            positions.len().saturating_sub((-raw_i) as usize)
                        } else {
                            continue;
                        };
                        let resolved_vt = vt_str.parse::<isize>().ok().and_then(|ti| {
                            let idx = if ti > 0 {
                                (ti - 1) as usize
                            } else if ti < 0 {
                                texcoords.len().saturating_sub((-ti) as usize)
                            } else {
                                return None;
                            };
                            (idx < texcoords.len()).then_some(idx)
                        });
                        if resolved_v < positions.len() {
                            face_verts.push((resolved_v, resolved_vt));
                        }
                    }
                }
                if face_verts.len() >= 3 {
                    let default_col = if has_material_color {
                        active_color
                    } else {
                        [0.72, 0.72, 0.72]
                    };
                    for i in 1..face_verts.len() - 1 {
                        let (i0, t0) = face_verts[0];
                        let (i1, t1) = face_verts[i];
                        let (i2, t2) = face_verts[i + 1];
                        let color = vert_colors[i0]
                            .or(vert_colors[i1])
                            .or(vert_colors[i2])
                            .unwrap_or(default_col);
                        let has_uvs = t0.is_some() && t1.is_some() && t2.is_some();
                        tris.push(ColoredTriangle {
                            v0: positions[i0],
                            v1: positions[i1],
                            v2: positions[i2],
                            uv0: t0.map(|k| texcoords[k]).unwrap_or(Vec2::ZERO),
                            uv1: t1.map(|k| texcoords[k]).unwrap_or(Vec2::ZERO),
                            uv2: t2.map(|k| texcoords[k]).unwrap_or(Vec2::ZERO),
                            color,
                            texture_idx: if has_uvs { active_tex } else { None },
                            flip_v: true,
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

/// Pure-Rust glTF 2.0 binary (`.glb`) parser extracting meshes, UVs, node transforms, PBR base colors, AND embedded albedo textures!
pub fn parse_glb_model(bytes: &[u8]) -> Result<ParsedModel, String> {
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
            0x4E4F534A => json_bytes = Some(&bytes[start..end]),
            0x004E4942 => bin_bytes = Some(&bytes[start..end]),
            _ => {}
        }
        cur.set_position(end as u64);
    }

    let json_slice = json_bytes.ok_or_else(|| "GLB missing JSON chunk".to_string())?;
    let bin_slice = bin_bytes.unwrap_or(&[]);
    let doc: Value =
        serde_json::from_slice(json_slice).map_err(|e| format!("GLB JSON parse error: {e}"))?;
    extract_gltf_model(&doc, &[bin_slice.to_vec()], None)
}

fn parse_gltf_model(bytes: &[u8], base_dir: Option<&Path>) -> Result<ParsedModel, String> {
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
    extract_gltf_model(&doc, &buffers, base_dir)
}

fn extract_gltf_model(
    doc: &Value,
    buffers: &[Vec<u8>],
    base_dir: Option<&Path>,
) -> Result<ParsedModel, String> {
    let empty = Vec::new();
    let meshes = doc.get("meshes").and_then(|v| v.as_array()).unwrap_or(&empty);
    let accessors = doc.get("accessors").and_then(|v| v.as_array()).unwrap_or(&empty);
    let views = doc.get("bufferViews").and_then(|v| v.as_array()).unwrap_or(&empty);
    let materials = doc.get("materials").and_then(|v| v.as_array()).unwrap_or(&empty);
    let gltf_textures = doc.get("textures").and_then(|v| v.as_array()).unwrap_or(&empty);
    let gltf_images = doc.get("images").and_then(|v| v.as_array()).unwrap_or(&empty);
    let nodes = doc.get("nodes").and_then(|v| v.as_array()).unwrap_or(&empty);

    // Decode all embedded or external glTF images into RGBA buffers
    let mut decoded_images: Vec<Option<usize>> = Vec::with_capacity(gltf_images.len());
    let mut textures: Vec<RgbaImage> = Vec::new();
    for img_v in gltf_images {
        let mut loaded: Option<RgbaImage> = None;
        if let Some(bv_idx) = img_v.get("bufferView").and_then(|v| v.as_u64()) {
            if let Some(bv) = views.get(bv_idx as usize) {
                let buf_idx = bv.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let off = bv.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let len = bv.get("byteLength").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if let Some(buf) = buffers.get(buf_idx) {
                    if off + len <= buf.len() {
                        if let Ok(im) = image::load_from_memory(&buf[off..off + len]) {
                            loaded = Some(im.to_rgba8());
                        }
                    }
                }
            }
        } else if let (Some(uri), Some(dir)) = (img_v.get("uri").and_then(|u| u.as_str()), base_dir)
        {
            if let Ok(im) = image::open(dir.join(uri)) {
                loaded = Some(im.to_rgba8());
            }
        }
        if let Some(im) = loaded {
            let idx = textures.len();
            textures.push(im);
            decoded_images.push(Some(idx));
        } else {
            decoded_images.push(None);
        }
    }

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
            let Some(attrs) = prim.get("attributes") else {
                continue;
            };
            let Some(pos_acc) = attrs.get("POSITION").and_then(|p| p.as_u64()) else {
                continue;
            };
            let Some((pos_bytes, v_count, comp, stride)) = read_accessor_slice(pos_acc as usize)
            else {
                continue;
            };
            if comp != 5126 {
                continue;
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

            // Optional TEXCOORD_0 UVs
            let mut uvs: Vec<Vec2> = Vec::new();
            if let Some(uv_acc) = attrs.get("TEXCOORD_0").and_then(|u| u.as_u64()) {
                if let Some((uv_bytes, uv_count, uv_comp, uv_stride)) =
                    read_accessor_slice(uv_acc as usize)
                {
                    if uv_comp == 5126 {
                        let ustep = if uv_stride >= 8 { uv_stride } else { 8 };
                        for i in 0..uv_count {
                            let off = i * ustep;
                            if off + 8 > uv_bytes.len() {
                                break;
                            }
                            let mut c = Cursor::new(&uv_bytes[off..off + 8]);
                            let u = c.read_f32::<LittleEndian>().unwrap_or(0.0);
                            let v = c.read_f32::<LittleEndian>().unwrap_or(0.0);
                            uvs.push(Vec2::new(u, v));
                        }
                    }
                }
            }

            // Material baseColorFactor & baseColorTexture
            let mut color = [1.0f32, 1.0, 1.0];
            let mut tex_idx: Option<usize> = None;
            let mut has_mat = false;
            if let Some(m_idx) = prim.get("material").and_then(|m| m.as_u64()) {
                if let Some(mat_v) = materials.get(m_idx as usize) {
                    if let Some(pbr) = mat_v.get("pbrMetallicRoughness") {
                        if let Some(bcf) = pbr.get("baseColorFactor").and_then(|a| a.as_array()) {
                            if bcf.len() >= 3 {
                                color = [
                                    bcf[0].as_f64().unwrap_or(1.0) as f32,
                                    bcf[1].as_f64().unwrap_or(1.0) as f32,
                                    bcf[2].as_f64().unwrap_or(1.0) as f32,
                                ];
                                has_mat = true;
                            }
                        }
                        if let Some(gt_idx) = pbr
                            .get("baseColorTexture")
                            .and_then(|b| b.get("index"))
                            .and_then(|i| i.as_u64())
                        {
                            if let Some(src_idx) = gltf_textures
                                .get(gt_idx as usize)
                                .and_then(|t| t.get("source"))
                                .and_then(|s| s.as_u64())
                            {
                                tex_idx = decoded_images
                                    .get(src_idx as usize)
                                    .and_then(|opt| *opt);
                                if tex_idx.is_some() {
                                    has_mat = true;
                                }
                            }
                        }
                    }
                    if !has_mat {
                        if let Some(mname) = mat_v.get("name").and_then(|s| s.as_str()) {
                            color = material_name_color_hint(mname);
                            has_mat = true;
                        }
                    }
                }
            }
            if !has_mat {
                color = [0.74, 0.74, 0.74];
            }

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

            let use_tex = if uvs.len() == verts.len() { tex_idx } else { None };
            for tri_idx in indices.chunks_exact(3) {
                let (i0, i1, i2) = (tri_idx[0], tri_idx[1], tri_idx[2]);
                if i0 < verts.len() && i1 < verts.len() && i2 < verts.len() {
                    tris.push(ColoredTriangle {
                        v0: verts[i0],
                        v1: verts[i1],
                        v2: verts[i2],
                        uv0: uvs.get(i0).copied().unwrap_or(Vec2::ZERO),
                        uv1: uvs.get(i1).copied().unwrap_or(Vec2::ZERO),
                        uv2: uvs.get(i2).copied().unwrap_or(Vec2::ZERO),
                        color,
                        texture_idx: use_tex,
                        flip_v: false,
                    });
                }
            }
        }
    }

    if tris.is_empty() {
        return Err("glTF/GLB model contained no readable triangles".into());
    }
    Ok(ParsedModel { tris, textures })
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
    if bytes.len() >= 84 {
        let mut cur = Cursor::new(&bytes[80..]);
        let count = cur.read_u32::<LittleEndian>().unwrap_or(0) as usize;
        if 84 + count * 50 == bytes.len() && count > 0 {
            for _ in 0..count {
                let _ = cur.read_f32::<LittleEndian>();
                let _ = cur.read_f32::<LittleEndian>();
                let _ = cur.read_f32::<LittleEndian>();
                let mut vs = [Vec3::ZERO; 3];
                for v in &mut vs {
                    let x = cur.read_f32::<LittleEndian>().unwrap_or(0.0);
                    let y = cur.read_f32::<LittleEndian>().unwrap_or(0.0);
                    let z = cur.read_f32::<LittleEndian>().unwrap_or(0.0);
                    *v = Vec3::new(x, z, y);
                }
                let _attr = cur.read_u16::<LittleEndian>();
                tris.push(ColoredTriangle {
                    v0: vs[0],
                    v1: vs[1],
                    v2: vs[2],
                    uv0: Vec2::ZERO,
                    uv1: Vec2::ZERO,
                    uv2: Vec2::ZERO,
                    color: [0.76, 0.76, 0.78],
                    texture_idx: None,
                    flip_v: false,
                });
            }
            return Ok(tris);
        }
    }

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
                        uv0: Vec2::ZERO,
                        uv1: Vec2::ZERO,
                        uv2: Vec2::ZERO,
                        color: [0.76, 0.76, 0.78],
                        texture_idx: None,
                        flip_v: false,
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
