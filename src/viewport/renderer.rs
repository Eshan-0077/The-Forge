use crate::viewport::textures::{MinecraftTextureAtlas, ATLAS_PX};
use crate::viewport::voxel_mesher::{build_chunk_mesh, build_objects_mesh, VOXEL_VERTEX_FLOATS};
use crate::world::biomes::BiomePrecipitation;
use crate::world::terrain::TerrainWorld;
use eframe::glow::{self, HasContext};
use glam::{Mat4, Vec3};
use std::collections::HashMap;

/// Per-frame parameters sent to the OpenGL 3.3 cubic Minecraft voxel renderer.
#[derive(Debug, Clone)]
pub struct RenderFrameParams {
    pub view_proj: Mat4,
    pub camera_pos: Vec3,
    pub sun_dir: Vec3,
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    pub precipitation: BiomePrecipitation,
    pub show_water: bool,
    pub show_wireframe: bool,
    pub show_chunk_grid: bool,
    pub brush_hit: Option<Vec3>,
    pub brush_radius: f32,
    pub brush_color: [f32; 3],
    pub time_sec: f32,
    /// Dynamic 3D overlay line segments `(p0, p1, rgb)` for selection box, transform gizmo, Edit Mode cursor, path preview!
    pub overlay_lines: Vec<([f32; 3], [f32; 3], [f32; 3])>,
    /// Live translucent 3D ghost preview voxels `([wx, wy, wz], rgb)` before committing splines/layers!
    pub ghost_voxels: Vec<([i32; 3], [f32; 3])>,
}

const VOXEL_VERT_SHADER: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_uv;
layout(location = 3) in vec3 a_tint;
layout(location = 4) in float a_ao;

uniform mat4 u_view_proj;

out vec3 v_world_pos;
out vec3 v_normal;
out vec2 v_uv;
out vec3 v_tint;
out float v_ao;

void main() {
    v_world_pos = a_pos;
    v_normal = a_normal;
    v_uv = a_uv;
    v_tint = a_tint;
    v_ao = a_ao;
    gl_Position = u_view_proj * vec4(a_pos, 1.0);
}
"#;

const VOXEL_FRAG_SHADER: &str = r#"#version 330 core
in vec3 v_world_pos;
in vec3 v_normal;
in vec2 v_uv;
in vec3 v_tint;
in float v_ao;

uniform sampler2D u_atlas;
uniform vec3 u_sun_dir;
uniform vec3 u_cam_pos;
uniform vec3 u_fog_color;
uniform float u_fog_density;
uniform float u_alpha_mult;
uniform int u_show_grid;
uniform int u_has_brush;
uniform vec3 u_brush_pos;
uniform float u_brush_radius;
uniform vec3 u_brush_color;

out vec4 f_color;

void main() {
    vec4 tex = texture(u_atlas, v_uv);
    if (tex.a < 0.08) discard;

    vec3 n = normalize(v_normal);
    vec3 l = normalize(u_sun_dir);

    // Classic Minecraft directional face shading (top brightest, X/Z sides subtly differentiated, bottom shadowed)
    float face_shade = 1.0;
    if (n.y < -0.5) face_shade = 0.55;
    else if (abs(n.x) > 0.5) face_shade = 0.78;
    else if (abs(n.z) > 0.5) face_shade = 0.88;

    float sun_boost = max(dot(n, l), 0.0) * 0.28;
    float light = clamp((face_shade * 0.84 + sun_boost) * v_ao, 0.25, 1.18);

    vec3 lit = tex.rgb * v_tint * light;

    // Optional 16x16 Minecraft chunk border lines
    if (u_show_grid == 1) {
        vec2 chunk_uv = abs(fract(v_world_pos.xz / 16.0 - 0.5) - 0.5) / max(fwidth(v_world_pos.xz / 16.0), vec2(0.0005));
        float chunk_line = 1.0 - min(min(chunk_uv.x, chunk_uv.y), 1.0);
        lit = mix(lit, vec3(1.0, 0.88, 0.25), chunk_line * 0.55);
    }

    // Crisp projected 3D brush ring decal on the voxel blocks
    if (u_has_brush == 1) {
        float dist = length(v_world_pos.xz - u_brush_pos.xz);
        float ring_thick = max(0.6, u_brush_radius * 0.045);
        float ring = 1.0 - smoothstep(0.0, ring_thick, abs(dist - u_brush_radius));
        float fill = (1.0 - smoothstep(0.0, u_brush_radius, dist)) * 0.12;
        lit = mix(lit, u_brush_color, clamp(ring * 0.88 + fill, 0.0, 0.92));
    }

    // Authentic biome atmospheric distance fog
    float cam_dist = length(u_cam_pos - v_world_pos);
    float fog = clamp(((cam_dist - 120.0) / 520.0) * u_fog_density, 0.0, 0.85);
    vec3 final_col = mix(lit, u_fog_color, fog);

    f_color = vec4(final_col, tex.a * u_alpha_mult);
}
"#;

