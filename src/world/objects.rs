use crate::world::blocks::block_color;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

/// A single voxel inside a 3D schematic / object asset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxelCell {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectCategory {
    Tree,
    Rock,
    Ruin,
    Structure,
    CustomSchematic,
}

impl ObjectCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "Trees & Flora",
            Self::Rock => "Rocks & Boulders",
            Self::Ruin => "Ruins & Props",
            Self::Structure => "Structures",
            Self::CustomSchematic => "Imported Schematics",
        }
    }
}

/// Reusable 3D Minecraft voxel object (from `.schem`, `.schematic`, `.bo2`, or procedural preset).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxelObject {
    pub id: String,
    pub name: String,
    pub category: ObjectCategory,
    pub source: String,
    pub voxels: Vec<VoxelCell>,
    pub min_bounds: [i32; 3],
    pub max_bounds: [i32; 3],
    /// Representative preview color for 3D scatter icons / bounding volumes
    pub accent_color: [f32; 3],
}

impl VoxelObject {
    pub fn from_voxels(
        id: impl Into<String>,
        name: impl Into<String>,
        category: ObjectCategory,
        source: impl Into<String>,
        voxels: Vec<VoxelCell>,
    ) -> Self {
        let mut min_b = [i32::MAX; 3];
        let mut max_b = [i32::MIN; 3];
        let mut color_sum = [0.0f32; 3];
        let mut count = 0.0f32;

        for v in &voxels {
            min_b[0] = min_b[0].min(v.x);
            min_b[1] = min_b[1].min(v.y);
            min_b[2] = min_b[2].min(v.z);
            max_b[0] = max_b[0].max(v.x);
            max_b[1] = max_b[1].max(v.y);
            max_b[2] = max_b[2].max(v.z);
            let c = block_color(&v.block_id);
            color_sum[0] += c[0];
            color_sum[1] += c[1];
            color_sum[2] += c[2];
            count += 1.0;
        }

        if voxels.is_empty() {
            min_b = [0, 0, 0];
            max_b = [0, 0, 0];
        }

        let accent_color = if count > 0.0 {
            [
                color_sum[0] / count,
                color_sum[1] / count,
                color_sum[2] / count,
            ]
        } else {
            [0.4, 0.7, 0.4]
        };

        Self {
            id: id.into(),
            name: name.into(),
            category,
            source: source.into(),
            voxels,
            min_bounds: min_b,
            max_bounds: max_b,
            accent_color,
        }
    }

    pub fn dimensions(&self) -> [i32; 3] {
        [
            (self.max_bounds[0] - self.min_bounds[0] + 1).max(0),
            (self.max_bounds[1] - self.min_bounds[1] + 1).max(0),
            (self.max_bounds[2] - self.min_bounds[2] + 1).max(0),
        ]
    }
}

/// An instance of a `VoxelObject` placed on the terrain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlacedObject {
    pub object_id: String,
    pub x: f32,
    pub z: f32,
    /// Rotation in 90-degree increments (0, 1, 2, 3)
    pub rotation: u8,
    /// Vertical sink offset (negative embeds roots into slopes)
    pub y_offset: i32,
}

impl PlacedObject {
    /// Rotate local `(dx, dz)` around origin by `self.rotation * 90°`.
    #[inline]
    pub fn rotate_xz(&self, dx: i32, dz: i32) -> (i32, i32) {
        match self.rotation & 3 {
            0 => (dx, dz),
            1 => (-dz, dx),
            2 => (-dx, -dz),
            _ => (dz, -dx),
        }
    }
}

