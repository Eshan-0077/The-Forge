use crate::viewport::textures::{MinecraftTextureAtlas, TintKind};
use crate::world::biomes::biome_by_index;
use crate::world::terrain::{TerrainWorld, ViewportOverlay};
use std::collections::HashMap;

/// Vertex stride: pos(3) + normal(3) + uv(2) + tint(3) + ao(1) = 12 floats.
pub const VOXEL_VERTEX_FLOATS: usize = 12;

pub struct ChunkMeshData {
    pub opaque: Vec<f32>,
    pub water: Vec<f32>,
}

/// Build a crisp, face-culled cubic Minecraft voxel mesh for a single 16×16 chunk `(cx, cz)`.
pub fn build_chunk_mesh(
    world: &TerrainWorld,
    atlas: &MinecraftTextureAtlas,
    cx: usize,
    cz: usize,
) -> ChunkMeshData {
    let mut opaque = Vec::with_capacity(16 * 16 * 6 * VOXEL_VERTEX_FLOATS);
    let mut water = Vec::with_capacity(16 * 16 * 2 * VOXEL_VERTEX_FLOATS);

    let x_start = cx * 16;
    let z_start = cz * 16;
    let x_end = (x_start + 16).min(world.width);
    let z_end = (z_start + 16).min(world.depth);

    let is_carved = |x: i32, y: i32, z: i32| -> bool {
        world
            .voxel_edits
            .get(&(x, y, z))
            .is_some_and(|b| b == "minecraft:air")
    };

    let has_solid_edit = |x: i32, y: i32, z: i32| -> bool {
        world
            .voxel_edits
            .get(&(x, y, z))
            .is_some_and(|b| b != "minecraft:air" && b != "minecraft:water")
    };

    let column_height = |x: i32, z: i32| -> i32 {
        if x < 0 || x >= world.width as i32 || z < 0 || z >= world.depth as i32 {
            return world.sea_level.round() as i32 - 8;
        }
        world.height_at(x as usize, z as usize).round() as i32
    };

    for z in z_start..z_end {
        for x in x_start..x_end {
            let idx = z * world.width + x;
            let h = world.heights[idx].round() as i32;
            let water_y = world.effective_water_level(x, z).round() as i32;
            let biome = biome_by_index(world.biomes[idx]);

            let surf_id = &world.resolved_surface[idx];
            let sub_id = &world.resolved_subsurface[idx];
            let surf_map = atlas.lookup_block(surf_id);

            let (top_tint, side_tint) = match world.overlay {
                ViewportOverlay::MinecraftBlocks => (
                    resolve_tint(surf_map.tint_top, biome),
                    resolve_tint(surf_map.tint_side, biome),
                ),
                ViewportOverlay::SlopeHeatmap => {
                    let t = (world.slopes_deg[idx] / 65.0).clamp(0.0, 1.0);
                    let c = if t < 0.5 {
                        let k = t * 2.0;
                        [0.25 + 0.75 * k, 0.85, 0.25 * (1.0 - k)]
                    } else {
                        let k = (t - 0.5) * 2.0;
                        [1.0, 0.85 * (1.0 - k), 0.12]
                    };
                    (c, c)
                }
                ViewportOverlay::HeightContour => {
                    let t = ((h as f32 - 30.0) / 160.0).clamp(0.0, 1.0);
                    let band = if h.rem_euclid(8) == 0 { 0.62 } else { 1.0 };
                    let c = [
                        (0.22 + 0.76 * t) * band,
                        (0.40 + 0.52 * (1.0 - (t - 0.5).abs() * 1.8)) * band,
                        (0.82 * (1.0 - t) + 0.18) * band,
                    ];
                    (c, c)
                }
                ViewportOverlay::BiomeMap => (biome.color, biome.color),
            };

            let xi = x as i32;
            let zi = z as i32;
            let fx = x as f32;
            let fz = z as f32;

            // 1. Emit Top (+Y) face of the terrain column with 4-corner Minecraft Ambient Occlusion!
            if !is_carved(xi, h, zi) && !has_solid_edit(xi, h + 1, zi) {
                let uv = MinecraftTextureAtlas::tile_uv(surf_map.top);
                let ao_00 = corner_ao(
                    column_height(xi - 1, zi) > h,
                    column_height(xi, zi - 1) > h,
                    column_height(xi - 1, zi - 1) > h,
                );
                let ao_10 = corner_ao(
                    column_height(xi + 1, zi) > h,
                    column_height(xi, zi - 1) > h,
                    column_height(xi + 1, zi - 1) > h,
                );
                let ao_01 = corner_ao(
                    column_height(xi - 1, zi) > h,
                    column_height(xi, zi + 1) > h,
                    column_height(xi - 1, zi + 1) > h,
                );
                let ao_11 = corner_ao(
                    column_height(xi + 1, zi) > h,
                    column_height(xi, zi + 1) > h,
                    column_height(xi + 1, zi + 1) > h,
                );

                let fy = (h + 1) as f32;
                push_quad(
                    &mut opaque,
                    [fx, fy, fz + 1.0],
                    [fx + 1.0, fy, fz + 1.0],
                    [fx + 1.0, fy, fz],
                    [fx, fy, fz],
                    [0.0, 1.0, 0.0],
                    uv,
                    top_tint,
                    [ao_01, ao_11, ao_10, ao_00],
                );
            }

            // 2. Emit exposed vertical cliff side faces down to neighboring column heights
            let neighbors: [(i32, i32, [f32; 3], u8); 4] = [
                (1, 0, [1.0, 0.0, 0.0], 0),   // +X
                (-1, 0, [-1.0, 0.0, 0.0], 1), // -X
                (0, 1, [0.0, 0.0, 1.0], 2),   // +Z
                (0, -1, [0.0, 0.0, -1.0], 3), // -Z
            ];

            let sub_map = atlas.lookup_block(sub_id);
            let stone_map = atlas.lookup_block("minecraft:stone");

            for &(dx, dz, normal, dir_id) in &neighbors {
                let nh = column_height(xi + dx, zi + dz);
                if h > nh {
                    let bottom_y = (nh + 1).max(h - 28);
                    for wy in bottom_y..=h {
                        if is_carved(xi, wy, zi) || has_solid_edit(xi + dx, wy, zi + dz) {
                            continue;
                        }
                        let (tile_slot, tint) = if wy == h {
                            (surf_map.side, side_tint)
                        } else if wy >= h - 3 {
                            (
                                sub_map.side,
                                if world.overlay == ViewportOverlay::MinecraftBlocks {
                                    [1.0, 1.0, 1.0]
                                } else {
                                    side_tint
                                },
                            )
                        } else {
                            (
                                stone_map.side,
                                if world.overlay == ViewportOverlay::MinecraftBlocks {
                                    [1.0, 1.0, 1.0]
                                } else {
                                    side_tint
                                },
                            )
                        };
                        let uv = MinecraftTextureAtlas::tile_uv(tile_slot);
                        let ao_bot = if wy == nh + 1 { 0.72 } else { 0.96 };
                        emit_side_face(
                            &mut opaque,
                            fx,
                            wy as f32,
                            fz,
                            dir_id,
                            normal,
                            uv,
                            tint,
                            [ao_bot, ao_bot, 1.0, 1.0],
                        );
                    }
                }
            }

            // 3. Emit translucent blocky Minecraft water surface when below sea_level / local water!
            if water_y > h && !has_solid_edit(xi, water_y, zi) {
                let water_map = atlas.lookup_block("minecraft:water");
                let uv = MinecraftTextureAtlas::tile_uv(water_map.top);
                let fy = water_y as f32 + 0.88;
                let wt = biome.water_tint;
                push_quad(
                    &mut water,
                    [fx, fy, fz + 1.0],
                    [fx + 1.0, fy, fz + 1.0],
                    [fx + 1.0, fy, fz],
                    [fx, fy, fz],
                    [0.0, 1.0, 0.0],
                    uv,
                    wt,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
        }
    }

    // 4. Emit explicit 3D `voxel_edits` belonging to this chunk (paths, bridges, 3D SDF landforms, terraces, buildings!)
    let is_solid_at = |tx: i32, ty: i32, tz: i32| -> bool {
        if let Some(b) = world.voxel_edits.get(&(tx, ty, tz)) {
            return b != "minecraft:air" && b != "minecraft:water";
        }
        if tx >= 0 && tx < world.width as i32 && tz >= 0 && tz < world.depth as i32 {
            return ty <= world.height_at(tx as usize, tz as usize).round() as i32;
        }
        false
    };

    let stone_map = atlas.lookup_block("minecraft:stone");
    for (&(vx, vy, vz), block_id) in &world.voxel_edits {
        if vx < x_start as i32
            || vx >= x_end as i32
            || vz < z_start as i32
            || vz >= z_end as i32
        {
            continue;
        }

        if block_id == "minecraft:air" {
            // Watertight interior faces for 3D SDF cliff undercuts & carved arches:
            // emit faces of solid terrain neighbors that face into this carved air voxel!
            let adj: [(i32, i32, i32, usize); 6] = [
                (0, -1, 0, 0), // solid below -> needs its +Y top face
                (0, 1, 0, 1),  // solid above -> needs its -Y bottom face (overhang ceiling!)
                (-1, 0, 0, 2), // solid west  -> needs its +X east face
                (1, 0, 0, 3),  // solid east  -> needs its -X west face
                (0, 0, -1, 4), // solid north -> needs its +Z south face
                (0, 0, 1, 5),  // solid south -> needs its -Z north face
            ];
            for &(dx, dy, dz, face_idx) in &adj {
                let nx = vx + dx;
                let ny = vy + dy;
                let nz = vz + dz;
                if nx < 0 || nx >= world.width as i32 || nz < 0 || nz >= world.depth as i32 {
                    continue;
                }
                // Explicit solid voxel_edits already emit their own faces in the branch below
                if world.voxel_edits.contains_key(&(nx, ny, nz)) {
                    continue;
                }
                let nh = world.height_at(nx as usize, nz as usize).round() as i32;
                if ny <= nh {
                    let biome = biome_by_index(
                        world.biomes[nz as usize * world.width + nx as usize],
                    );
                    let mut mask = [false; 6];
                    mask[face_idx] = true;
                    emit_voxel_cube_culled(
                        &mut opaque,
                        nx as f32,
                        ny as f32,
                        nz as f32,
                        &stone_map,
                        biome,
                        mask,
                    );
                }
            }
            continue;
        }

        let bm = atlas.lookup_block(block_id);
        let biome = biome_by_index(
            world.biomes[(vz as usize).min(world.depth - 1) * world.width + (vx as usize).min(world.width - 1)],
        );

        let target = if bm.is_liquid { &mut water } else { &mut opaque };
        emit_voxel_cube_culled(
            target,
            vx as f32,
            vy as f32,
            vz as f32,
            &bm,
            biome,
            [
                !is_solid_at(vx, vy + 1, vz),
                !is_solid_at(vx, vy - 1, vz),
                !is_solid_at(vx + 1, vy, vz),
                !is_solid_at(vx - 1, vy, vz),
                !is_solid_at(vx, vy, vz + 1),
                !is_solid_at(vx, vy, vz - 1),
            ],
        );
    }

    ChunkMeshData { opaque, water }
}

/// Build a textured, face-culled Minecraft voxel mesh for all visible `SceneObject`s and scattered `PlacedObject`s!
pub fn build_objects_mesh(world: &TerrainWorld, atlas: &MinecraftTextureAtlas) -> Vec<f32> {
    // Collect all voxels into a spatial map so internal faces inside trees, houses, and imported 3D models are culled!
    let mut all_voxels: HashMap<(i32, i32, i32), String> = HashMap::new();

    // 1. Scattered props (trees, boulders)
    for inst in &world.placed_objects {
        if let Some(obj) = world.objects.get(&inst.object_id) {
            let base_x = inst.x.round() as i32;
            let base_z = inst.z.round() as i32;
            let base_y = world.sample_height_bilinear(inst.x, inst.z).round() as i32 + inst.y_offset + 1;
            for cell in &obj.voxels {
                let (rx, rz) = inst.rotate_xz(cell.x, cell.z);
                all_voxels.insert((base_x + rx, base_y + cell.y, base_z + rz), cell.block_id.clone());
            }
        }
    }

    // 2. Blender-style live SceneObjects (imported .obj/.glb/.stl/.schem, rotated, scaled, edited!)
    for sobj in &world.scene_objects {
        if !sobj.visible {
            continue;
        }
        for (wx, wy, wz, bid) in sobj.resolve_world_voxels(&world.objects) {
            all_voxels.insert((wx, wy, wz), bid);
        }
    }

    let mut out = Vec::with_capacity(all_voxels.len() * 12 * VOXEL_VERTEX_FLOATS);
    for (&(x, y, z), bid) in &all_voxels {
        let bm = atlas.lookup_block(bid);
        let bx = x.clamp(0, world.width as i32 - 1) as usize;
        let bz = z.clamp(0, world.depth as i32 - 1) as usize;
        let biome = biome_by_index(world.biomes[bz * world.width + bx]);

        emit_voxel_cube_culled(
            &mut out,
            x as f32,
            y as f32,
            z as f32,
            &bm,
            biome,
            [
                !all_voxels.contains_key(&(x, y + 1, z)),
                !all_voxels.contains_key(&(x, y - 1, z)),
                !all_voxels.contains_key(&(x + 1, y, z)),
                !all_voxels.contains_key(&(x - 1, y, z)),
                !all_voxels.contains_key(&(x, y, z + 1)),
                !all_voxels.contains_key(&(x, y, z - 1)),
            ],
        );
    }
    out
}

fn emit_voxel_cube_culled(
    out: &mut Vec<f32>,
    fx: f32,
    fy: f32,
    fz: f32,
    bm: &crate::viewport::textures::BlockFaceMapping,
    biome: &crate::world::biomes::BiomeDef,
    faces: [bool; 6], // +Y, -Y, +X, -X, +Z, -Z
) {
    let top_tint = resolve_tint(bm.tint_top, biome);
    let side_tint = resolve_tint(bm.tint_side, biome);

    if faces[0] {
        let uv = MinecraftTextureAtlas::tile_uv(bm.top);
        push_quad(
            out,
            [fx, fy + 1.0, fz + 1.0],
            [fx + 1.0, fy + 1.0, fz + 1.0],
            [fx + 1.0, fy + 1.0, fz],
            [fx, fy + 1.0, fz],
            [0.0, 1.0, 0.0],
            uv,
            top_tint,
            [1.0; 4],
        );
    }
    if faces[1] {
        let uv = MinecraftTextureAtlas::tile_uv(bm.bottom);
        push_quad(
            out,
            [fx, fy, fz],
            [fx + 1.0, fy, fz],
            [fx + 1.0, fy, fz + 1.0],
            [fx, fy, fz + 1.0],
            [0.0, -1.0, 0.0],
            uv,
            [0.75, 0.75, 0.75],
            [0.85; 4],
        );
    }
    let side_uv = MinecraftTextureAtlas::tile_uv(bm.side);
    if faces[2] {
        emit_side_face(out, fx, fy, fz, 0, [1.0, 0.0, 0.0], side_uv, side_tint, [0.92, 0.92, 1.0, 1.0]);
    }
    if faces[3] {
        emit_side_face(out, fx, fy, fz, 1, [-1.0, 0.0, 0.0], side_uv, side_tint, [0.92, 0.92, 1.0, 1.0]);
    }
    if faces[4] {
        emit_side_face(out, fx, fy, fz, 2, [0.0, 0.0, 1.0], side_uv, side_tint, [0.92, 0.92, 1.0, 1.0]);
    }
    if faces[5] {
        emit_side_face(out, fx, fy, fz, 3, [0.0, 0.0, -1.0], side_uv, side_tint, [0.92, 0.92, 1.0, 1.0]);
    }
}

#[inline]
fn resolve_tint(kind: TintKind, biome: &crate::world::biomes::BiomeDef) -> [f32; 3] {
    match kind {
        TintKind::None => [1.0, 1.0, 1.0],
        TintKind::GrassBiome => biome.grass_tint,
        TintKind::FoliageBiome => biome.foliage_tint,
        TintKind::WaterBiome => biome.water_tint,
    }
}

#[inline]
fn corner_ao(side1: bool, side2: bool, corner: bool) -> f32 {
    let occ = if side1 && side2 {
        3
    } else {
        (side1 as u8) + (side2 as u8) + (corner as u8)
    };
    match occ {
        0 => 1.0,
        1 => 0.84,
        2 => 0.70,
        _ => 0.56,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn emit_side_face(
    out: &mut Vec<f32>,
    x: f32,
    y: f32,
    z: f32,
    dir: u8,
    normal: [f32; 3],
    uv: [f32; 4],
    tint: [f32; 3],
    ao: [f32; 4],
) {
    let (p0, p1, p2, p3) = match dir {
        0 => (
            // +X
            [x + 1.0, y, z + 1.0],
            [x + 1.0, y, z],
            [x + 1.0, y + 1.0, z],
            [x + 1.0, y + 1.0, z + 1.0],
        ),
        1 => (
            // -X
            [x, y, z],
            [x, y, z + 1.0],
            [x, y + 1.0, z + 1.0],
            [x, y + 1.0, z],
        ),
        2 => (
            // +Z
            [x, y, z + 1.0],
            [x + 1.0, y, z + 1.0],
            [x + 1.0, y + 1.0, z + 1.0],
            [x, y + 1.0, z + 1.0],
        ),
        _ => (
            // -Z
            [x + 1.0, y, z],
            [x, y, z],
            [x, y + 1.0, z],
            [x + 1.0, y + 1.0, z],
        ),
    };
    // Note: uv v0 is top of tile, v1 is bottom of tile (image top-down) -> p2/p3 are top vertices!
    push_quad_uv(
        out,
        p0,
        p1,
        p2,
        p3,
        normal,
        [[uv[0], uv[3]], [uv[2], uv[3]], [uv[2], uv[1]], [uv[0], uv[1]]],
        tint,
        ao,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn push_quad(
    out: &mut Vec<f32>,
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    p3: [f32; 3],
    n: [f32; 3],
    uv: [f32; 4],
    tint: [f32; 3],
    ao: [f32; 4],
) {
    push_quad_uv(
        out,
        p0,
        p1,
        p2,
        p3,
        n,
        [[uv[0], uv[3]], [uv[2], uv[3]], [uv[2], uv[1]], [uv[0], uv[1]]],
        tint,
        ao,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn push_quad_uv(
    out: &mut Vec<f32>,
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    p3: [f32; 3],
    n: [f32; 3],
    uvs: [[f32; 2]; 4],
    tint: [f32; 3],
    ao: [f32; 4],
) {
    let pts = [p0, p1, p2, p3];
    // Flip diagonal when needed for smooth Minecraft AO interpolation
    let order = if ao[0] + ao[2] > ao[1] + ao[3] {
        [0, 1, 2, 0, 2, 3]
    } else {
        [1, 2, 3, 1, 3, 0]
    };
    for &i in &order {
        let p = pts[i];
        let uv = uvs[i];
        out.extend_from_slice(&[
            p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1], tint[0], tint[1], tint[2], ao[i],
        ]);
    }
}