const LINE_VERT_SHADER: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_color;
uniform mat4 u_view_proj;
out vec3 v_color;
void main() {
    v_color = a_color;
    gl_Position = u_view_proj * vec4(a_pos, 1.0);
}
"#;

const LINE_FRAG_SHADER: &str = r#"#version 330 core
in vec3 v_color;
out vec4 f_color;
void main() {
    f_color = vec4(v_color, 1.0);
}
"#;

const GHOST_VERT_SHADER: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_color;
layout(location = 2) in float a_shade;
uniform mat4 u_view_proj;
out vec3 v_color;
out float v_shade;
void main() {
    v_color = a_color;
    v_shade = a_shade;
    gl_Position = u_view_proj * vec4(a_pos, 1.0);
}
"#;

const GHOST_FRAG_SHADER: &str = r#"#version 330 core
in vec3 v_color;
in float v_shade;
out vec4 f_color;
void main() {
    f_color = vec4(v_color * v_shade, 0.44);
}
"#;

struct ChunkGlBuffer {
    opaque_vao: glow::VertexArray,
    opaque_vbo: glow::Buffer,
    opaque_verts: i32,
    water_vao: glow::VertexArray,
    water_vbo: glow::Buffer,
    water_verts: i32,
}

/// Hardware-accelerated OpenGL 3.3 Chunked Cubic Minecraft Voxel Renderer + Gizmos + Weather!
pub struct TerrainGlRenderer {
    voxel_program: glow::Program,
    line_program: glow::Program,
    ghost_program: glow::Program,
    atlas_tex: glow::Texture,
    uploaded_atlas_rev: u64,

    chunks: HashMap<(usize, usize), ChunkGlBuffer>,
    uploaded_dims: (usize, usize),

    obj_vao: glow::VertexArray,
    obj_vbo: glow::Buffer,
    obj_verts: i32,
    uploaded_obj_rev: u64,

    line_vao: glow::VertexArray,
    line_vbo: glow::Buffer,

    ghost_vao: glow::VertexArray,
    ghost_vbo: glow::Buffer,
}