/// Build the rich built-in procedural 3D object library (trees, rocks, ruins, structures).
pub fn builtin_voxel_objects() -> Vec<VoxelObject> {
    vec![
        generate_alpine_spruce("alpine_spruce", "Alpine Spruce Pine", 101),
        generate_oak_tree("custom_oak", "Ancient Broadleaf Oak", 202),
        generate_cherry_tree("cherry_blossom", "Cherry Blossom Tree", 303),
        generate_jungle_giant("jungle_canopy", "Jungle Canopy Giant", 404),
        generate_mossy_boulder("mossy_boulder", "Mossy Granite Boulder", 505),
        generate_basalt_spire("basalt_spire", "Volcanic Basalt Spire", 606),
        generate_ancient_ruin("ancient_arch", "Ancient Stone Ruin Arch", 707),
        generate_watchtower("stone_watchtower", "Medieval Watchtower", 808),
        generate_giant_mushroom("giant_mushroom", "Fantasy Giant Mushroom", 909),
        generate_amethyst_cluster("amethyst_cluster", "Amethyst Crystal Spire", 1010),
    ]
}

fn generate_alpine_spruce(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let height = 16;

    // Trunk + roots
    for y in -2..height {
        voxels.push(VoxelCell {
            x: 0,
            y,
            z: 0,
            block_id: "minecraft:spruce_log".into(),
        });
    }
    for (rx, rz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        voxels.push(VoxelCell {
            x: rx,
            y: 0,
            z: rz,
            block_id: "minecraft:spruce_log".into(),
        });
        voxels.push(VoxelCell {
            x: rx,
            y: -1,
            z: rz,
            block_id: "minecraft:spruce_log".into(),
        });
    }

    // Layered conical needles
    for y in 3..=height + 2 {
        let t = (y - 3) as f32 / (height as f32);
        let tier_wave = if y % 2 == 0 { 1.0 } else { 0.68 };
        let radius = ((1.0 - t) * 4.4 * tier_wave).max(0.4);
        let r_ceil = radius.ceil() as i32;
        for dx in -r_ceil..=r_ceil {
            for dz in -r_ceil..=r_ceil {
                if dx == 0 && dz == 0 && y < height {
                    continue;
                }
                let dist = ((dx * dx + dz * dz) as f32).sqrt();
                if dist <= radius + rng.gen_range(-0.25..0.25) {
                    voxels.push(VoxelCell {
                        x: dx,
                        y,
                        z: dz,
                        block_id: "minecraft:spruce_leaves[persistent=true]".into(),
                    });
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in Procedural", voxels)
}

fn generate_oak_tree(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    // Thick gnarled base + trunk
    for y in -2..8 {
        voxels.push(VoxelCell { x: 0, y, z: 0, block_id: "minecraft:oak_log".into() });
        if y <= 2 {
            for (rx, rz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                if y <= 0 || rng.gen_bool(0.45) {
                    voxels.push(VoxelCell { x: rx, y, z: rz, block_id: "minecraft:oak_log".into() });
                }
            }
        }
    }

    // Branch clusters + leaf crowns
    let crowns = [
        (0, 9, 0, 3.6f32),
        (-2, 7, 1, 2.7),
        (2, 8, -1, 2.8),
        (1, 7, 2, 2.5),
        (-1, 8, -2, 2.4),
    ];
    for &(cx, cy, cz, rad) in &crowns {
        // Connect branch
        let steps = 4;
        for s in 1..=steps {
            let bx = (cx * s) / steps;
            let by = 5 + ((cy - 5) * s) / steps;
            let bz = (cz * s) / steps;
            voxels.push(VoxelCell { x: bx, y: by, z: bz, block_id: "minecraft:oak_log".into() });
        }
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    let dist = ((dx * dx + (dy * dy) * 2 + dz * dz) as f32).sqrt();
                    if dist <= rad + rng.gen_range(-0.35..0.25) {
                        let leaf = if rng.gen_bool(0.82) {
                            "minecraft:oak_leaves[persistent=true]"
                        } else {
                            "minecraft:azalea_leaves[persistent=true]"
                        };
                        voxels.push(VoxelCell {
                            x: cx + dx,
                            y: cy + dy,
                            z: cz + dz,
                            block_id: leaf.into(),
                        });
                    }
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in Procedural", voxels)
}

fn generate_cherry_tree(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    // Sweeping angled trunk
    for y in -1..7 {
        let lean_x = if y > 3 { 1 } else { 0 };
        voxels.push(VoxelCell {
            x: lean_x,
            y,
            z: 0,
            block_id: "minecraft:cherry_log".into(),
        });
    }
    let canopies = [(1, 8, 0, 3.4f32), (-2, 7, 1, 2.7), (3, 7, -1, 2.6), (0, 6, 2, 2.3)];
    for &(cx, cy, cz, rad) in &canopies {
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dy in -2..=2 {
                for dz in -r..=r {
                    let dist = ((dx * dx + dy * dy * 3 + dz * dz) as f32).sqrt();
                    if dist <= rad + rng.gen_range(-0.2..0.3) {
                        voxels.push(VoxelCell {
                            x: cx + dx,
                            y: cy + dy,
                            z: cz + dz,
                            block_id: "minecraft:cherry_leaves[persistent=true]".into(),
                        });
                    }
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in Procedural", voxels)
}

fn generate_jungle_giant(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    // 2x2 towering trunk
    for y in -2..19 {
        for dx in 0..=1 {
            for dz in 0..=1 {
                voxels.push(VoxelCell {
                    x: dx,
                    y,
                    z: dz,
                    block_id: "minecraft:jungle_log".into(),
                });
            }
        }
    }
    // Wide flat rainforest canopy
    for dy in -1..=3 {
        let rad = match dy {
            -1 => 4.2f32,
            0 => 5.6,
            1 => 5.0,
            2 => 3.5,
            _ => 2.0,
        };
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dz in -r..=r {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= rad + rng.gen_range(-0.35..0.35) {
                    voxels.push(VoxelCell {
                        x: dx,
                        y: 18 + dy,
                        z: dz,
                        block_id: "minecraft:jungle_leaves[persistent=true]".into(),
                    });
                }
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in Procedural", voxels)
}

fn generate_mossy_boulder(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    for dx in -3..=3 {
        for dy in -2..=3 {
            for dz in -3..=3 {
                let dist = ((dx * dx) as f32 / 8.5 + (dy * dy) as f32 / 5.0 + (dz * dz) as f32 / 7.5).sqrt();
                if dist <= 1.0 + rng.gen_range(-0.12..0.12) {
                    let block = if dy >= 2 {
                        "minecraft:moss_block"
                    } else if rng.gen_bool(0.35) {
                        "minecraft:mossy_cobblestone"
                    } else if rng.gen_bool(0.5) {
                        "minecraft:andesite"
                    } else {
                        "minecraft:stone"
                    };
                    voxels.push(VoxelCell { x: dx, y: dy, z: dz, block_id: block.into() });
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Rock, "Built-in Procedural", voxels)
}

fn generate_basalt_spire(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let h = 13;
    for y in -2..h {
        let t = (y + 2) as f32 / (h + 2) as f32;
        let rad = (1.0 - t) * 2.6 + 0.5;
        let r = rad.ceil() as i32;
        for dx in -r..=r {
            for dz in -r..=r {
                let d = ((dx * dx + dz * dz) as f32).sqrt();
                if d <= rad + rng.gen_range(-0.2..0.2) {
                    let blk = if y < 2 && rng.gen_bool(0.25) {
                        "minecraft:magma_block"
                    } else if rng.gen_bool(0.6) {
                        "minecraft:basalt"
                    } else {
                        "minecraft:blackstone"
                    };
                    voxels.push(VoxelCell { x: dx, y, z: dz, block_id: blk.into() });
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Rock, "Built-in Procedural", voxels)
}

fn generate_ancient_ruin(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();
    let pick_brick = |rng: &mut StdRng| -> String {
        match rng.gen_range(0..4) {
            0 => "minecraft:mossy_stone_bricks".into(),
            1 => "minecraft:cracked_stone_bricks".into(),
            _ => "minecraft:stone_bricks".into(),
        }
    };

    // Two weathered pillars + crumbling arch lintel
    for &px in &[-3, 3] {
        for y in -2..=7 {
            for dx in 0..=1 {
                for dz in 0..=1 {
                    if y == 7 && rng.gen_bool(0.35) {
                        continue;
                    }
                    voxels.push(VoxelCell {
                        x: px + dx,
                        y,
                        z: dz,
                        block_id: pick_brick(&mut rng),
                    });
                }
            }
        }
    }
    for x in -3..=4 {
        for y in 6..=8 {
            if y == 8 && (x == 0 || x == 1) {
                continue; // broken keystone gap
            }
            voxels.push(VoxelCell { x, y, z: 0, block_id: pick_brick(&mut rng) });
            if rng.gen_bool(0.75) {
                voxels.push(VoxelCell { x, y, z: 1, block_id: pick_brick(&mut rng) });
            }
        }
    }

    VoxelObject::from_voxels(id, name, ObjectCategory::Ruin, "Built-in Procedural", voxels)
}

fn generate_watchtower(id: &str, name: &str, seed: u64) -> VoxelObject {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut voxels = Vec::new();

    for y in -2i32..=12 {
        let half: i32 = if y >= 10 { 3 } else { 2 };
        for x in -half..=half {
            for z in -half..=half {
                let is_edge = x.abs() == half || z.abs() == half;
                let is_floor = y == 0 || y == 5 || y == 10;
                if y == 12 && !((x + z).rem_euclid(2) == 0 && is_edge) {
                    continue; // Crenellations
                }
                if is_edge || is_floor {
                    // Doorway
                    if x == 0 && z == half && (1..=2).contains(&y) {
                        continue;
                    }
                    let blk = if is_floor && !is_edge {
                        "minecraft:spruce_planks"
                    } else if y < 2 {
                        "minecraft:deepslate_bricks"
                    } else if rng.gen_bool(0.25) {
                        "minecraft:mossy_stone_bricks"
                    } else {
                        "minecraft:stone_bricks"
                    };
                    voxels.push(VoxelCell { x, y, z, block_id: blk.into() });
                }
            }
        }
    }
    // Beacon lantern at top center
    voxels.push(VoxelCell { x: 0, y: 11, z: 0, block_id: "minecraft:lantern".into() });

    VoxelObject::from_voxels(id, name, ObjectCategory::Structure, "Built-in Procedural", voxels)
}

fn generate_giant_mushroom(id: &str, name: &str, _seed: u64) -> VoxelObject {
    let mut voxels = Vec::new();
    for y in -1..7 {
        voxels.push(VoxelCell { x: 0, y, z: 0, block_id: "minecraft:mushroom_stem".into() });
    }
    for dx in -3..=3 {
        for dz in -3..=3 {
            let d = ((dx * dx + dz * dz) as f32).sqrt();
            if d <= 3.2 {
                let y = if d <= 1.8 { 8 } else { 7 };
                voxels.push(VoxelCell {
                    x: dx,
                    y,
                    z: dz,
                    block_id: "minecraft:red_mushroom_block".into(),
                });
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Tree, "Built-in Procedural", voxels)
}

fn generate_amethyst_cluster(id: &str, name: &str, _seed: u64) -> VoxelObject {
    let mut voxels = Vec::new();
    let shards = [(0, 0, 8, 1.4f32), (-2, 1, 5, 1.0), (2, -1, 6, 1.1), (1, 2, 4, 0.9)];
    for &(sx, sz, h, rad) in &shards {
        for y in -1..h {
            let r = ((1.0 - (y as f32 / h as f32)) * rad).ceil() as i32;
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx * dx + dz * dz <= r * r {
                        voxels.push(VoxelCell {
                            x: sx + dx,
                            y,
                            z: sz + dz,
                            block_id: "minecraft:amethyst_block".into(),
                        });
                    }
                }
            }
        }
    }
    VoxelObject::from_voxels(id, name, ObjectCategory::Rock, "Built-in Procedural", voxels)
}
