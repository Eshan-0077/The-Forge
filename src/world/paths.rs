use crate::world::material_rules::spatial_hash_01;
use crate::world::terrain::TerrainWorld;
use glam::{Vec2, Vec3};

/// Curated community-inspired Minecraft path block palettes.
#[derive(Debug, Clone)]
pub struct PathPalette {
    pub name: &'static str,
    pub description: &'static str,
    /// Weighted surface blocks for the path deck
    pub surface_blocks: &'static [(&'static str, f32)],
    /// Border / edge weathering blocks
    pub edge_blocks: &'static [&'static str],
    /// Retaining wall & support material when cutting into a steep slope
    pub retaining_block: &'static str,
    /// Post block for spaced roadside lanterns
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
            edge_blocks: &["minecraft:coarse_dirt", "minecraft:mossy_cobblestone", "minecraft:gravel"],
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
            edge_blocks: &["minecraft:coarse_dirt", "minecraft:rooted_dirt", "minecraft:moss_block"],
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
            retaining_block: "minecraft:deepslate_bricks",
            post_block: "minecraft:deepslate_brick_wall",
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStyle {
    StoneArch,
    TimberTruss,
    DeepslateViaduct,
    SandstoneBridge,
}

impl BridgeStyle {
    pub fn all() -> &'static [Self] {
        &[
            Self::StoneArch,
            Self::TimberTruss,
            Self::DeepslateViaduct,
            Self::SandstoneBridge,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::StoneArch => "Stone Arch Bridge",
            Self::TimberTruss => "Timber & Spruce Bridge",
            Self::DeepslateViaduct => "Deepslate Viaduct",
            Self::SandstoneBridge => "Sandstone Arch Bridge",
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
            Self::TimberTruss => (
                "minecraft:spruce_planks",
                "minecraft:spruce_log",
                "minecraft:spruce_fence",
                "minecraft:oak_planks",
            ),
            Self::DeepslateViaduct => (
                "minecraft:deepslate_tiles",
                "minecraft:deepslate_bricks",
                "minecraft:deepslate_brick_wall",
                "minecraft:polished_andesite",
            ),
            Self::SandstoneBridge => (
                "minecraft:smooth_sandstone",
                "minecraft:sandstone",
                "minecraft:oak_fence",
                "minecraft:terracotta",
            ),
        }
    }
}

/// Interactive Path & Bridge Maker draft configuration.
#[derive(Debug, Clone)]
pub struct PathDraft {
    pub waypoints: Vec<Vec3>,
    pub width: i32,
    pub palette_idx: usize,
    pub bridge_style: BridgeStyle,
    /// Max grade (rise / run) before auto-generating winding mountain switchbacks (0.38 ≈ 21°)
    pub max_grade: f32,
    pub auto_switchbacks: bool,
    pub auto_bridges: bool,
    pub add_lanterns: bool,
    pub add_railings: bool,
    pub bridge_arch_height: f32,
}

