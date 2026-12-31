use crate::world::material_rules::spatial_hash_01;
use crate::world::splines::SplineCurve;
use crate::world::terrain::TerrainWorld;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Curated community-inspired Minecraft path block palettes.
#[derive(Debug, Clone)]
pub struct PathPalette {
    pub name: &'static str,
    pub description: &'static str,
    pub surface_blocks: &'static [(&'static str, f32)],
    pub edge_blocks: &'static [&'static str],
    pub stair_block: &'static str,
    pub slab_block: &'static str,
    pub retaining_block: &'static str,
    pub post_block: &'static str,
}

pub fn builtin_path_palettes() -> &'static [PathPalette] {
    &[
        PathPalette {
            name: "Medieval Cobblestone Trail",
            description: "Weathered cobblestone, mossy cobble, andesite, and gravel with stone wall borders.",
            surface_blocks: &[
                ("minecraft:cobblestone", 0.38),
                ("minecraft:andesite", 0.24),
                ("minecraft:gravel", 0.22),
                ("minecraft:mossy_cobblestone", 0.16),
            ],
            edge_blocks: &[
                "minecraft:coarse_dirt",
                "minecraft:mossy_cobblestone",
                "minecraft:gravel",
            ],
            stair_block: "minecraft:cobblestone_stairs",
            slab_block: "minecraft:cobblestone_slab",
            retaining_block: "minecraft:stone_bricks",
            post_block: "minecraft:stone_brick_wall",
        },
        PathPalette {
            name: "Countryside Dirt Road",
            description: "Warm village dirt paths blended with coarse dirt, packed mud, and pebbles.",
            surface_blocks: &[
                ("minecraft:dirt_path", 0.50),
                ("minecraft:coarse_dirt", 0.22),
                ("minecraft:packed_mud", 0.16),
                ("minecraft:gravel", 0.12),
            ],
            edge_blocks: &[
                "minecraft:coarse_dirt",
                "minecraft:rooted_dirt",
                "minecraft:moss_block",
            ],
            stair_block: "minecraft:oak_stairs",
            slab_block: "minecraft:oak_slab",
            retaining_block: "minecraft:cobblestone",
            post_block: "minecraft:oak_fence",
        },
        PathPalette {
            name: "Royal Stone Brick Causeway",
            description: "Polished andesite center with weathered stone bricks and mossy cracks.",
            surface_blocks: &[
                ("minecraft:stone_bricks", 0.44),
                ("minecraft:polished_andesite", 0.26),
                ("minecraft:cracked_stone_bricks", 0.18),
                ("minecraft:mossy_stone_bricks", 0.12),
            ],
            edge_blocks: &["minecraft:stone_bricks", "minecraft:mossy_stone_bricks"],
            stair_block: "minecraft:stone_brick_stairs",
            slab_block: "minecraft:stone_brick_slab",
            retaining_block: "minecraft:deepslate_bricks",
            post_block: "minecraft:stone_brick_wall",
        },
        PathPalette {
            name: "Desert Sandstone Promenade",
            description: "Sun-baked sandstone slabs, smooth sandstone, and warm terracotta accents.",
            surface_blocks: &[
                ("minecraft:smooth_sandstone", 0.48),
                ("minecraft:sandstone", 0.32),
                ("minecraft:sand", 0.12),
                ("minecraft:orange_terracotta", 0.08),
            ],
            edge_blocks: &["minecraft:sandstone", "minecraft:terracotta"],
            stair_block: "minecraft:sandstone_stairs",
            slab_block: "minecraft:sandstone_slab",
            retaining_block: "minecraft:sandstone",
            post_block: "minecraft:oak_fence",
        },
        PathPalette {
            name: "Woodland Timber Boardwalk",
            description: "Spruce and oak planks raised along woodland trails with warm lantern posts.",
            surface_blocks: &[
                ("minecraft:spruce_planks", 0.58),
                ("minecraft:oak_planks", 0.26),
                ("minecraft:stripped_spruce_log", 0.16),
            ],
            edge_blocks: &["minecraft:spruce_log", "minecraft:coarse_dirt"],
            stair_block: "minecraft:spruce_stairs",
            slab_block: "minecraft:spruce_slab",
            retaining_block: "minecraft:spruce_log",
            post_block: "minecraft:spruce_fence",
        },
        PathPalette {
            name: "Deepslate & Moss Alpine Path",
            description: "Dark cobbled deepslate, tuff, and moss for dramatic mountain passes.",
            surface_blocks: &[
                ("minecraft:cobbled_deepslate", 0.42),
                ("minecraft:tuff", 0.26),
                ("minecraft:deepslate_bricks", 0.20),
                ("minecraft:moss_block", 0.12),
            ],
            edge_blocks: &["minecraft:moss_block", "minecraft:tuff"],
            stair_block: "minecraft:deepslate_brick_stairs",
            slab_block: "minecraft:cobbled_deepslate_slab",
            retaining_block: "minecraft:deepslate_bricks",
            post_block: "minecraft:deepslate_brick_wall",
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BridgeStyle {
    StoneArch,
    TimberPlanks,
    GardenBridge,
    SteppingStones,
}

impl BridgeStyle {
    pub fn all() -> &'static [Self] {
        &[
            Self::StoneArch,
            Self::TimberPlanks,
            Self::GardenBridge,
            Self::SteppingStones,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::StoneArch => "Arched Stone",
            Self::TimberPlanks => "Timber Planks",
            Self::GardenBridge => "Garden Bridge",
            Self::SteppingStones => "Stepping Stones",
        }
    }

    fn materials(self) -> (&'static str, &'static str, &'static str, &'static str) {
        // (deck, arch/pillar, railing, trim)
        match self {
            Self::StoneArch => (
                "minecraft:cobblestone",
                "minecraft:stone_bricks",
                "minecraft:stone_brick_wall",
                "minecraft:mossy_stone_bricks",
            ),
            Self::TimberPlanks => (
                "minecraft:spruce_planks",
                "minecraft:spruce_log",
                "minecraft:spruce_fence",
                "minecraft:oak_planks",
            ),
            Self::GardenBridge => (
                "minecraft:oak_planks",
                "minecraft:mossy_stone_bricks",
                "minecraft:oak_fence",
                "minecraft:moss_block",
            ),
            Self::SteppingStones => (
                "minecraft:mossy_cobblestone",
                "minecraft:cobblestone",
                "minecraft:moss_block",
                "minecraft:andesite",
            ),
        }
    }
}

/// Interactive Path & Bridge Maker parameters (also stored inside non-destructive `PathLayer`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathDraft {
    pub spline: SplineCurve,
    /// Path width from 1 to 9 blocks
    pub width: i32,
    pub palette_idx: usize,
    pub bridge_style: BridgeStyle,
    /// Max grade (rise / run) before auto-generating winding mountain switchbacks
    pub max_grade: f32,
    pub auto_switchbacks: bool,
    /// Automatically deflect spline around steep cliffs & placed trees/objects
    pub avoid_obstacles: bool,
    pub auto_bridges: bool,
    /// Automatically convert 1-block slope steps into Minecraft stairs & slabs
    pub use_stairs_and_slabs: bool,
    pub add_props: bool,
    pub add_railings: bool,
    pub bridge_arch_height: f32,
    /// Seed for roadside props & edge weathering (updated by Shuffle button!)
    pub prop_seed: u64,
}