impl TerrainGlRenderer {
    pub fn new(gl: &glow::Context, atlas: &MinecraftTextureAtlas) -> Result<Self, String> {
        unsafe {
            let voxel_program = compile_program(gl, VOXEL_VERT_SHADER, VOXEL_FRAG_SHADER)?;
            let line_program = compile_program(gl, LINE_VERT_SHADER, LINE_FRAG_SHADER)?;
            let ghost_program = compile_program(gl, GHOST_VERT_SHADER, GHOST_FRAG_SHADER)?;

            // Upload nearest-neighbor crisp 16x16 Minecraft texture atlas
            let atlas_tex = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(atlas_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                ATLAS_PX as i32,
                ATLAS_PX as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                Some(&atlas.rgba),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            let (obj_vao, obj_vbo) = create_voxel_vao(gl)?;

            let line_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let line_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(line_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(line_vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 24, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 24, 12);
            gl.bind_vertex_array(None);

            let ghost_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let ghost_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(ghost_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(ghost_vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 28, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 28, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 1, glow::FLOAT, false, 28, 24);
            gl.bind_vertex_array(None);

            Ok(Self {
                voxel_program,
                line_program,
                ghost_program,
                atlas_tex,
                uploaded_atlas_rev: atlas.revision,
                chunks: HashMap::new(),
                uploaded_dims: (0, 0),
                obj_vao,
                obj_vbo,
                obj_verts: 0,
                uploaded_obj_rev: 0,
                line_vao,
                line_vbo,
                ghost_vao,
                ghost_vbo,
            })
        }
    }

    /// Incrementally sync modified chunks, 3D scene objects, and texture atlas updates to the GPU!
    pub fn sync_world(
        &mut self,
        gl: &glow::Context,
        world: &mut TerrainWorld,
        atlas: &MinecraftTextureAtlas,
    ) {
        // 1. Hot-reload texture atlas if user loaded a real Minecraft .jar or resource pack
        if self.uploaded_atlas_rev != atlas.revision {
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.atlas_tex));
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    ATLAS_PX as i32,
                    ATLAS_PX as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(&atlas.rgba),
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.uploaded_atlas_rev = atlas.revision;
        }

        // 2. If world size changed, drop stale chunk VBOs and rebuild all
        if self.uploaded_dims != (world.width, world.depth) {
            self.clear_chunk_buffers(gl);
            self.uploaded_dims = (world.width, world.depth);
            world.all_chunks_dirty = true;
        }

        // 3. Incrementally remesh only dirty 16x16 chunks!
        let chunks_x = (world.width + 15) / 16;
        let chunks_z = (world.depth + 15) / 16;

        let to_rebuild: Vec<(usize, usize)> = if world.all_chunks_dirty {
            world.all_chunks_dirty = false;
            world.dirty_chunks.clear();
            let mut all = Vec::with_capacity(chunks_x * chunks_z);
            for cz in 0..chunks_z {
                for cx in 0..chunks_x {
                    all.push((cx, cz));
                }
            }
            all
        } else {
            world.dirty_chunks.drain().collect()
        };

        for (cx, cz) in to_rebuild {
            if cx >= chunks_x || cz >= chunks_z {
                continue;
            }
            let mesh = build_chunk_mesh(world, atlas, cx, cz);
            let entry = self.chunks.entry((cx, cz)).or_insert_with(|| unsafe {
                let (opaque_vao, opaque_vbo) = create_voxel_vao(gl).expect("create opaque vao");
                let (water_vao, water_vbo) = create_voxel_vao(gl).expect("create water vao");
                ChunkGlBuffer {
                    opaque_vao,
                    opaque_vbo,
                    opaque_verts: 0,
                    water_vao,
                    water_vbo,
                    water_verts: 0,
                }
            });

            entry.opaque_verts = (mesh.opaque.len() / VOXEL_VERTEX_FLOATS) as i32;
            entry.water_verts = (mesh.water.len() / VOXEL_VERTEX_FLOATS) as i32;

            unsafe {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(entry.opaque_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    f32_slice_as_u8(&mesh.opaque),
                    glow::DYNAMIC_DRAW,
                );
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(entry.water_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    f32_slice_as_u8(&mesh.water),
                    glow::DYNAMIC_DRAW,
                );
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }
        }

        // 4. Sync textured 3D Scene Objects & scattered props
        if self.uploaded_obj_rev != world.objects_revision {
            let obj_mesh = build_objects_mesh(world, atlas);
            self.obj_verts = (obj_mesh.len() / VOXEL_VERTEX_FLOATS) as i32;
            unsafe {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.obj_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    f32_slice_as_u8(&obj_mesh),
                    glow::DYNAMIC_DRAW,
                );
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }
            self.uploaded_obj_rev = world.objects_revision;
        }
    }