impl Default for PathDraft {
    fn default() -> Self {
        Self {
            waypoints: Vec::new(),
            width: 3,
            palette_idx: 0,
            bridge_style: BridgeStyle::StoneArch,
            max_grade: 0.38,
            auto_switchbacks: true,
            auto_bridges: true,
            add_lanterns: true,
            add_railings: true,
            bridge_arch_height: 4.5,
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

/// Compute the full path spine including automatic steep-slope winding switchbacks and bridge arches.
pub fn compute_path_spine(world: &TerrainWorld, draft: &PathDraft) -> Vec<PathNode> {
    if draft.waypoints.len() < 2 {
        return Vec::new();
    }

    // 1. Expand steep segments into winding S-curve switchbacks!
    let mut expanded_pts: Vec<(Vec2, bool)> = Vec::new();
    for seg in draft.waypoints.windows(2) {
        let a = Vec2::new(seg[0].x, seg[0].z);
        let b = Vec2::new(seg[1].x, seg[1].z);
        let delta = b - a;
        let horiz = delta.length().max(1.0);
        let ha = world.sample_height_bilinear(a.x, a.y);
        let hb = world.sample_height_bilinear(b.x, b.y);
        let grade = (hb - ha).abs() / horiz;

        let forward = delta / horiz;
        let perp = Vec2::new(-forward.y, forward.x);

        if draft.auto_switchbacks && grade > draft.max_grade && horiz > 8.0 {
            // Compute how many winding S-bends are needed to keep climb comfortable
            let needed_len = (hb - ha).abs() / draft.max_grade.max(0.15);
            let loops = ((needed_len / horiz) * 1.4).ceil().clamp(2.0, 7.0) as usize;
            let amp = ((needed_len - horiz) * 0.28).clamp(6.0, 26.0);
            let steps = (horiz * 2.5).ceil().max(24.0) as usize;

            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let base = a.lerp(b, t);
                // Smooth envelope = 0 at start & end so switchbacks connect seamlessly
                let envelope = (t * std::f32::consts::PI).sin().powf(0.85);
                let wave = (t * loops as f32 * std::f32::consts::PI).sin();
                let p = base + perp * (wave * amp * envelope);
                let clamped = Vec2::new(
                    p.x.clamp(2.0, (world.width - 3) as f32),
                    p.y.clamp(2.0, (world.depth - 3) as f32),
                );
                expanded_pts.push((clamped, true));
            }
        } else {
            let steps = (horiz * 1.5).ceil().max(6.0) as usize;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let p = a.lerp(b, t);
                expanded_pts.push((p, false));
            }
        }
    }

    if expanded_pts.len() < 2 {
        return Vec::new();
    }

    // 2. Resample uniformly (~1.0 block spacing) and evaluate ground + water heights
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
            let over_water = draft.auto_bridges && ground < water + 0.4;
            nodes.push(PathNode {
                pos: Vec3::new(pt.x, ground.max(water + 1.0), pt.y),
                dir: (pt - last_pt).normalize_or_zero(),
                is_bridge: over_water,
                is_switchback: is_sw,
            });
            last_pt = pt;
        }
    }

    // 3. Detect deep ravine crossings (ground dips sharply below straight line between solid banks)
    if draft.auto_bridges && nodes.len() > 6 {
        let n = nodes.len();
        let mut i = 1;
        while i + 3 < n {
            if !nodes[i].is_bridge {
                let bank_y = nodes[i - 1].pos.y;
                if nodes[i].pos.y < bank_y - 3.5 {
                    // Find far bank returning near bank_y
                    let mut j = i + 1;
                    while j < n && nodes[j].pos.y < bank_y - 2.0 && j - i < 48 {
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

    // 4. Shape smooth parabolic bridge arches across every contiguous bridge span!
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
                world.sea_level + 2.0
            };
            let right_y = if end + 1 < nodes.len() {
                nodes[end + 1].pos.y
            } else {
                world.sea_level + 2.0
            };
            let span = (end - start + 1) as f32;
            let arch = (draft.bridge_arch_height * (span / 18.0).clamp(0.35, 1.6)).min(12.0);
            let min_clearance = world.sea_level + 2.0;

            for k in start..=end {
                let t = (k - start + 1) as f32 / (span + 1.0);
                let base_y = (left_y + (right_y - left_y) * t).max(min_clearance);
                let bump = 4.0 * t * (1.0 - t) * arch;
                nodes[k].pos.y = base_y + bump;
            }
        } else {
            i += 1;
        }
    }

    // 5. Smooth non-bridge terrain Y slightly so walking paths don't jitter jaggedly
    let raw_ys: Vec<f32> = nodes.iter().map(|n| n.pos.y).collect();
    for k in 1..nodes.len().saturating_sub(1) {
        if !nodes[k].is_bridge && !nodes[k - 1].is_bridge && !nodes[k + 1].is_bridge {
            nodes[k].pos.y = raw_ys[k - 1] * 0.25 + raw_ys[k] * 0.5 + raw_ys[k + 1] * 0.25;
        }
    }

    // Recompute clean tangent directions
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

fn surface_or_water_y(world: &TerrainWorld, x: f32, z: f32) -> f32 {
    let g = world.sample_height_bilinear(x, z);
    let w = world.effective_water_level(x.round() as usize, z.round() as usize);
    g.max(w)
}

/// Bake the planned path (including winding mountain retaining walls & arched bridges) directly into the world!
pub fn bake_path_to_world(world: &mut TerrainWorld, draft: &PathDraft) -> usize {
    let nodes = compute_path_spine(world, draft);
    if nodes.is_empty() {
        return 0;
    }

    world.push_undo_snapshot();
    let palettes = builtin_path_palettes();
    let palette = &palettes[draft.palette_idx.min(palettes.len() - 1)];
    let (br_deck, br_pillar, br_rail, br_trim) = draft.bridge_style.materials();

    let half_w = (draft.width.max(2) / 2) as i32;
    let mut blocks_placed = 0usize;
    let mut min_bx = world.width - 1;
    let mut max_bx = 0usize;
    let mut min_bz = world.depth - 1;
    let mut max_bz = 0usize;

    for (ni, node) in nodes.iter().enumerate() {
        let perp = Vec2::new(-node.dir.y, node.dir.x);
        let deck_y = node.pos.y.round() as i32;

        if node.is_bridge {
            // Build detailed 3D arched Minecraft bridge!
            let total_half = half_w + 1;
            for offset in -total_half..=total_half {
                let wx = (node.pos.x + perp.x * offset as f32).round() as i32;
                let wz = (node.pos.z + perp.y * offset as f32).round() as i32;
                if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1 {
                    continue;
                }
                min_bx = min_bx.min(wx as usize);
                max_bx = max_bx.max(wx as usize);
                min_bz = min_bz.min(wz as usize);
                max_bz = max_bz.max(wz as usize);

                let is_edge = offset.abs() == total_half;
                if is_edge {
                    // Structural side beam + parapet railing + lanterns
                    world.set_voxel_edit(wx, deck_y, wz, br_pillar);
                    world.set_voxel_edit(wx, deck_y - 1, wz, br_trim);
                    blocks_placed += 2;
                    if draft.add_railings {
                        world.set_voxel_edit(wx, deck_y + 1, wz, br_rail);
                        blocks_placed += 1;
                        if draft.add_lanterns && ni % 7 == 0 {
                            world.set_voxel_edit(wx, deck_y + 2, wz, br_rail);
                            world.set_voxel_edit(wx, deck_y + 3, wz, "minecraft:lantern");
                            blocks_placed += 2;
                        }
                    }
                    // Support piers running straight down to seabed / canyon floor every 8 blocks!
                    if ni % 8 == 0 {
                        let ground_y = world.height_at(wx as usize, wz as usize).floor() as i32;
                        for py in ground_y..deck_y - 1 {
                            world.set_voxel_edit(wx, py, wz, br_pillar);
                            blocks_placed += 1;
                        }
                    }
                } else {
                    // Bridge walkable deck + solid arch underside + clear headroom
                    world.set_voxel_edit(wx, deck_y, wz, br_deck);
                    world.set_voxel_edit(wx, deck_y - 1, wz, br_pillar);
                    for clear_y in 1..=4 {
                        world.set_voxel_edit(wx, deck_y + clear_y, wz, "minecraft:air");
                    }
                    blocks_placed += 2;
                }
            }
        } else {
            // Build natural weathered path + switchback hillside cut & retaining wall!
            for offset in -(half_w + 1)..=(half_w + 1) {
                let wx = (node.pos.x + perp.x * offset as f32).round() as i32;
                let wz = (node.pos.z + perp.y * offset as f32).round() as i32;
                if wx < 1 || wx >= world.width as i32 - 1 || wz < 1 || wz >= world.depth as i32 - 1 {
                    continue;
                }
                let ux = wx as usize;
                let uz = wz as usize;
                min_bx = min_bx.min(ux);
                max_bx = max_bx.max(ux);
                min_bz = min_bz.min(uz);
                max_bz = max_bz.max(uz);

                let is_outer_fringe = offset.abs() > half_w;
                let h_noise = spatial_hash_01(wx as u32, wz as u32, 773);

                if is_outer_fringe {
                    // Organic weathered edge scatter + roadside lanterns on switchbacks/corners
                    if h_noise < 0.42 && !palette.edge_blocks.is_empty() {
                        let e_idx = (spatial_hash_01(wx as u32, wz as u32, 911)
                            * palette.edge_blocks.len() as f32) as usize;
                        let blk = palette.edge_blocks[e_idx.min(palette.edge_blocks.len() - 1)];
                        let idx = uz * world.width + ux;
                        world.painted_blocks[idx] = Some(blk.to_string());
                        blocks_placed += 1;
                    }
                    if draft.add_lanterns && offset == half_w + 1 && ni % 11 == 0 {
                        let ground = world.height_at(ux, uz).round() as i32;
                        world.set_voxel_edit(wx, ground + 1, wz, palette.post_block);
                        world.set_voxel_edit(wx, ground + 2, wz, palette.post_block);
                        world.set_voxel_edit(wx, ground + 3, wz, "minecraft:lantern");
                        blocks_placed += 3;
                    }
                    continue;
                }

                // Level the roadbed to deck_y, build retaining wall if raised above hillside!
                let idx = uz * world.width + ux;
                let old_y = world.heights[idx].round() as i32;
                let chosen_blk = pick_weighted(palette.surface_blocks, wx as u32, wz as u32);

                if node.is_switchback {
                    // Cut/fill cleanly into the steep mountainside with stone retaining walls
                    if deck_y > old_y {
                        for fill_y in old_y..deck_y {
                            world.set_voxel_edit(wx, fill_y, wz, palette.retaining_block);
                            blocks_placed += 1;
                        }
                    } else if old_y > deck_y {
                        for cut_y in (deck_y + 1)..=(old_y + 3) {
                            world.set_voxel_edit(wx, cut_y, wz, "minecraft:air");
                        }
                    }
                    world.set_voxel_edit(wx, deck_y, wz, chosen_blk);
                    if draft.add_railings && offset.abs() == half_w && deck_y > old_y + 1 {
                        world.set_voxel_edit(wx, deck_y + 1, wz, palette.post_block);
                        blocks_placed += 1;
                    }
                } else {
                    world.heights[idx] = deck_y as f32;
                    world.painted_blocks[idx] = Some(chosen_blk.to_string());
                }
                blocks_placed += 1;
            }
        }
    }

    if min_bx <= max_bx && min_bz <= max_bz {
        world.recompute_region(min_bx, max_bx, min_bz, max_bz);
    }
    blocks_placed
}

fn pick_weighted(list: &[(&'static str, f32)], x: u32, z: u32) -> &'static str {
    let total: f32 = list.iter().map(|(_, w)| *w).sum();
    let r = spatial_hash_01(x, z, 31337) * total;
    let mut acc = 0.0;
    for &(blk, w) in list {
        acc += w;
        if r <= acc {
            return blk;
        }
    }
    list.first().map(|(b, _)| *b).unwrap_or("minecraft:cobblestone")
}
