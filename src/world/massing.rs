use crate::world::material_rules::spatial_hash_01;
use crate::world::objects::{ObjectCategory, VoxelCell, VoxelObject};
use crate::world::terrain::TerrainWorld;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Coarse 3D architectural massing volume role (VoxelDreamer-style volume painting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MassingRole {
    Floor,
    Porch,
    Roof,
    Stairs,
    Tower,
}

impl MassingRole {
    pub fn all() -> &'static [Self] {
        &[
            Self::Floor,
            Self::Porch,
            Self::Roof,
            Self::Stairs,
            Self::Tower,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Floor => "Floor / Room",
            Self::Porch => "Covered Porch",
            Self::Roof => "Pitched Roof",
            Self::Stairs => "Entrance Stairs",
            Self::Tower => "Watch Tower",
        }
    }

    pub fn ghost_color(self) -> [f32; 3] {
        match self {
            Self::Floor => [0.95, 0.84, 0.52],
            Self::Porch => [0.85, 0.62, 0.34],
            Self::Roof => [0.88, 0.36, 0.28],
            Self::Stairs => [0.35, 0.86, 0.96],
            Self::Tower => [0.74, 0.58, 0.96],
        }
    }

    pub fn default_size(self) -> [i32; 3] {
        // [width_x, height_y, depth_z]
        match self {
            Self::Floor => [9, 5, 7],
            Self::Porch => [7, 4, 4],
            Self::Roof => [9, 5, 7],
            Self::Stairs => [5, 4, 5],
            Self::Tower => [7, 11, 7],
        }
    }
}

/// Selectable architectural detail preset for the Style-Driven Detail Solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildingStyle {
    Medieval,
    AlpineTimber,
    StoneKeep,
}

impl BuildingStyle {
    pub fn all() -> &'static [Self] {
        &[Self::Medieval, Self::AlpineTimber, Self::StoneKeep]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Medieval => "Medieval Timber & Plaster",
            Self::AlpineTimber => "Alpine Spruce Chalet",
            Self::StoneKeep => "Fortified Stone Keep",
        }
    }

    fn palette(self) -> StylePalette {
        match self {
            Self::Medieval => StylePalette {
                plinth_primary: "minecraft:cobblestone",
                plinth_alt: "minecraft:stone_bricks",
                plinth_moss: "minecraft:mossy_cobblestone",
                beam: "minecraft:dark_oak_log",
                wall_primary: "minecraft:white_terracotta",
                wall_alt: "minecraft:calcite",
                floor_planks: "minecraft:oak_planks",
                porch_planks: "minecraft:spruce_planks",
                roof_stairs: "minecraft:dark_oak_stairs",
                roof_slab: "minecraft:dark_oak_slab",
                roof_solid: "minecraft:dark_oak_planks",
                roof_trim: "minecraft:stone_brick_stairs",
                fence: "minecraft:oak_fence",
                shutter: "minecraft:spruce_trapdoor",
                door: "minecraft:oak_door",
                stair_step: "minecraft:cobblestone_stairs",
            },
            Self::AlpineTimber => StylePalette {
                plinth_primary: "minecraft:stone_bricks",
                plinth_alt: "minecraft:cobblestone",
                plinth_moss: "minecraft:mossy_stone_bricks",
                beam: "minecraft:spruce_log",
                wall_primary: "minecraft:spruce_planks",
                wall_alt: "minecraft:stripped_spruce_log",
                floor_planks: "minecraft:spruce_planks",
                porch_planks: "minecraft:oak_planks",
                roof_stairs: "minecraft:deepslate_tile_stairs",
                roof_slab: "minecraft:deepslate_tile_slab",
                roof_solid: "minecraft:deepslate_tiles",
                roof_trim: "minecraft:spruce_stairs",
                fence: "minecraft:spruce_fence",
                shutter: "minecraft:spruce_trapdoor",
                door: "minecraft:spruce_door",
                stair_step: "minecraft:spruce_stairs",
            },
            Self::StoneKeep => StylePalette {
                plinth_primary: "minecraft:deepslate_bricks",
                plinth_alt: "minecraft:cobbled_deepslate",
                plinth_moss: "minecraft:mossy_stone_bricks",
                beam: "minecraft:stone_bricks",
                wall_primary: "minecraft:stone_bricks",
                wall_alt: "minecraft:cracked_stone_bricks",
                floor_planks: "minecraft:dark_oak_planks",
                porch_planks: "minecraft:stone_bricks",
                roof_stairs: "minecraft:deepslate_brick_stairs",
                roof_slab: "minecraft:cobbled_deepslate_slab",
                roof_solid: "minecraft:deepslate_bricks",
                roof_trim: "minecraft:stone_brick_stairs",
                fence: "minecraft:stone_brick_wall",
                shutter: "minecraft:spruce_trapdoor",
                door: "minecraft:spruce_door",
                stair_step: "minecraft:stone_brick_stairs",
            },
        }
    }
}