impl Default for PathDraft {
    fn default() -> Self {
        Self {
            spline: SplineCurve::default(),
            width: 3,
            palette_idx: 0,
            bridge_style: BridgeStyle::StoneArch,
            max_grade: 0.38,
            auto_switchbacks: true,
            avoid_obstacles: true,
            auto_bridges: true,
            use_stairs_and_slabs: true,
            add_props: true,
            add_railings: true,
            bridge_arch_height: 4.5,
            prop_seed: 101,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PathNode {
    pub pos: Vec3,
    pub dir: Vec2,
    pub is_bridge: bool,
    pub is_switchback: bool,
}

/// Compute full path spine from interactive tension spline, including obstacle deflection,
/// automatic steep-slope switchbacks, and parabolic bridge arches!
pub fn compute_path_spine(world: &TerrainWorld, draft: &PathDraft) -> Vec<PathNode> {
    if draft.spline.len() < 2 {
        return Vec::new();
    }

    // 1. Sample smooth tension-controlled spline
    let sampled = draft.spline.sample_uniform(1.0);
    if sampled.len() < 2 {
        return Vec::new();
    }

    // 2. Expand steep runs into winding switchbacks & deflect gently around steep cliffs / trees
    let mut expanded_pts: Vec<(Vec2, bool)> = Vec::new();
    let mut seg_start = 0usize;
    while seg_start < sampled.len() {
        let seg_end = (seg_start + 14).min(sampled.len() - 1);
        let a = Vec2::new(sampled[seg_start].pos.x, sampled[seg_start].pos.z);
        let b = Vec2::new(sampled[seg_end].pos.x, sampled[seg_end].pos.z);
        let delta = b - a;
        let horiz = delta.length().max(1.0);
        let ha = world.sample_height_bilinear(a.x, a.y);
        let hb = world.sample_height_bilinear(b.x, b.y);
        let grade = (hb - ha).abs() / horiz;

        if draft.auto_switchbacks && grade > draft.max_grade && horiz > 8.0 {
            let forward = delta / horiz;
            let perp = Vec2::new(-forward.y, forward.x);
            let needed_len = (hb - ha).abs() / draft.max_grade.max(0.15);
            let loops = ((needed_len / horiz) * 1.35).ceil().clamp(2.0, 6.0) as usize;
            let amp = ((needed_len - horiz) * 0.26).clamp(5.0, 22.0);
            let steps = (horiz * 2.2).ceil().max(20.0) as usize;

            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let base = a.lerp(b, t);
                let envelope = (t * std::f32::consts::PI).sin().powf(0.85);
                let wave = (t * loops as f32 * std::f32::consts::PI).sin();
                let p = base + perp * (wave * amp * envelope);
                expanded_pts.push((clamp_xz(world, p), true));
            }
        } else {
            for s in &sampled[seg_start..=seg_end] {
                let mut p = Vec2::new(s.pos.x, s.pos.z);
                if draft.avoid_obstacles {
                    p = deflect_around_obstacles(world, p, s.tangent_xz);
                }
                expanded_pts.push((clamp_xz(world, p), false));
            }
        }

        if seg_end == sampled.len() - 1 {
            break;
        }
        seg_start = seg_end;
    }

    if expanded_pts.len() < 2 {
        return Vec::new();
    }

    // 3. Resample at ~0.9 block spacing and detect water crossings
    let mut nodes: Vec<PathNode> = Vec::new();
    let mut last_pt = expanded_pts[0].0;
    let first_y = surface_or_water_y(world, last_pt.x, last_pt.y);
    nodes.push(PathNode {
        pos: Vec3::new(last_pt.x, first_y, last_pt.y),
        dir: Vec2::X,
        is_bridge: false,
        is_switchback: expanded_pts[0].1,
    });

    for &(pt, is_sw) in expanded_pts.iter().skip(1) {
        if pt.distance(last_pt) >= 0.9 {
            let ground = world.sample_height_bilinear(pt.x, pt.y);
            let water = world.effective_water_level(pt.x.round() as usize, pt.y.round() as usize);
            let over_water = draft.auto_bridges && ground < water + 0.35;
            nodes.push(PathNode {
                pos: Vec3::new(pt.x, ground.max(water + 1.0), pt.y),
                dir: (pt - last_pt).normalize_or_zero(),
                is_bridge: over_water,
                is_switchback: is_sw,
            });
            last_pt = pt;
        }
    }

    // 4. Detect deep cliff/ravine gaps for automatic bridging
    if draft.auto_bridges && nodes.len() > 6 {
        let n = nodes.len();
        let mut i = 1;
        while i + 3 < n {
            if !nodes[i].is_bridge {
                let bank_y = nodes[i - 1].pos.y;
                if nodes[i].pos.y < bank_y - 3.5 {
                    let mut j = i + 1;
                    while j < n && nodes[j].pos.y < bank_y - 2.0 && j - i < 52 {
                        j += 1;
                    }
                    if j < n && j - i >= 3 {
                        for k in i..j {
                            nodes[k].is_bridge = true;
                        }
                        i = j;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }

    // 5. Shape bridge vertical profile (parabolic arch or low stepping-stone deck)
    let mut i = 0;
    while i < nodes.len() {
        if nodes[i].is_bridge {
            let start = i;
            while i < nodes.len() && nodes[i].is_bridge {
                i += 1;
            }
            let end = i - 1;
            let left_y = if start > 0 {
                nodes[start - 1].pos.y
            } else {
                world.sea_level + 1.0
            };
            let right_y = if end + 1 < nodes.len() {
                nodes[end + 1].pos.y
            } else {
                world.sea_level + 1.0
            };
            let span = (end - start + 1) as f32;
            let is_stepping = draft.bridge_style == BridgeStyle::SteppingStones;
            let arch = if is_stepping {
                0.0
            } else {
                (draft.bridge_arch_height * (span / 18.0).clamp(0.35, 1.6)).min(12.0)
            };
            let min_clearance = if is_stepping {
                world.sea_level
            } else {
                world.sea_level + 1.5
            };

            for k in start..=end {
                let t = (k - start + 1) as f32 / (span + 1.0);
                let base_y = (left_y + (right_y - left_y) * t).max(min_clearance);
                let bump = 4.0 * t * (1.0 - t) * arch;
                nodes[k].pos.y = if is_stepping {
                    min_clearance
                } else {
                    base_y + bump
                };
            }
        } else {
            i += 1;
        }
    }

    // 6. Smooth non-bridge terrain heights
    let raw_ys: Vec<f32> = nodes.iter().map(|n| n.pos.y).collect();
    for k in 1..nodes.len().saturating_sub(1) {
        if !nodes[k].is_bridge && !nodes[k - 1].is_bridge && !nodes[k + 1].is_bridge {
            nodes[k].pos.y = raw_ys[k - 1] * 0.25 + raw_ys[k] * 0.5 + raw_ys[k + 1] * 0.25;
        }
    }

    for k in 0..nodes.len() {
        let prev = nodes[k.saturating_sub(1)].pos;
        let next = nodes[(k + 1).min(nodes.len() - 1)].pos;
        let d = Vec2::new(next.x - prev.x, next.z - prev.z).normalize_or_zero();
        if d.length_squared() > 0.01 {
            nodes[k].dir = d;
        }
    }

    nodes
}

/// Deflect a path point smoothly away from nearby steep cliffs (> 42°) or placed trees/objects.
fn deflect_around_obstacles(world: &TerrainWorld, p: Vec2, tangent: Vec2) -> Vec2 {
    let perp = Vec2::new(-tangent.y, tangent.x);
    let mut out = p;

    // 1. Check nearby placed trees/props within 3.5 blocks and nudge around them
    for inst in &world.placed_objects {
        let op = Vec2::new(inst.x, inst.z);
        let diff = out - op;
        let dist = diff.length();
        if dist < 3.5 && dist > 0.01 {
            let side = if diff.dot(perp) >= 0.0 { 1.0 } else { -1.0 };
            out += perp * (side * (3.5 - dist) * 0.85);
        }
    }

    // 2. If landing on a steep cliff (> 42°), probe +/-4 blocks laterally for a gentler shelf
    let ux = (out.x.round() as i32).clamp(0, world.width as i32 - 1) as usize;
    let uz = (out.y.round() as i32).clamp(0, world.depth as i32 - 1) as usize;
    let cur_slope = world.slopes_deg[uz * world.width + ux];
    if cur_slope > 42.0 {
        let mut best_p = out;
        let mut best_s = cur_slope;
        for &offset in &[-4.0f32, -2.5, 2.5, 4.0] {
            let cand = clamp_xz(world, out + perp * offset);
            let cx = cand.x.round() as usize;
            let cz = cand.y.round() as usize;
            let s = world.slopes_deg[cz * world.width + cx];
            if s + 6.0 < best_s {
                best_s = s;
                best_p = cand;
            }
        }
        out = best_p;
    }

    out
}

fn clamp_xz(world: &TerrainWorld, p: Vec2) -> Vec2 {
    Vec2::new(
        p.x.clamp(2.0, (world.width - 3) as f32),
        p.y.clamp(2.0, (world.depth - 3) as f32),
    )
}

fn surface_or_water_y(world: &TerrainWorld, x: f32, z: f32) -> f32 {
    let g = world.sample_height_bilinear(x, z);
    let w = world.effective_water_level(x.round() as usize, z.round() as usize);
    g.max(w)
}

/// Result of evaluating a Path/Bridge (used both for live translucent Ghost Preview AND non-destructive layer composition!).
pub struct PathBuildOutput {
    pub height_edits: HashMap<(usize, usize), f32>,
    pub paint_edits: HashMap<(usize, usize), String>,
    pub voxel_edits: HashMap<(i32, i32, i32), String>,
    pub ghost_preview: Vec<([i32; 3], [f32; 3])>,
}

/// Evaluate all blocks for a Path & Bridge draft without mutating the world (enables Ghost Preview + Non-Destructive Layer Stack!).
pub fn evaluate_path(world: &TerrainWorld, draft: &PathDraft) -> PathBuildOutput {
    let mut out = PathBuildOutput {
        height_edits: HashMap::new(),
        paint_edits: HashMap::new(),
        voxel_edits: HashMap::new(),
        ghost_preview: Vec::new(),
    };

    let nodes = compute_path_spine(world, draft);
    if nodes.is_empty() {
        return out;
    }

    let palettes = builtin_path_palettes();
    let palette = &palettes[draft.palette_idx.min(palettes.len() - 1)];
    let (br_deck, br_pillar, br_rail, br_trim) = draft.bridge_style.materials();

    let width = draft.width.clamp(1, 9);
    let half_lo = -(width / 2);
    let half_hi = (width - 1) / 2;
    let seed_u32 = (draft.prop_seed & 0xFFFF_FFFF) as u32;

    for (ni, node) in nodes.iter().enumerate() {
        let perp = Vec2::new(-node.dir.y, node.dir.x);
        let deck_y = node.pos.y.round() as i32;
        let prev_y = if ni > 0 {
            nodes[ni - 1].pos.y.round() as i32
        } else {
            deck_y
        };
        let next_y = if ni + 1 < nodes.len() {
            nodes[ni + 1].pos.y.round() as i32
        } else {
            deck_y
        };
        let climbing_step = next_y > deck_y || deck_y > prev_y;
        let facing = cardinal_facing(node.dir);

        if node.is_bridge {
            if draft.bridge_style == BridgeStyle::SteppingStones {
                // Organic spaced stepping stones across water!
                if ni % 2 == 0 {
                    for offset in half_lo..=half_hi {
                        if offset.abs() > 1 {
                            continue;
                        }
                        let wx = (node.pos.x + perp.x * offset as f32).round() as i32;
                        let wz = (node.pos.z + perp.y * offset as f32).round() as i32;
                        if !in_bounds(world, wx, wz) {
                            continue;
                        }
                        let blk = if spatial_hash_01(wx as u32, wz as u32, seed_u32.wrapping_add(13)) < 0.55 {
                            "minecraft:mossy_cobblestone"
                        } else {
                            "minecraft:andesite"
                        };
                        let ground = world.height_at(wx as usize, wz as usize).floor() as i32;
                        for py in ground..=deck_y {
                            out.voxel_edits.insert((wx, py, wz), blk.to_string());
                        }
                        out.ghost_preview.push(([wx, deck_y, wz], [0.30, 0.96, 0.62]));
                    }
                }
                continue;
            }

            // Full 3D Bridge (Stone Arch / Timber Planks / Garden Bridge)
            let edge_lo = half_lo - 1;
            let edge_hi = half_hi + 1;
            for offset in edge_lo..=edge_hi {
                let wx = (node.pos.x + perp.x * offset as f32).round() as i32;
                let wz = (node.pos.z + perp.y * offset as f32).round() as i32;
                if !in_bounds(world, wx, wz) {
                    continue;
                }
                let is_edge = offset == edge_lo || offset == edge_hi;
                if is_edge {
                    out.voxel_edits.insert((wx, deck_y, wz), br_pillar.to_string());
                    out.voxel_edits.insert((wx, deck_y - 1, wz), br_trim.to_string());
                    out.ghost_preview.push(([wx, deck_y, wz], [0.26, 0.96, 0.55]));

                    if draft.add_railings {
                        out.voxel_edits.insert((wx, deck_y + 1, wz), br_rail.to_string());
                        if draft.bridge_style == BridgeStyle::GardenBridge && ni % 4 == 2 {
                            out.voxel_edits.insert(
                                (wx, deck_y + 2, wz),
                                "minecraft:azalea_leaves[persistent=true]".to_string(),
                            );
                        }
                        if draft.add_props && ni % 7 == 0 {
                            out.voxel_edits.insert((wx, deck_y + 2, wz), br_rail.to_string());
                            out.voxel_edits
                                .insert((wx, deck_y + 3, wz), "minecraft:lantern".to_string());
                        }
                    }

                    if ni % 8 == 0 {
                        let ground_y = world.height_at(wx as usize, wz as usize).floor() as i32;
                        for py in ground_y..deck_y - 1 {
                            out.voxel_edits.insert((wx, py, wz), br_pillar.to_string());
                        }
                    }
                } else {
                    let deck_blk = if draft.use_stairs_and_slabs && climbing_step {
                        palette.slab_block
                    } else {
                        br_deck
                    };
                    out.voxel_edits.insert((wx, deck_y, wz), deck_blk.to_string());
                    out.voxel_edits.insert((wx, deck_y - 1, wz), br_pillar.to_string());
                    for clear_y in 1..=4 {
                        out.voxel_edits
                            .insert((wx, deck_y + clear_y, wz), "minecraft:air".to_string());
                    }
                    out.ghost_preview.push(([wx, deck_y, wz], [0.26, 0.96, 0.55]));
                }
            }
        } else {
            // Natural weathered path + stair/slab slope transitions + roadside prop scatter!
            for offset in (half_lo - 1)..=(half_hi + 1) {
                let wx = (node.pos.x + perp.x * offset as f32).round() as i32;
                let wz = (node.pos.z + perp.y * offset as f32).round() as i32;
                if !in_bounds(world, wx, wz) {
                    continue;
                }
                let ux = wx as usize;
                let uz = wz as usize;
                let is_outer = offset < half_lo || offset > half_hi;
                let h_noise = spatial_hash_01(wx as u32, wz as u32, seed_u32.wrapping_add(773));

                if is_outer {
                    // Weathered edge blocks
                    if h_noise < 0.45 && !palette.edge_blocks.is_empty() {
                        let e_idx = (spatial_hash_01(
                            wx as u32,
                            wz as u32,
                            seed_u32.wrapping_add(911),
                        ) * palette.edge_blocks.len() as f32) as usize;
                        let blk = palette.edge_blocks[e_idx.min(palette.edge_blocks.len() - 1)];
                        out.paint_edits.insert((ux, uz), blk.to_string());
                    }

                    // Shufflable roadside props: lanterns, bushes, mossy rocks, fences!
                    if draft.add_props && ni % 5 == 0 {
                        let prop_roll = spatial_hash_01(
                            wx as u32,
                            wz as u32,
                            seed_u32.wrapping_add(4099),
                        );
                        let ground = world.height_at(ux, uz).round() as i32;
                        if prop_roll < 0.14 {
                            // Lantern post
                            out.voxel_edits
                                .insert((wx, ground + 1, wz), palette.post_block.to_string());
                            out.voxel_edits
                                .insert((wx, ground + 2, wz), palette.post_block.to_string());
                            out.voxel_edits
                                .insert((wx, ground + 3, wz), "minecraft:lantern".to_string());
                        } else if prop_roll < 0.28 {
                            // Roadside bush
                            out.voxel_edits.insert(
                                (wx, ground + 1, wz),
                                "minecraft:oak_leaves[persistent=true]".to_string(),
                            );
                        } else if prop_roll < 0.38 {
                            // Mossy roadside boulder
                            out.voxel_edits.insert(
                                (wx, ground + 1, wz),
                                "minecraft:mossy_cobblestone".to_string(),
                            );
                        } else if prop_roll < 0.46 {
                            // Rustic fence post
                            out.voxel_edits
                                .insert((wx, ground + 1, wz), palette.post_block.to_string());
                        }
                    }
                    continue;
                }

                let old_y = world.height_at(ux, uz).round() as i32;
                let chosen_blk = if draft.use_stairs_and_slabs && climbing_step {
                    format!("{}[facing={}]", palette.stair_block, facing)
                } else {
                    pick_weighted(palette.surface_blocks, wx as u32, wz as u32, seed_u32).to_string()
                };

                if node.is_switchback || (draft.use_stairs_and_slabs && climbing_step) {
                    if deck_y > old_y {
                        for fill_y in old_y..deck_y {
                            out.voxel_edits
                                .insert((wx, fill_y, wz), palette.retaining_block.to_string());
                        }
                    } else if old_y > deck_y {
                        for cut_y in (deck_y + 1)..=(old_y + 3) {
                            out.voxel_edits
                                .insert((wx, cut_y, wz), "minecraft:air".to_string());
                        }
                    }
                    out.voxel_edits.insert((wx, deck_y, wz), chosen_blk);
                    if draft.add_railings
                        && (offset == half_lo || offset == half_hi)
                        && deck_y > old_y + 1
                    {
                        out.voxel_edits
                            .insert((wx, deck_y + 1, wz), palette.post_block.to_string());
                    }
                    let col = if node.is_switchback {
                        [1.0, 0.78, 0.22]
                    } else {
                        [0.24, 0.88, 1.0]
                    };
                    out.ghost_preview.push(([wx, deck_y, wz], col));
                } else {
                    out.height_edits.insert((ux, uz), deck_y as f32);
                    out.paint_edits.insert((ux, uz), chosen_blk);
                    out.ghost_preview.push(([wx, deck_y, wz], [0.24, 0.88, 1.0]));
                }
            }
        }
    }

    out
}

/// Legacy direct bake helper (used by tests & one-off baking).
pub fn bake_path_to_world(world: &mut TerrainWorld, draft: &PathDraft) -> usize {
    let eval = evaluate_path(world, draft);
    let total = eval.height_edits.len() + eval.paint_edits.len() + eval.voxel_edits.len();
    if total == 0 {
        return 0;
    }
    world.push_undo_snapshot();
    for ((x, z), h) in eval.height_edits {
        let idx = z * world.width + x;
        world.base_heights[idx] = h;
    }
    for ((x, z), blk) in eval.paint_edits {
        let idx = z * world.width + x;
        world.base_painted_blocks[idx] = Some(blk);
    }
    for ((x, y, z), blk) in eval.voxel_edits {
        world.base_voxel_edits.insert((x, y, z), blk);
    }
    world.recompose_layers();
    total
}

#[inline]
fn in_bounds(world: &TerrainWorld, wx: i32, wz: i32) -> bool {
    wx >= 1 && wx < world.width as i32 - 1 && wz >= 1 && wz < world.depth as i32 - 1
}

#[inline]
fn cardinal_facing(dir: Vec2) -> &'static str {
    if dir.x.abs() >= dir.y.abs() {
        if dir.x >= 0.0 {
            "east"
        } else {
            "west"
        }
    } else if dir.y >= 0.0 {
        "south"
    } else {
        "north"
    }
}

fn pick_weighted(list: &[(&'static str, f32)], x: u32, z: u32, seed: u32) -> &'static str {
    let total: f32 = list.iter().map(|(_, w)| *w).sum();
    let r = spatial_hash_01(x, z, seed.wrapping_add(31337)) * total;
    let mut acc = 0.0;
    for &(blk, w) in list {
        acc += w;
        if r <= acc {
            return blk;
        }
    }
    list.first().map(|(b, _)| *b).unwrap_or("minecraft:cobblestone")
}
