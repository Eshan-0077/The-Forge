use crate::world::blocks::block_color;
use crate::world::terrain::TerrainWorld;
use eframe::glow::{self, HasContext};
use glam::{Mat4, Vec3};

/// Per-frame parameters sent to the OpenGL 3.3 terrain renderer.
#[derive(Debug, Clone)]
pub struct RenderFrameParams {
    pub view_proj: Mat4,
    pub camera_pos: Vec3,
    pub sun_dir: Vec3,
    pub sea_level: f32,
    pub world_width: f32,
    pub world_depth: f32,
    pub show_water: bool,
    pub show_wireframe: bool,
    pub show_chunk_grid: bool,
    pub brush_hit: Option<Vec3>,
    pub brush_radius: f32,
    pub brush_color: [f32; 3],
    pub time_sec: f32,
}

const TERRAIN_VERT_SHADER: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec3 a_color;

uniform mat4 u_view_proj;

out vec3 v_world_pos;
out vec3 v_normal;
out vec3 v_color;

void main() {
    v_world_pos = a_pos;
    v_normal = a_normal;
    v_color = a_color;
    gl_Position = u_view_proj * vec4(a_pos, 1.0);
}
"#;

const TERRAIN_FRAG_SHADER: &str = r#"#version 330 core
in vec3 v_world_pos;
in vec3 v_normal;
in vec3 v_color;

uniform vec3 u_sun_dir;
uniform vec3 u_cam_pos;
uniform int u_show_grid;
uniform int u_has_brush;
uniform vec3 u_brush_pos;
uniform float u_brush_radius;
uniform vec3 u_brush_color;

out vec4 f_color;

void main() {
    vec3 n = normalize(v_normal);
    vec3 l = normalize(u_sun_dir);
    float ndl = max(dot(n, l), 0.0);

    // Hemisphere ambient lighting (warm sky + cool ground bounce)
    float hemi = n.y * 0.5 + 0.5;
    vec3 ambient = mix(vec3(0.22, 0.25, 0.30), vec3(0.46, 0.52, 0.62), hemi);
    vec3 sun_light = vec3(1.05, 0.98, 0.88) * ndl;

    // Subtle cavity/slope micro-contrast
    vec3 lit = v_color * (ambient * 0.72 + sun_light * 0.88);

    // Optional Minecraft chunk (16x16) and block grid overlay
    if (u_show_grid == 1) {
        vec2 chunk_uv = abs(fract(v_world_pos.xz / 16.0 - 0.5) - 0.5) / fwidth(v_world_pos.xz / 16.0);
        float chunk_line = 1.0 - min(min(chunk_uv.x, chunk_uv.y), 1.0);
        lit = mix(lit, vec3(0.95, 0.85, 0.35), chunk_line * 0.42);
    }

    // Crisp 3D projected brush ring decal on terrain surface
    if (u_has_brush == 1) {
        float dist = length(v_world_pos.xz - u_brush_pos.xz);
        float ring_thick = max(0.8, u_brush_radius * 0.045);
        float ring = 1.0 - smoothstep(0.0, ring_thick, abs(dist - u_brush_radius));
        float center_dot = 1.0 - smoothstep(0.0, 1.1, dist);
        float fill = (1.0 - smoothstep(0.0, u_brush_radius, dist)) * 0.14;
        lit = mix(lit, u_brush_color, clamp(ring * 0.92 + center_dot * 0.85 + fill, 0.0, 0.95));
    }

    // Atmospheric distance fog
    float cam_dist = length(u_cam_pos - v_world_pos);
    float fog = clamp((cam_dist - 420.0) / 1450.0, 0.0, 0.72);
    vec3 sky_fog = vec3(0.55, 0.68, 0.82);
    vec3 final_col = mix(lit, sky_fog, fog);

    f_color = vec4(final_col, 1.0);
}
"#;

const WATER_VERT_SHADER: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
uniform mat4 u_view_proj;
out vec3 v_world_pos;
void main() {
    v_world_pos = a_pos;
    gl_Position = u_view_proj * vec4(a_pos, 1.0);
}
"#;

const WATER_FRAG_SHADER: &str = r#"#version 330 core
in vec3 v_world_pos;
uniform vec3 u_cam_pos;
uniform vec3 u_sun_dir;
uniform float u_time;
out vec4 f_color;