struct StylePalette {
    plinth_primary: &'static str,
    plinth_alt: &'static str,
    plinth_moss: &'static str,
    beam: &'static str,
    wall_primary: &'static str,
    wall_alt: &'static str,
    floor_planks: &'static str,
    porch_planks: &'static str,
    roof_stairs: &'static str,
    roof_slab: &'static str,
    roof_solid: &'static str,
    roof_trim: &'static str,
    fence: &'static str,
    shutter: &'static str,
    door: &'static str,
    stair_step: &'static str,
}

/// Cardinal facing direction for stairs, doors, and roof ridge orientation (`0=N, 1=E, 2=S, 3=W`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FacingDir {
    North,
    East,
    South,
    West,
}

impl FacingDir {
    pub fn all() -> &'static [Self] {
        &[Self::North, Self::East, Self::South, Self::West]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::North => "North (-Z)",
            Self::East => "East (+X)",
            Self::South => "South (+Z)",
            Self::West => "West (-X)",
        }
    }

    pub fn rotate_cw(self) -> Self {
        match self {
            Self::North => Self::East,
            Self::East => Self::South,
            Self::South => Self::West,
            Self::West => Self::North,
        }
    }

    pub fn mc_name(self) -> &'static str {
        match self {
            Self::North => "north",
            Self::East => "east",
            Self::South => "south",
            Self::West => "west",
        }
    }
}

/// A single coarse painted 3D architectural massing box.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MassingVolume {
    pub role: MassingRole,
    /// Inclusive minimum world block `[x, y, z]`
    pub min: [i32; 3],
    /// Inclusive maximum world block `[x, y, z]`
    pub max: [i32; 3],
    pub facing: FacingDir,
}

impl MassingVolume {
    pub fn from_center_bottom(
        role: MassingRole,
        cx: i32,
        base_y: i32,
        cz: i32,
        size: [i32; 3],
        facing: FacingDir,
    ) -> Self {
        let sx = size[0].max(3);
        let sy = size[1].max(2);
        let sz = size[2].max(3);
        let hx0 = sx / 2;
        let hx1 = sx - 1 - hx0;
        let hz0 = sz / 2;
        let hz1 = sz - 1 - hz0;
        Self {
            role,
            min: [cx - hx0, base_y, cz - hz0],
            max: [cx + hx1, base_y + sy - 1, cz + hz1],
            facing,
        }
    }

    #[inline]
    pub fn contains_xz(&self, x: i32, z: i32) -> bool {
        x >= self.min[0] && x <= self.max[0] && z >= self.min[2] && z <= self.max[2]
    }
}

/// Non-destructive Architectural Massing Layer parameters (saved in `LayerKind::ArchitecturalMassing`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MassingLayerParams {
    pub style: BuildingStyle,
    pub volumes: Vec<MassingVolume>,
    /// Automatically cap exposed top `Floor` volumes with overhanging pitched roofs!
    pub auto_roof: bool,
    /// Extend pitched roof eaves 1 block beyond exterior walls.
    pub roof_overhang: bool,
    /// Add stone brick chimney + lantern detailing.
    pub add_chimney_and_lanterns: bool,
    /// Add wooden window shutters & timber framing accents.
    pub add_window_details: bool,
}

impl Default for MassingLayerParams {
    fn default() -> Self {
        Self {
            style: BuildingStyle::Medieval,
            volumes: Vec::new(),
            auto_roof: true,
            roof_overhang: true,
            add_chimney_and_lanterns: true,
            add_window_details: true,
        }
    }
}

/// Interactive brush settings while painting coarse architectural massing volumes before committing.
#[derive(Debug, Clone)]
pub struct MassingBrushDraft {
    pub active_role: MassingRole,
    pub brush_size: [i32; 3],
    pub facing: FacingDir,
    pub auto_stack: bool,
    pub live_detail_preview: bool,
    pub params: MassingLayerParams,
}

impl Default for MassingBrushDraft {
    fn default() -> Self {
        Self {
            active_role: MassingRole::Floor,
            brush_size: MassingRole::Floor.default_size(),
            facing: FacingDir::South,
            auto_stack: true,
            live_detail_preview: true,
            params: MassingLayerParams::default(),
        }
    }
}

/// Compute Auto-Y elevation for placing a new massing volume at `(cx, cz)`.
/// Automatically stacks cleanly atop an existing painted volume when `auto_stack == true`,
/// or snaps to optimal local terrain elevation so foundations ground cleanly!
pub fn compute_massing_snap_y(
    world: &TerrainWorld,
    draft: &MassingBrushDraft,
    cx: i32,
    cz: i32,
) -> i32 {
    if draft.auto_stack {
        let mut top_existing: Option<i32> = None;
        for v in &draft.params.volumes {
            if v.contains_xz(cx, cz) && matches!(v.role, MassingRole::Floor | MassingRole::Tower) {
                let candidate = v.max[1] + 1;
                top_existing = Some(top_existing.map_or(candidate, |cur| cur.max(candidate)));
            }
        }
        if let Some(ty) = top_existing {
            return ty;
        }
    }

    // Sample terrain across the volume footprint and pick the local median/upper ground level
    let hx = (draft.brush_size[0] / 2).max(1);
    let hz = (draft.brush_size[2] / 2).max(1);
    let mut heights = Vec::new();
    for dz in [-hz, 0, hz] {
        for dx in [-hx, 0, hx] {
            let wx = (cx + dx).clamp(0, world.width as i32 - 1) as usize;
            let wz = (cz + dz).clamp(0, world.depth as i32 - 1) as usize;
            heights.push(world.height_at(wx, wz).round() as i32);
        }
    }
    heights.sort_unstable();
    let median = heights[heights.len() / 2];
    (median + 1).max(world.sea_level.round() as i32 + 1)
}