    pub fn paint(&self, gl: &glow::Context, params: &RenderFrameParams) {
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.enable(glow::CULL_FACE);
            gl.cull_face(glow::BACK);

            // Dynamic Minecraft sky color matching active biome!
            gl.clear_color(
                params.sky_color[0],
                params.sky_color[1],
                params.sky_color[2],
                1.0,
            );
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

            let vp = params.view_proj.to_cols_array();

            // 1. Opaque Cubic Minecraft Terrain Chunks
            gl.use_program(Some(self.voxel_program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.atlas_tex));
            set_uniform_i32(gl, self.voxel_program, "u_atlas", 0);
            set_uniform_mat4(gl, self.voxel_program, "u_view_proj", &vp);
            set_uniform_vec3(gl, self.voxel_program, "u_sun_dir", params.sun_dir);
            set_uniform_vec3(gl, self.voxel_program, "u_cam_pos", params.camera_pos);
            set_uniform_vec3(
                gl,
                self.voxel_program,
                "u_fog_color",
                Vec3::from_array(params.fog_color),
            );
            set_uniform_f32(gl, self.voxel_program, "u_fog_density", params.fog_density);
            set_uniform_f32(gl, self.voxel_program, "u_alpha_mult", 1.0);
            set_uniform_i32(
                gl,
                self.voxel_program,
                "u_show_grid",
                if params.show_chunk_grid { 1 } else { 0 },
            );

            if let Some(hit) = params.brush_hit {
                set_uniform_i32(gl, self.voxel_program, "u_has_brush", 1);
                set_uniform_vec3(gl, self.voxel_program, "u_brush_pos", hit);
                set_uniform_f32(gl, self.voxel_program, "u_brush_radius", params.brush_radius);
                set_uniform_vec3(
                    gl,
                    self.voxel_program,
                    "u_brush_color",
                    Vec3::from_array(params.brush_color),
                );
            } else {
                set_uniform_i32(gl, self.voxel_program, "u_has_brush", 0);
            }

            if params.show_wireframe {
                gl.polygon_mode(glow::FRONT_AND_BACK, glow::LINE);
            }

            for chunk in self.chunks.values() {
                if chunk.opaque_verts > 0 {
                    gl.bind_vertex_array(Some(chunk.opaque_vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, chunk.opaque_verts);
                }
            }

            // 2. Textured 3D Scene Objects & Scattered Props (Trees, Castles, Imported .obj/.glb/.schem!)
            if self.obj_verts > 0 {
                set_uniform_i32(gl, self.voxel_program, "u_show_grid", 0);
                set_uniform_i32(gl, self.voxel_program, "u_has_brush", 0);
                gl.bind_vertex_array(Some(self.obj_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, self.obj_verts);
            }

            if params.show_wireframe {
                gl.polygon_mode(glow::FRONT_AND_BACK, glow::FILL);
            }

            // 3. Translucent Blocky Minecraft Water Pass
            if params.show_water {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.depth_mask(false);
                set_uniform_f32(gl, self.voxel_program, "u_alpha_mult", 0.78);
                set_uniform_i32(gl, self.voxel_program, "u_show_grid", 0);
                for chunk in self.chunks.values() {
                    if chunk.water_verts > 0 {
                        gl.bind_vertex_array(Some(chunk.water_vao));
                        gl.draw_arrays(glow::TRIANGLES, 0, chunk.water_verts);
                    }
                }
                gl.depth_mask(true);
                gl.disable(glow::BLEND);
            }

            // 3b. Translucent 3D Ghost Preview Voxels (live non-destructive preview for Rivers, Paths, Bridges, Terraces & Massing!)
            if !params.ghost_voxels.is_empty() {
                let count = params.ghost_voxels.len().min(12_000);
                let mut ghost_verts: Vec<f32> = Vec::with_capacity(count * 36 * 7);
                for &(pos, col) in params.ghost_voxels.iter().take(count) {
                    append_ghost_cube(&mut ghost_verts, pos, col);
                }
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.depth_mask(false);
                gl.enable(glow::CULL_FACE);
                gl.use_program(Some(self.ghost_program));
                set_uniform_mat4(gl, self.ghost_program, "u_view_proj", &vp);
                gl.bind_vertex_array(Some(self.ghost_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.ghost_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    f32_slice_as_u8(&ghost_verts),
                    glow::STREAM_DRAW,
                );
                gl.draw_arrays(glow::TRIANGLES, 0, (ghost_verts.len() / 7) as i32);
                gl.depth_mask(true);
                gl.disable(glow::BLEND);
            }

            // 4. Overlay 3D Lines: Blender Selection Box, RGB Transform Gizmos, Edit Mode Voxel Cursor, Path Preview & Weather!
            let mut line_verts: Vec<f32> = Vec::with_capacity(params.overlay_lines.len() * 12 + 3000);
            for &(p0, p1, col) in &params.overlay_lines {
                line_verts.extend_from_slice(&[
                    p0[0], p0[1], p0[2], col[0], col[1], col[2], p1[0], p1[1], p1[2], col[0],
                    col[1], col[2],
                ]);
            }

            // Weather precipitation streaks/flakes in 3D around the camera
            append_weather_lines(
                &mut line_verts,
                params.camera_pos,
                params.precipitation,
                params.time_sec,
            );

            if !line_verts.is_empty() {
                gl.disable(glow::CULL_FACE);
                gl.use_program(Some(self.line_program));
                set_uniform_mat4(gl, self.line_program, "u_view_proj", &vp);
                gl.bind_vertex_array(Some(self.line_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.line_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    f32_slice_as_u8(&line_verts),
                    glow::STREAM_DRAW,
                );
                gl.draw_arrays(glow::LINES, 0, (line_verts.len() / 6) as i32);
            }

            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    fn clear_chunk_buffers(&mut self, gl: &glow::Context) {
        unsafe {
            for (_, c) in self.chunks.drain() {
                gl.delete_vertex_array(c.opaque_vao);
                gl.delete_buffer(c.opaque_vbo);
                gl.delete_vertex_array(c.water_vao);
                gl.delete_buffer(c.water_vbo);
            }
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        self.clear_chunk_buffers(gl);
        unsafe {
            gl.delete_program(self.voxel_program);
            gl.delete_program(self.line_program);
            gl.delete_program(self.ghost_program);
            gl.delete_texture(self.atlas_tex);
            gl.delete_vertex_array(self.obj_vao);
            gl.delete_buffer(self.obj_vbo);
            gl.delete_vertex_array(self.line_vao);
            gl.delete_buffer(self.line_vbo);
            gl.delete_vertex_array(self.ghost_vao);
            gl.delete_buffer(self.ghost_vbo);
        }
    }
}

/// Emit a slightly expanded translucent 3D cube (6 faces, CCW outward winding) with directional face shading.
fn append_ghost_cube(out: &mut Vec<f32>, pos: [i32; 3], col: [f32; 3]) {
    let x0 = pos[0] as f32 - 0.015;
    let y0 = pos[1] as f32 - 0.015;
    let z0 = pos[2] as f32 - 0.015;
    let x1 = pos[0] as f32 + 1.015;
    let y1 = pos[1] as f32 + 1.015;
    let z1 = pos[2] as f32 + 1.015;

    let mut push_quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], shade: f32| {
        for p in [a, b, c, a, c, d] {
            out.extend_from_slice(&[p[0], p[1], p[2], col[0], col[1], col[2], shade]);
        }
    };

    // +Y top
    push_quad([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], 1.05);
    // -Y bottom
    push_quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], 0.58);
    // +X east
    push_quad([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], 0.80);
    // -X west
    push_quad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], 0.80);
    // +Z south
    push_quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], 0.90);
    // -Z north
    push_quad([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], 0.90);
}