void main() {
    vec3 view_dir = normalize(u_cam_pos - v_world_pos);
    float wave = sin(v_world_pos.x * 0.25 + u_time * 1.4) * cos(v_world_pos.z * 0.25 - u_time * 1.1) * 0.04;
    vec3 n = normalize(vec3(wave, 1.0, wave));
    float fresnel = pow(1.0 - max(dot(view_dir, n), 0.0), 3.0);
    vec3 half_v = normalize(normalize(u_sun_dir) + view_dir);
    float spec = pow(max(dot(n, half_v), 0.0), 48.0) * 0.45;

    vec3 deep = vec3(0.08, 0.30, 0.56);
    vec3 shallow = vec3(0.18, 0.52, 0.78);
    vec3 col = mix(deep, shallow, fresnel * 0.75) + vec3(spec);

    float cam_dist = length(u_cam_pos - v_world_pos);
    float fog = clamp((cam_dist - 420.0) / 1450.0, 0.0, 0.72);
    col = mix(col, vec3(0.55, 0.68, 0.82), fog);

    f_color = vec4(col, 0.66 + fresnel * 0.22);
}
"#;

/// Hardware-accelerated OpenGL 3.3 Terrain, Water, and 3D Placed-Object renderer.
pub struct TerrainGlRenderer {
    terrain_program: glow::Program,
    terrain_vao: glow::VertexArray,
    terrain_vbo: glow::Buffer,
    terrain_ebo: glow::Buffer,
    terrain_index_count: i32,
    uploaded_mesh_rev: u64,
    uploaded_dims: (usize, usize),

    water_program: glow::Program,
    water_vao: glow::VertexArray,
    water_vbo: glow::Buffer,

    obj_vao: glow::VertexArray,
    obj_vbo: glow::Buffer,
    obj_vertex_count: i32,
    uploaded_obj_rev: u64,
}