/// Build translucent 3D ghost preview voxels for an in-progress Massing Brush session (existing volumes + hovered cursor volume).
pub fn preview_massing_voxels(
    world: &TerrainWorld,
    draft: &MassingBrushDraft,
    hover_xz: Option<(i32, i32)>,
) -> Vec<([i32; 3], [f32; 3])> {
    let mut out = Vec::new();

    // 1. Preview existing painted volumes (either detailed architectural silhouette or coarse colored shells)
    if !draft.params.volumes.is_empty() {
        if draft.live_detail_preview {
            let solved = solve_massing_voxels(world, &draft.params, 101);
            for ((vx, vy, vz), bid) in solved {
                if bid == "minecraft:air" {
                    continue;
                }
                let col = crate::world::blocks::block_color(&bid);
                out.push(([vx, vy, vz], col));
            }
        } else {
            for vol in &draft.params.volumes {
                push_volume_shell_ghost(&mut out, vol, vol.role.ghost_color());
            }
        }
    }

    // 2. Preview the live cursor volume snapped via Auto-Y
    if let Some((hx, hz)) = hover_xz {
        let base_y = compute_massing_snap_y(world, draft, hx, hz);
        let cursor_vol = MassingVolume::from_center_bottom(
            draft.active_role,
            hx,
            base_y,
            hz,
            draft.brush_size,
            draft.facing,
        );
        let mut col = draft.active_role.ghost_color();
        col[0] = (col[0] * 1.15).min(1.0);
        col[1] = (col[1] * 1.15).min(1.0);
        col[2] = (col[2] * 1.15).min(1.0);
        push_volume_shell_ghost(&mut out, &cursor_vol, col);
    }

    out
}

fn push_volume_shell_ghost(
    out: &mut Vec<([i32; 3], [f32; 3])>,
    vol: &MassingVolume,
    col: [f32; 3],
) {
    for y in vol.min[1]..=vol.max[1] {
        for z in vol.min[2]..=vol.max[2] {
            for x in vol.min[0]..=vol.max[0] {
                let on_shell = x == vol.min[0]
                    || x == vol.max[0]
                    || y == vol.min[1]
                    || y == vol.max[1]
                    || z == vol.min[2]
                    || z == vol.max[2];
                if on_shell {
                    out.push(([x, y, z], col));
                }
            }
        }
    }
}