/// Generate subtle falling Rain streaks, Snowflakes, or Cherry Blossom petals around camera.
fn append_weather_lines(
    out: &mut Vec<f32>,
    cam_pos: Vec3,
    precip: BiomePrecipitation,
    time_sec: f32,
) {
    if precip == BiomePrecipitation::None {
        return;
    }
    let count = 260usize;
    let span = 65.0f32;
    let (speed, streak_len, drift_x, col) = match precip {
        BiomePrecipitation::Rain => (46.0f32, 2.1f32, 0.4f32, [0.55f32, 0.72, 0.96]),
        BiomePrecipitation::Snow => (7.5, 0.45, 2.6, [0.96, 0.98, 1.0]),
        BiomePrecipitation::CherryPetals => (5.2, 0.50, 4.2, [0.98, 0.68, 0.82]),
        BiomePrecipitation::None => return,
    };

    for i in 0..count {
        let fi = i as f32;
        let hx = ((fi * 12.9898).sin() * 43758.5453).fract();
        let hy = ((fi * 78.233).sin() * 19341.231).fract();
        let hz = ((fi * 37.719).sin() * 29183.713).fract();

        let x = cam_pos.x + (hx - 0.5) * span * 2.0 + (time_sec * 0.9 + fi).sin() * drift_x;
        let y_wrap = ((hy * 55.0 - time_sec * speed).rem_euclid(55.0)) - 22.0;
        let y = cam_pos.y + y_wrap;
        let z = cam_pos.z + (hz - 0.5) * span * 2.0;

        out.extend_from_slice(&[
            x,
            y,
            z,
            col[0],
            col[1],
            col[2],
            x + drift_x * 0.08,
            y - streak_len,
            z,
            col[0],
            col[1],
            col[2],
        ]);
    }
}