impl TerrainGlRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let terrain_program = compile_program(gl, TERRAIN_VERT_SHADER, TERRAIN_FRAG_SHADER)?;
            let water_program = compile_program(gl, WATER_VERT_SHADER, WATER_FRAG_SHADER)?;

            let terrain_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let terrain_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let terrain_ebo = gl.create_buffer().map_err(|e| e.to_string())?;

            gl.bind_vertex_array(Some(terrain_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(terrain_vbo));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(terrain_ebo));
            let stride = 9 * std::mem::size_of::<f32>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 3, glow::FLOAT, false, stride, 24);
            gl.bind_vertex_array(None);

            // Water quad
            let water_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let water_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(water_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(water_vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);
            gl.bind_vertex_array(None);

            // Placed 3D Voxel Objects buffer (reuses terrain_program layout!)
            let obj_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let obj_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(obj_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(obj_vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 3, glow::FLOAT, false, stride, 24);
            gl.bind_vertex_array(None);

            Ok(Self {
                terrain_program,
                terrain_vao,
                terrain_vbo,
                terrain_ebo,
                terrain_index_count: 0,
                uploaded_mesh_rev: 0,
                uploaded_dims: (0, 0),
                water_program,
                water_vao,
                water_vbo,
                obj_vao,
                obj_vbo,
                obj_vertex_count: 0,
                uploaded_obj_rev: 0,
            })
        }
    }

    /// Upload updated terrain mesh and placed 3D object geometry if revisions changed.
    pub fn sync_world(&mut self, gl: &glow::Context, world: &TerrainWorld) {
        if self.uploaded_mesh_rev != world.mesh_revision
            || self.uploaded_dims != (world.width, world.depth)
        {
            self.upload_terrain(gl, world);
            self.uploaded_mesh_rev = world.mesh_revision;
            self.uploaded_dims = (world.width, world.depth);
        }

        if self.uploaded_obj_rev != world.objects_revision {
            self.upload_objects(gl, world);
            self.uploaded_obj_rev = world.objects_revision;
        }
    }

    fn upload_terrain(&mut self, gl: &glow::Context, world: &TerrainWorld) {
        // Choose smart stride for huge maps (>512) to guarantee instant 60 FPS even on integrated GPUs
        let step = if world.width > 512 || world.depth > 512 { 2 } else { 1 };
        let gw = (world.width + step - 1) / step;
        let gd = (world.depth + step - 1) / step;

        let mut verts: Vec<f32> = Vec::with_capacity(gw * gd * 9);
        for gz in 0..gd {
            let z = (gz * step).min(world.depth - 1);
            for gx in 0..gw {
                let x = (gx * step).min(world.width - 1);
                let idx = z * world.width + x;
                let h = world.heights[idx];
                let n = world.normals[idx];
                let c = world.preview_colors[idx];
                verts.extend_from_slice(&[
                    x as f32, h, z as f32, n[0], n[1], n[2], c[0], c[1], c[2],
                ]);
            }
        }

        let rebuild_indices = self.uploaded_dims != (world.width, world.depth);
        let mut indices: Vec<u32> = Vec::new();
        if rebuild_indices {
            indices.reserve((gw - 1) * (gd - 1) * 6);
            for gz in 0..(gd - 1) {
                for gx in 0..(gw - 1) {
                    let i0 = (gz * gw + gx) as u32;
                    let i1 = i0 + 1;
                    let i2 = ((gz + 1) * gw + gx) as u32;
                    let i3 = i2 + 1;
                    indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
                }
            }
            self.terrain_index_count = indices.len() as i32;
        }

        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.terrain_vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                f32_slice_as_u8(&verts),
                glow::DYNAMIC_DRAW,
            );
            if rebuild_indices {
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.terrain_ebo));
                gl.buffer_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    u32_slice_as_u8(&indices),
                    glow::STATIC_DRAW,
                );
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, None);
        }
    }

    /// Build batched 3D shaded voxel geometry for placed trees, rocks, ruins, and imported schematics!
    fn upload_objects(&mut self, gl: &glow::Context, world: &TerrainWorld) {
        let mut verts: Vec<f32> = Vec::new();

        // Cap total rendered preview cubes so huge forests stay blazing fast
        let max_voxels = 140_000usize;
        let mut emitted = 0usize;

        for inst in &world.placed_objects {
            if emitted >= max_voxels {
                break;
            }
            if let Some(obj) = world.objects.get(&inst.object_id) {
                let base_y = world.sample_height_bilinear(inst.x, inst.z) + inst.y_offset as f32;
                // Subsample very dense schematics slightly for smooth real-time preview while preserving silhouette
                let stride = if obj.voxels.len() > 2500 {
                    3
                } else if obj.voxels.len() > 900 {
                    2
                } else {
                    1
                };
                let cube_size = if stride > 1 { 1.35 } else { 1.0 };

                for (vi, cell) in obj.voxels.iter().enumerate() {
                    if vi % stride != 0 {
                        continue;
                    }
                    let (rx, rz) = inst.rotate_xz(cell.x, cell.z);
                    let px = inst.x + rx as f32;
                    let py = base_y + cell.y as f32;
                    let pz = inst.z + rz as f32;
                    let col = block_color(&cell.block_id);
                    push_voxel_cube(&mut verts, px, py, pz, cube_size, col);
                    emitted += 1;
                    if emitted >= max_voxels {
                        break;
                    }
                }
            }
        }

        self.obj_vertex_count = (verts.len() / 9) as i32;
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.obj_vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                f32_slice_as_u8(&verts),
                glow::DYNAMIC_DRAW,
            );
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    pub fn paint(&self, gl: &glow::Context, params: &RenderFrameParams) {
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.clear_color(0.11, 0.14, 0.19, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

            // 1. Draw 3D Terrain Mesh
            gl.use_program(Some(self.terrain_program));
            let vp = params.view_proj.to_cols_array();
            set_uniform_mat4(gl, self.terrain_program, "u_view_proj", &vp);
            set_uniform_vec3(gl, self.terrain_program, "u_sun_dir", params.sun_dir);
            set_uniform_vec3(gl, self.terrain_program, "u_cam_pos", params.camera_pos);
            set_uniform_i32(
                gl,
                self.terrain_program,
                "u_show_grid",
                if params.show_chunk_grid { 1 } else { 0 },
            );
            if let Some(hit) = params.brush_hit {
                set_uniform_i32(gl, self.terrain_program, "u_has_brush", 1);
                set_uniform_vec3(gl, self.terrain_program, "u_brush_pos", hit);
                set_uniform_f32(gl, self.terrain_program, "u_brush_radius", params.brush_radius);
                set_uniform_vec3(
                    gl,
                    self.terrain_program,
                    "u_brush_color",
                    Vec3::from_array(params.brush_color),
                );
            } else {
                set_uniform_i32(gl, self.terrain_program, "u_has_brush", 0);
            }

            if params.show_wireframe {
                gl.polygon_mode(glow::FRONT_AND_BACK, glow::LINE);
            }
            gl.bind_vertex_array(Some(self.terrain_vao));
            gl.draw_elements(glow::TRIANGLES, self.terrain_index_count, glow::UNSIGNED_INT, 0);
            if params.show_wireframe {
                gl.polygon_mode(glow::FRONT_AND_BACK, glow::FILL);
            }

            // 2. Draw Placed 3D Voxel Objects (trees, boulders, ruins, schematics)
            if self.obj_vertex_count > 0 {
                set_uniform_i32(gl, self.terrain_program, "u_show_grid", 0);
                set_uniform_i32(gl, self.terrain_program, "u_has_brush", 0);
                gl.bind_vertex_array(Some(self.obj_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, self.obj_vertex_count);
            }

            // 3. Draw Translucent Shimmering Water Plane
            if params.show_water {
                let y = params.sea_level;
                let w = params.world_width;
                let d = params.world_depth;
                let water_verts: [f32; 18] = [
                    0.0, y, 0.0,
                    0.0, y, d,
                    w, y, 0.0,
                    w, y, 0.0,
                    0.0, y, d,
                    w, y, d,
                ];
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.use_program(Some(self.water_program));
                set_uniform_mat4(gl, self.water_program, "u_view_proj", &vp);
                set_uniform_vec3(gl, self.water_program, "u_cam_pos", params.camera_pos);
                set_uniform_vec3(gl, self.water_program, "u_sun_dir", params.sun_dir);
                set_uniform_f32(gl, self.water_program, "u_time", params.time_sec);
                gl.bind_vertex_array(Some(self.water_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.water_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    f32_slice_as_u8(&water_verts),
                    glow::STREAM_DRAW,
                );
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                gl.disable(glow::BLEND);
            }

            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.terrain_program);
            gl.delete_program(self.water_program);
            gl.delete_vertex_array(self.terrain_vao);
            gl.delete_buffer(self.terrain_vbo);
            gl.delete_buffer(self.terrain_ebo);
            gl.delete_vertex_array(self.water_vao);
            gl.delete_buffer(self.water_vbo);
            gl.delete_vertex_array(self.obj_vao);
            gl.delete_buffer(self.obj_vbo);
        }
    }
}