/// Core Style-Driven Architectural Detail Solver!
/// Converts coarse painted 3D volumes into coherent Minecraft architecture:
/// grounded stone plinths, corner timber framing, half-timbered walls, framed windows with shutters,
/// entrance doorways, covered porches, staircases, watch towers, overhanging pitched roofs, chimneys & lanterns!
pub fn solve_massing_voxels(
    world: &TerrainWorld,
    params: &MassingLayerParams,
    seed: u64,
) -> HashMap<(i32, i32, i32), String> {
    let mut voxels: HashMap<(i32, i32, i32), String> = HashMap::new();
    if params.volumes.is_empty() {
        return voxels;
    }

    let pal = params.style.palette();
    let s32 = (seed & 0xFFFF_FFFF) as u32;

    // Spatial occupancy set of all `Floor` & `Tower` volumes so adjoining rooms merge smoothly!
    let mut floor_occupancy: HashSet<(i32, i32, i32)> = HashSet::new();
    for v in &params.volumes {
        if matches!(v.role, MassingRole::Floor | MassingRole::Tower) {
            for y in v.min[1]..=v.max[1] {
                for z in v.min[2]..=v.max[2] {
                    for x in v.min[0]..=v.max[0] {
                        floor_occupancy.insert((x, y, z));
                    }
                }
            }
        }
    }

    let pick_plinth = |x: i32, y: i32, z: i32| -> &'static str {
        let h = spatial_hash_01(x.wrapping_add(y * 5) as u32, z.wrapping_sub(y * 11) as u32, s32 ^ 0x101);
        if h < 0.56 {
            pal.plinth_primary
        } else if h < 0.84 {
            pal.plinth_alt
        } else {
            pal.plinth_moss
        }
    };

    let mut pick_wall = |x: i32, y: i32, z: i32| -> &'static str {
        let h = spatial_hash_01(x.wrapping_add(y * 3) as u32, z.wrapping_add(y * 7) as u32, s32 ^ 0x202);
        if h < 0.72 {
            pal.wall_primary
        } else {
            pal.wall_alt
        }
    };

    // Pass 1: Solve `Floor` volumes (stone foundation plinth + timber frames + merged walls + windows + doors)
    let mut chimney_candidates: Vec<(i32, i32, i32)> = Vec::new();

    for (vi, vol) in params.volumes.iter().enumerate() {
        if vol.role != MassingRole::Floor {
            continue;
        }
        let x0 = vol.min[0];
        let x1 = vol.max[0];
        let y0 = vol.min[1];
        let y1 = vol.max[1];
        let z0 = vol.min[2];
        let z1 = vol.max[2];
        let w_len = x1 - x0 + 1;
        let d_len = z1 - z0 + 1;

        // Is this a ground-level floor (nothing directly underneath its center)?
        let cx = (x0 + x1) / 2;
        let cz = (z0 + z1) / 2;
        let is_ground_story = !floor_occupancy.contains(&(cx, y0 - 1, cz));

        // 1a. Ground foundation plinth sinking solidly down into terrain (prevents floating houses on slopes!)
        if is_ground_story {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let on_edge = x == x0 || x == x1 || z == z0 || z == z1;
                    let gx = x.clamp(0, world.width as i32 - 1) as usize;
                    let gz = z.clamp(0, world.depth as i32 - 1) as usize;
                    let ground_y = world.height_at(gx, gz).round() as i32;
                    let foot_bot = (ground_y - 2).min(y0 - 1);
                    if on_edge {
                        for fy in foot_bot..y0 {
                            voxels.insert((x, fy, z), pick_plinth(x, fy, z).to_string());
                        }
                    } else if ground_y < y0 {
                        // Fill perimeter dirt/stone underfloor cleanly
                        voxels.insert((x, y0 - 1, z), pal.plinth_primary.to_string());
                    }
                }
            }
        }

        // 1b. Interior floor deck & hollowed room interior (carving any terrain/overlap cleanly)
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let is_x_edge = x == x0 || x == x1;
                    let is_z_edge = z == z0 || z == z1;
                    let is_perimeter = is_x_edge || is_z_edge;

                    if y == y0 {
                        // Floor slab / stone threshold
                        let blk = if is_perimeter {
                            if is_ground_story {
                                pick_plinth(x, y, z)
                            } else {
                                pal.beam
                            }
                        } else {
                            pal.floor_planks
                        };
                        voxels.insert((x, y, z), blk.to_string());
                        continue;
                    }

                    if !is_perimeter {
                        // Hollow playable interior!
                        if y == y1 {
                            voxels.insert((x, y, z), pal.floor_planks.to_string());
                        } else {
                            voxels.insert((x, y, z), "minecraft:air".to_string());
                        }
                        continue;
                    }

                    // Skip interior dividing walls where two adjoining Floor volumes meet!
                    let out_x = if x == x0 { -1 } else if x == x1 { 1 } else { 0 };
                    let out_z = if z == z0 { -1 } else if z == z1 { 1 } else { 0 };
                    let adj_x_inside = out_x != 0 && floor_occupancy.contains(&(x + out_x, y, z));
                    let adj_z_inside = out_z != 0 && floor_occupancy.contains(&(x, y, z + out_z));
                    if (is_x_edge && !is_z_edge && adj_x_inside)
                        || (is_z_edge && !is_x_edge && adj_z_inside)
                    {
                        voxels.insert((x, y, z), "minecraft:air".to_string());
                        continue;
                    }

                    let is_corner = is_x_edge && is_z_edge;
                    let is_top_beam = y == y1;
                    let is_plinth_row = is_ground_story && y == y0 + 1;

                    // Vertical timber framing posts every 4 blocks along long facades
                    let post_x = is_z_edge && !is_x_edge && ((x - x0) % 4 == 0) && (x1 - x) >= 2;
                    let post_z = is_x_edge && !is_z_edge && ((z - z0) % 4 == 0) && (z1 - z) >= 2;

                    let blk = if is_corner || post_x || post_z {
                        if is_ground_story && y <= y0 + 1 {
                            pick_plinth(x, y, z)
                        } else {
                            pal.beam
                        }
                    } else if is_top_beam {
                        pal.beam
                    } else if is_plinth_row {
                        pick_plinth(x, y, z)
                    } else {
                        pick_wall(x, y, z)
                    };
                    voxels.insert((x, y, z), blk.to_string());
                }
            }
        }

        // 1c. Framed Windows + Shutters along exterior walls (mid-wall height)
        let win_y = (y0 + 2).min(y1 - 1);
        let win_h = if y1 - y0 >= 5 { 2 } else { 1 };
        if win_y > y0 && win_y < y1 {
            // North & South facades
            for &(fz, out_dz, face_str) in &[(z0, -1, "north"), (z1, 1, "south")] {
                let mut wx = x0 + 2;
                while wx <= x1 - 2 {
                    if !floor_occupancy.contains(&(wx, win_y, fz + out_dz))
                        && (wx - x0) % 4 != 0
                        && !(is_ground_story && vi == 0 && fz == z1 && (wx - cx).abs() <= 1)
                    {
                        for wy in win_y..(win_y + win_h).min(y1) {
                            voxels.insert((wx, wy, fz), "minecraft:glass_pane".to_string());
                        }
                        if params.add_window_details {
                            // Exterior wooden shutter / sill accent
                            voxels.insert(
                                (wx, win_y - 1, fz + out_dz),
                                format!("{}[facing={face_str},half=top]", pal.roof_stairs),
                            );
                            if wx - 1 > x0 && !floor_occupancy.contains(&(wx - 1, win_y, fz + out_dz)) {
                                voxels.insert(
                                    (wx - 1, win_y, fz + out_dz),
                                    format!("{}[facing={face_str},open=true]", pal.shutter),
                                );
                            }
                        }
                    }
                    wx += 3;
                }
            }
            // West & East facades
            for &(fx, out_dx, face_str) in &[(x0, -1, "west"), (x1, 1, "east")] {
                let mut wz = z0 + 2;
                while wz <= z1 - 2 {
                    if !floor_occupancy.contains(&(fx + out_dx, win_y, wz)) && (wz - z0) % 4 != 0 {
                        for wy in win_y..(win_y + win_h).min(y1) {
                            voxels.insert((fx, wy, wz), "minecraft:glass_pane".to_string());
                        }
                        if params.add_window_details {
                            voxels.insert(
                                (fx + out_dx, win_y - 1, wz),
                                format!("{}[facing={face_str},half=top]", pal.roof_stairs),
                            );
                        }
                    }
                    wz += 3;
                }
            }
        }

        // 1d. Medieval Front Entrance Door + Flanking Lantern on primary ground floor!
        if is_ground_story && vi == 0 {
            let (door_x, door_z, out_dx, out_dz, face_s) = match vol.facing {
                FacingDir::South => (cx, z1, 0, 1, "south"),
                FacingDir::North => (cx, z0, 0, -1, "north"),
                FacingDir::East => (x1, cz, 1, 0, "east"),
                FacingDir::West => (x0, cz, -1, 0, "west"),
            };
            if y0 + 2 < y1 {
                voxels.insert(
                    (door_x, y0 + 1, door_z),
                    format!("{}[facing={face_s},half=lower]", pal.door),
                );
                voxels.insert(
                    (door_x, y0 + 2, door_z),
                    format!("{}[facing={face_s},half=upper]", pal.door),
                );
                // Stone doorstep + warm welcome lantern
                voxels.insert(
                    (door_x + out_dx, y0, door_z + out_dz),
                    pal.plinth_alt.to_string(),
                );
                if params.add_chimney_and_lanterns {
                    let side_x = if out_dz != 0 { 1 } else { 0 };
                    let side_z = if out_dx != 0 { 1 } else { 0 };
                    voxels.insert(
                        (door_x + out_dx + side_x, y0 + 3, door_z + out_dz + side_z),
                        "minecraft:lantern".to_string(),
                    );
                }
            }
        }

        // 1e. Auto-Pitched Overhanging Roof on exposed top Floor volumes!
        let has_upper_volume = params.volumes.iter().enumerate().any(|(oi, ov)| {
            oi != vi
                && matches!(ov.role, MassingRole::Floor | MassingRole::Roof)
                && ov.min[1] >= y1
                && ov.min[1] <= y1 + 2
                && ov.min[0] <= x1
                && ov.max[0] >= x0
                && ov.min[2] <= z1
                && ov.max[2] >= z0
        });

        if params.auto_roof && !has_upper_volume && w_len >= 3 && d_len >= 3 {
            let roof_peak = build_pitched_roof(
                &mut voxels,
                x0,
                x1,
                y1 + 1,
                z0,
                z1,
                params.roof_overhang,
                &pal,
                &mut pick_wall,
            );
            chimney_candidates.push((x0 + 1, roof_peak, z0 + 1));
        }
    }

    // Pass 2: Explicit `Roof` volumes
    for vol in &params.volumes {
        if vol.role != MassingRole::Roof {
            continue;
        }
        let peak = build_pitched_roof(
            &mut voxels,
            vol.min[0],
            vol.max[0],
            vol.min[1],
            vol.min[2],
            vol.max[2],
            params.roof_overhang,
            &pal,
            &mut pick_wall,
        );
        chimney_candidates.push((vol.min[0] + 1, peak, vol.min[2] + 1));
    }

    // Pass 3: `Porch` volumes (covered timber veranda with pillars, railings, awning & hanging lantern)
    for vol in &params.volumes {
        if vol.role != MassingRole::Porch {
            continue;
        }
        let x0 = vol.min[0];
        let x1 = vol.max[0];
        let y0 = vol.min[1];
        let y1 = vol.max[1].max(y0 + 3);
        let z0 = vol.min[2];
        let z1 = vol.max[2];

        for z in z0..=z1 {
            for x in x0..=x1 {
                let is_corner = (x == x0 || x == x1) && (z == z0 || z == z1);
                let is_edge = x == x0 || x == x1 || z == z0 || z == z1;
                // Ground posts down to terrain
                if is_corner {
                    let gx = x.clamp(0, world.width as i32 - 1) as usize;
                    let gz = z.clamp(0, world.depth as i32 - 1) as usize;
                    let gy = world.height_at(gx, gz).round() as i32;
                    for fy in (gy - 1).min(y0 - 1)..y0 {
                        voxels.insert((x, fy, z), pal.plinth_primary.to_string());
                    }
                    for py in (y0 + 1)..y1 {
                        voxels.insert((x, py, z), pal.beam.to_string());
                    }
                } else if is_edge {
                    // Leave a central entry gap on the facing side of the porch!
                    let cx = (x0 + x1) / 2;
                    let cz = (z0 + z1) / 2;
                    let is_entry_gap = match vol.facing {
                        FacingDir::South => z == z1 && (x - cx).abs() <= 1,
                        FacingDir::North => z == z0 && (x - cx).abs() <= 1,
                        FacingDir::East => x == x1 && (z - cz).abs() <= 1,
                        FacingDir::West => x == x0 && (z - cz).abs() <= 1,
                    };
                    if !is_entry_gap && !floor_occupancy.contains(&(x, y0 + 1, z)) {
                        voxels.insert((x, y0 + 1, z), pal.fence.to_string());
                    }
                }
                // Porch deck + wooden canopy roof
                voxels.insert((x, y0, z), pal.porch_planks.to_string());
                voxels.insert((x, y1, z), pal.roof_slab.to_string());
            }
        }
        if params.add_chimney_and_lanterns {
            voxels.insert(
                ((x0 + x1) / 2, y1 - 1, (z0 + z1) / 2),
                "minecraft:lantern".to_string(),
            );
        }
    }

    // Pass 4: `Stairs` volumes (directional stone/oak staircase flight with solid cheek walls)
    for vol in &params.volumes {
        if vol.role != MassingRole::Stairs {
            continue;
        }
        let x0 = vol.min[0];
        let x1 = vol.max[0];
        let y0 = vol.min[1];
        let y1 = vol.max[1];
        let z0 = vol.min[2];
        let z1 = vol.max[2];
        let rise = (y1 - y0).max(1);

        let steps = match vol.facing {
            FacingDir::North | FacingDir::South => (z1 - z0 + 1).max(1),
            FacingDir::East | FacingDir::West => (x1 - x0 + 1).max(1),
        };

        for z in z0..=z1 {
            for x in x0..=x1 {
                let step_idx = match vol.facing {
                    FacingDir::North => z1 - z,
                    FacingDir::South => z - z0,
                    FacingDir::East => x - x0,
                    FacingDir::West => x1 - x,
                };
                let t = step_idx as f32 / (steps.saturating_sub(1).max(1) as f32);
                let sy = y0 + (t * rise as f32).round() as i32;
                let gx = x.clamp(0, world.width as i32 - 1) as usize;
                let gz = z.clamp(0, world.depth as i32 - 1) as usize;
                let gy = world.height_at(gx, gz).round() as i32;

                // Solid stone support under the staircase
                for fy in (gy - 1).min(y0 - 1)..sy {
                    voxels.insert((x, fy, z), pick_plinth(x, fy, z).to_string());
                }
                let is_side = match vol.facing {
                    FacingDir::North | FacingDir::South => x == x0 || x == x1,
                    FacingDir::East | FacingDir::West => z == z0 || z == z1,
                };
                if is_side {
                    voxels.insert((x, sy, z), pal.plinth_alt.to_string());
                    voxels.insert((x, sy + 1, z), pal.fence.to_string());
                } else {
                    voxels.insert(
                        (x, sy, z),
                        format!("{}[facing={}]", pal.stair_step, vol.facing.mc_name()),
                    );
                }
            }
        }
    }

    // Pass 5: `Tower` volumes (fortified masonry shaft + corbelled timber gallery + pointed medieval spire!)
    for vol in &params.volumes {
        if vol.role != MassingRole::Tower {
            continue;
        }
        let x0 = vol.min[0];
        let x1 = vol.max[0];
        let y0 = vol.min[1];
        let y1 = vol.max[1].max(y0 + 6);
        let z0 = vol.min[2];
        let z1 = vol.max[2];
        let cx = (x0 + x1) / 2;
        let cz = (z0 + z1) / 2;

        // Ground foundation
        for z in z0..=z1 {
            for x in x0..=x1 {
                if x == x0 || x == x1 || z == z0 || z == z1 {
                    let gx = x.clamp(0, world.width as i32 - 1) as usize;
                    let gz = z.clamp(0, world.depth as i32 - 1) as usize;
                    let gy = world.height_at(gx, gz).round() as i32;
                    for fy in (gy - 2).min(y0 - 1)..y0 {
                        voxels.insert((x, fy, z), pick_plinth(x, fy, z).to_string());
                    }
                }
            }
        }

        // Stone tower shaft with arrow slits & intermediate timber floors
        for y in y0..=y1 {
            let is_gallery = y >= y1 - 2;
            let expand = if is_gallery && params.style != BuildingStyle::StoneKeep { 1 } else { 0 };
            for z in (z0 - expand)..=(z1 + expand) {
                for x in (x0 - expand)..=(x1 + expand) {
                    let is_x_edge = x == x0 - expand || x == x1 + expand;
                    let is_z_edge = z == z0 - expand || z == z1 + expand;
                    let is_edge = is_x_edge || is_z_edge;
                    let is_corner = is_x_edge && is_z_edge;

                    if !is_edge {
                        if (y - y0) % 4 == 0 || y == y1 {
                            voxels.insert((x, y, z), pal.floor_planks.to_string());
                        } else {
                            voxels.insert((x, y, z), "minecraft:air".to_string());
                        }
                        continue;
                    }

                    // Arrow slits on middle faces
                    let is_slit = !is_gallery
                        && y > y0 + 2
                        && y < y1 - 2
                        && (y - y0) % 4 != 0
                        && ((is_z_edge && x == cx) || (is_x_edge && z == cz));
                    if is_slit {
                        voxels.insert((x, y, z), "minecraft:glass_pane".to_string());
                    } else if is_gallery {
                        let blk = if is_corner || y == y1 {
                            pal.beam
                        } else if (x == cx || z == cz) && y == y1 - 1 {
                            "minecraft:glass_pane"
                        } else {
                            pick_wall(x, y, z)
                        };
                        voxels.insert((x, y, z), blk.to_string());
                    } else {
                        voxels.insert((x, y, z), pick_plinth(x, y, z).to_string());
                    }
                }
            }
        }

        // Pointed medieval spire roof (or crenellated battlement for StoneKeep!)
        if params.style == BuildingStyle::StoneKeep {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let is_edge = x == x0 || x == x1 || z == z0 || z == z1;
                    if is_edge && (x + z).rem_euclid(2) == 0 {
                        voxels.insert((x, y1 + 1, z), pal.plinth_alt.to_string());
                    }
                }
            }
        } else {
            let mut layer_y = y1 + 1;
            let mut rx0 = x0 - 2;
            let mut rx1 = x1 + 2;
            let mut rz0 = z0 - 2;
            let mut rz1 = z1 + 2;
            while rx0 <= rx1 && rz0 <= rz1 {
                for z in rz0..=rz1 {
                    for x in rx0..=rx1 {
                        if x == rx0 || x == rx1 || z == rz0 || z == rz1 {
                            let blk = if z == rz0 && x > rx0 && x < rx1 {
                                format!("{}[facing=south]", pal.roof_stairs)
                            } else if z == rz1 && x > rx0 && x < rx1 {
                                format!("{}[facing=north]", pal.roof_stairs)
                            } else if x == rx0 && z > rz0 && z < rz1 {
                                format!("{}[facing=east]", pal.roof_stairs)
                            } else if x == rx1 && z > rz0 && z < rz1 {
                                format!("{}[facing=west]", pal.roof_stairs)
                            } else {
                                pal.roof_solid.to_string()
                            };
                            voxels.insert((x, layer_y, z), blk);
                        }
                    }
                }
                rx0 += 1;
                rx1 -= 1;
                rz0 += 1;
                rz1 -= 1;
                layer_y += 1;
            }
            // Spire finial post
            voxels.insert((cx, layer_y, cz), pal.fence.to_string());
            voxels.insert((cx, layer_y + 1, cz), pal.fence.to_string());
        }
    }

    // Pass 6: Optional medieval stone chimney rising cleanly through the primary roof!
    if params.add_chimney_and_lanterns {
        if let Some(&(ch_x, ch_peak, ch_z)) = chimney_candidates.first() {
            for cy in (ch_peak - 3)..=(ch_peak + 2) {
                voxels.insert((ch_x, cy, ch_z), "minecraft:bricks".to_string());
            }
            voxels.insert((ch_x, ch_peak + 3, ch_z), "minecraft:stone_brick_wall".to_string());
        }
    }

    voxels
}