/// Push a 3D wireframe box into an overlay lines buffer (used for Blender selection outline & Edit Mode voxel highlight).
pub fn push_wireframe_box(
    lines: &mut Vec<([f32; 3], [f32; 3], [f32; 3])>,
    bmin: Vec3,
    bmax: Vec3,
    color: [f32; 3],
) {
    let c = [
        [bmin.x, bmin.y, bmin.z],
        [bmax.x, bmin.y, bmin.z],
        [bmax.x, bmin.y, bmax.z],
        [bmin.x, bmin.y, bmax.z],
        [bmin.x, bmax.y, bmin.z],
        [bmax.x, bmax.y, bmin.z],
        [bmax.x, bmax.y, bmax.z],
        [bmin.x, bmax.y, bmax.z],
    ];
    let edges = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    for (a, b) in edges {
        lines.push((c[a], c[b], color));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoMode {
    Move,
    Rotate,
    Scale,
}

impl GizmoMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Move (G)",
            Self::Rotate => "Rotate (R)",
            Self::Scale => "Scale (S)",
        }
    }
}

/// Push a rich Blender/Axiom-style 3D Transform Gizmo (Move arrows, Rotate rings, or Scale handles)
/// with active/hovered axis highlight and optional long guide rail!
pub fn push_transform_gizmo(
    lines: &mut Vec<([f32; 3], [f32; 3], [f32; 3])>,
    origin: Vec3,
    axis_len: f32,
    mode: GizmoMode,
    highlight_axis: Option<usize>,
    show_guide_rail: bool,
) {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let base_colors = [
        [0.98f32, 0.24, 0.24], // Red X
        [0.26, 0.96, 0.34],    // Green Y
        [0.28, 0.56, 1.0],     // Blue Z
    ];
    let hi_color = [1.0f32, 0.94, 0.24];

    for axis_idx in 0..3 {
        let dir = axes[axis_idx];
        let is_hi = highlight_axis == Some(axis_idx);
        let col = if is_hi { hi_color } else { base_colors[axis_idx] };
        let o = origin.to_array();
        let tip = origin + dir * axis_len;
        let t_arr = tip.to_array();

        // Optional infinite-style axis lock guide rail
        if show_guide_rail && is_hi {
            let g0 = (origin - dir * 180.0).to_array();
            let g1 = (origin + dir * 180.0).to_array();
            lines.push((g0, g1, col));
        }

        // Main axis shaft
        lines.push((o, t_arr, col));

        let (u_vec, v_vec) = match axis_idx {
            0 => (Vec3::Y, Vec3::Z),
            1 => (Vec3::X, Vec3::Z),
            _ => (Vec3::X, Vec3::Y),
        };

        match mode {
            GizmoMode::Move => {
                // Crisp 4-fin arrowhead cone at tip
                let head_base = origin + dir * (axis_len * 0.80);
                let head_rad = axis_len * 0.11;
                for perp in [u_vec, -u_vec, v_vec, -v_vec] {
                    lines.push((t_arr, (head_base + perp * head_rad).to_array(), col));
                }
            }
            GizmoMode::Rotate => {
                // 32-segment circular rotation ring perpendicular to this axis
                let segs = 32usize;
                let r = axis_len * 0.92;
                for s in 0..segs {
                    let a0 = (s as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = ((s + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    let p0 = origin + (u_vec * a0.cos() + v_vec * a0.sin()) * r;
                    let p1 = origin + (u_vec * a1.cos() + v_vec * a1.sin()) * r;
                    lines.push((p0.to_array(), p1.to_array(), col));
                }
            }
            GizmoMode::Scale => {
                // Mini wireframe handle cube at tip of each axis
                let h = axis_len * 0.08;
                push_wireframe_box(lines, tip - Vec3::splat(h), tip + Vec3::splat(h), col);
            }
        }
    }
}

unsafe fn create_voxel_vao(gl: &glow::Context) -> Result<(glow::VertexArray, glow::Buffer), String> {
    let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
    let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    let stride = (VOXEL_VERTEX_FLOATS * std::mem::size_of::<f32>()) as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, stride, 24);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 3, glow::FLOAT, false, stride, 32);
    gl.enable_vertex_attrib_array(4);
    gl.vertex_attrib_pointer_f32(4, 1, glow::FLOAT, false, stride, 44);
    gl.bind_vertex_array(None);
    Ok((vao, vbo))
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