/// Push a 6-face shaded voxel cube (36 vertices) into the batched object vertex buffer.
fn push_voxel_cube(out: &mut Vec<f32>, x: f32, y: f32, z: f32, s: f32, c: [f32; 3]) {
    let h = s * 0.5;
    let x0 = x - h;
    let x1 = x + h;
    let y0 = y;
    let y1 = y + s;
    let z0 = z - h;
    let z1 = z + h;

    let mut quad = |p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], n: [f32; 3]| {
        for p in [p0, p1, p2, p0, p2, p3] {
            out.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], c[0], c[1], c[2]]);
        }
    };

    // Top (+Y)
    quad([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], [0.0, 1.0, 0.0]);
    // Front (+Z)
    quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0.0, 0.0, 1.0]);
    // Back (-Z)
    quad([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [0.0, 0.0, -1.0]);
    // Right (+X)
    quad([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [1.0, 0.0, 0.0]);
    // Left (-X)
    quad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [-1.0, 0.0, 0.0]);
}

unsafe fn compile_program(
    gl: &glow::Context,
    vert_src: &str,
    frag_src: &str,
) -> Result<glow::Program, String> {
    let program = gl.create_program().map_err(|e| e.to_string())?;
    let vs = compile_shader(gl, glow::VERTEX_SHADER, vert_src)?;
    let fs = compile_shader(gl, glow::FRAGMENT_SHADER, frag_src)?;
    gl.attach_shader(program, vs);
    gl.attach_shader(program, fs);
    gl.link_program(program);
    let ok = gl.get_program_link_status(program);
    let log = gl.get_program_info_log(program);
    gl.detach_shader(program, vs);
    gl.detach_shader(program, fs);
    gl.delete_shader(vs);
    gl.delete_shader(fs);
    if !ok {
        gl.delete_program(program);
        return Err(format!("GL link error: {log}"));
    }
    Ok(program)
}

unsafe fn compile_shader(
    gl: &glow::Context,
    kind: u32,
    src: &str,
) -> Result<glow::Shader, String> {
    let shader = gl.create_shader(kind).map_err(|e| e.to_string())?;
    gl.shader_source(shader, src);
    gl.compile_shader(shader);
    if !gl.get_shader_compile_status(shader) {
        let log = gl.get_shader_info_log(shader);
        gl.delete_shader(shader);
        return Err(format!("GL shader compile error: {log}"));
    }
    Ok(shader)
}

unsafe fn set_uniform_mat4(gl: &glow::Context, prog: glow::Program, name: &str, val: &[f32; 16]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_matrix_4_f32_slice(Some(&loc), false, val);
    }
}

unsafe fn set_uniform_vec3(gl: &glow::Context, prog: glow::Program, name: &str, v: Vec3) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_3_f32(Some(&loc), v.x, v.y, v.z);
    }
}

unsafe fn set_uniform_f32(gl: &glow::Context, prog: glow::Program, name: &str, v: f32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_1_f32(Some(&loc), v);
    }
}

unsafe fn set_uniform_i32(gl: &glow::Context, prog: glow::Program, name: &str, v: i32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_1_i32(Some(&loc), v);
    }
}

fn f32_slice_as_u8(slice: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(slice.as_ptr() as *const u8, slice.len() * 4) }
}

fn u32_slice_as_u8(slice: &[u32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(slice.as_ptr() as *const u8, slice.len() * 4) }
}