/// Build an overhanging pitched medieval gable roof above `(x0..=x1, base_y, z0..=z1)`.
/// Returns the peak Y coordinate of the roof ridge.
fn build_pitched_roof(
    voxels: &mut HashMap<(i32, i32, i32), String>,
    x0: i32,
    x1: i32,
    base_y: i32,
    z0: i32,
    z1: i32,
    overhang: bool,
    pal: &StylePalette,
    pick_wall: &mut impl FnMut(i32, i32, i32) -> &'static str,
) -> i32 {
    let ov = if overhang { 1 } else { 0 };
    let w_len = x1 - x0 + 1;
    let d_len = z1 - z0 + 1;
    // Run ridge along the longer horizontal axis for classic balanced proportions!
    let ridge_along_x = w_len >= d_len;
    let span = if ridge_along_x { d_len } else { w_len };
    let half_span = (span + 1) / 2;
    let mut peak_y = base_y;

    for step in 0..=(half_span + ov) {
        let ry = base_y + step - ov;
        peak_y = peak_y.max(ry);

        if ridge_along_x {
            let z_lo = z0 - ov + step;
            let z_hi = z1 + ov - step;
            if z_lo > z_hi {
                break;
            }
            // Gable end triangular walls inside the roof cavity
            if step > ov && z_lo + 1 <= z_hi - 1 {
                for &gx in &[x0, x1] {
                    for gz in (z_lo + 1)..=(z_hi - 1) {
                        let b = if gz == z_lo + 1 || gz == z_hi - 1 {
                            pal.beam
                        } else {
                            pick_wall(gx, ry, gz)
                        };
                        voxels.insert((gx, ry, gz), b.to_string());
                    }
                }
            }
            for x in (x0 - ov)..=(x1 + ov) {
                let is_gable_trim = x == x0 - ov || x == x1 + ov;
                if z_lo == z_hi {
                    // Ridge cap!
                    voxels.insert((x, ry, z_lo), pal.roof_solid.to_string());
                    voxels.insert((x, ry + 1, z_lo), pal.roof_slab.to_string());
                } else {
                    let st_n = if is_gable_trim { pal.roof_trim } else { pal.roof_stairs };
                    voxels.insert((x, ry, z_lo), format!("{st_n}[facing=south]"));
                    voxels.insert((x, ry, z_hi), format!("{st_n}[facing=north]"));
                }
            }
        } else {
            let x_lo = x0 - ov + step;
            let x_hi = x1 + ov - step;
            if x_lo > x_hi {
                break;
            }
            if step > ov && x_lo + 1 <= x_hi - 1 {
                for &gz in &[z0, z1] {
                    for gx in (x_lo + 1)..=(x_hi - 1) {
                        let b = if gx == x_lo + 1 || gx == x_hi - 1 {
                            pal.beam
                        } else {
                            pick_wall(gx, ry, gz)
                        };
                        voxels.insert((gx, ry, gz), b.to_string());
                    }
                }
            }
            for z in (z0 - ov)..=(z1 + ov) {
                let is_gable_trim = z == z0 - ov || z == z1 + ov;
                if x_lo == x_hi {
                    voxels.insert((x_lo, ry, z), pal.roof_solid.to_string());
                    voxels.insert((x_lo, ry + 1, z), pal.roof_slab.to_string());
                } else {
                    let st_w = if is_gable_trim { pal.roof_trim } else { pal.roof_stairs };
                    voxels.insert((x_lo, ry, z), format!("{st_w}[facing=east]"));
                    voxels.insert((x_hi, ry, z), format!("{st_w}[facing=west]"));
                }
            }
        }
    }

    peak_y
}

/// Apply a non-destructive Architectural Massing layer into `world.voxel_edits`.
pub fn apply_massing_layer(
    world: &mut TerrainWorld,
    params: &MassingLayerParams,
    seed: u64,
) {
    let solved = solve_massing_voxels(world, params, seed);
    for ((vx, vy, vz), bid) in solved {
        if vx >= 0
            && vx < world.width as i32
            && vz >= 0
            && vz < world.depth as i32
            && vy >= world.min_y
            && vy < world.max_y
        {
            world.voxel_edits.insert((vx, vy, vz), bid);
        }
    }
}

/// Convert a solved `MassingLayerParams` building into a standalone editable `VoxelObject`
/// (returning `(VoxelObject, world_anchor_pos)`) so users can rotate/scale or press `Tab` for Edit Mode!
pub fn convert_massing_to_voxel_object(
    world: &TerrainWorld,
    params: &MassingLayerParams,
    id: impl Into<String>,
    name: impl Into<String>,
    seed: u64,
) -> Option<(VoxelObject, [f32; 3])> {
    let solved = solve_massing_voxels(world, params, seed);
    let non_air: Vec<((i32, i32, i32), String)> = solved
        .into_iter()
        .filter(|(_, b)| b != "minecraft:air")
        .collect();
    if non_air.is_empty() {
        return None;
    }

    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut min_z = i32::MAX;
    let mut max_z = i32::MIN;
    for &((x, y, z), _) in &non_air {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    let cx = (min_x + max_x) / 2;
    let cz = (min_z + max_z) / 2;

    let cells: Vec<VoxelCell> = non_air
        .into_iter()
        .map(|((x, y, z), block_id)| VoxelCell {
            x: x - cx,
            y: y - min_y,
            z: z - cz,
            block_id,
        })
        .collect();

    let obj = VoxelObject::from_voxels(
        id,
        name,
        ObjectCategory::Structure,
        format!("Massing Solver ({})", params.style.label()),
        cells,
    );
    Some((obj, [cx as f32, min_y as f32, cz as f32]))
}
