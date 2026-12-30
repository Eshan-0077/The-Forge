use crate::tools::{BrushSettings, EditorMode};
use crate::viewport::camera::OrbitCamera;
use crate::viewport::textures::MinecraftTextureAtlas;
use crate::world::biomes::builtin_biomes;
use crate::world::blocks::{block_color, builtin_blocks};
use crate::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use crate::world::generators::{generate_heightfield, TerrainPreset};
use crate::world::material_rules::{MaterialRule, WeightedBlock};
use crate::world::terrain::{TerrainWorld, ViewportOverlay, WeatherMode};
use egui::{Color32, RichText, Ui};
use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    SceneObject,
    AutoTexture,
    WorldAndOcean,
    ViewAndTextures,
}

pub struct InspectorState {
    pub tab: InspectorTab,
    pub gen_preset: TerrainPreset,
    pub gen_size: usize,
    pub gen_seed: u32,
    pub hydraulic_droplets: usize,
    pub thermal_iterations: usize,
    pub sun_azimuth_deg: f32,
    pub sun_elevation_deg: f32,
    pub show_water: bool,
    pub show_wireframe: bool,
    pub show_chunk_grid: bool,
    pub uniform_scale_lock: bool,
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            tab: InspectorTab::SceneObject,
            gen_preset: TerrainPreset::FlatGrassY64,
            gen_size: 256,
            gen_seed: 42,
            hydraulic_droplets: 25_000,
            thermal_iterations: 10,
            sun_azimuth_deg: 38.0,
            sun_elevation_deg: 54.0,
            show_water: true,
            show_wireframe: false,
            show_chunk_grid: false,
            uniform_scale_lock: true,
        }
    }
}

pub fn draw_inspector_panel(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    brush: &mut BrushSettings,
    camera: &mut OrbitCamera,
    atlas: &mut MinecraftTextureAtlas,
    status_toast: &mut String,
) {
    // 1. Top Half: Blender-style Scene Outliner!
    ui.label(
        RichText::new(format!(
            "Scene Outliner ({} 3D objects)",
            world.scene_objects.len()
        ))
        .strong()
        .color(Color32::from_rgb(245, 198, 120)),
    );
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(16, 19, 25))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("scene_outliner_scroll")
                .max_height(135.0)
                .show(ui, |ui| {
                    if world.scene_objects.is_empty() {
                        ui.label(
                            RichText::new(
                                "No 3D models in scene yet. Use '3D Model / Select' or 'Assets' to place .obj / .glb / .schem models.",
                            )
                            .small()
                            .weak(),
                        );
                    } else {
                        let mut select_uid: Option<u64> = None;
                        let mut toggle_vis: Option<u64> = None;
                        let mut delete_uid: Option<u64> = None;
                        let mut focus_pos: Option<Vec3> = None;

                        for sobj in &world.scene_objects {
                            let selected = world.selected_scene_uid == Some(sobj.uid);
                            ui.horizontal(|ui| {
                                let eye_txt = if sobj.visible { "👁" } else { "○" };
                                if ui.small_button(eye_txt).clicked() {
                                    toggle_vis = Some(sobj.uid);
                                }
                                if ui.selectable_label(selected, &sobj.name).clicked() {
                                    select_uid = Some(sobj.uid);
                                    state.tab = InspectorTab::SceneObject;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("×").on_hover_text("Delete").clicked() {
                                            delete_uid = Some(sobj.uid);
                                        }
                                        if ui.small_button("◎").on_hover_text("Focus Camera").clicked() {
                                            focus_pos = Some(Vec3::from_array(sobj.position));
                                        }
                                    },
                                );
                            });
                        }

                        if let Some(uid) = select_uid {
                            world.selected_scene_uid = Some(uid);
                        }
                        if let Some(uid) = toggle_vis {
                            if let Some(o) = world.scene_objects.iter_mut().find(|o| o.uid == uid) {
                                o.visible = !o.visible;
                                world.objects_revision += 1;
                            }
                        }
                        if let Some(uid) = delete_uid {
                            world.push_undo_snapshot();
                            world.scene_objects.retain(|o| o.uid != uid);
                            if world.selected_scene_uid == Some(uid) {
                                world.selected_scene_uid = None;
                                brush.mode = EditorMode::ObjectMode;
                            }
                            world.objects_revision += 1;
                            *status_toast = "Removed object from scene".into();
                        }
                        if let Some(p) = focus_pos {
                            camera.target = p + Vec3::new(0.0, 6.0, 0.0);
                            camera.distance = camera.distance.min(72.0);
                        }
                    }
                });
        });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.tab, InspectorTab::SceneObject, "Object");
        ui.selectable_value(&mut state.tab, InspectorTab::AutoTexture, "Rules");
        ui.selectable_value(&mut state.tab, InspectorTab::WorldAndOcean, "World");
        ui.selectable_value(&mut state.tab, InspectorTab::ViewAndTextures, "View");
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| match state.tab {
        InspectorTab::SceneObject => {
            draw_scene_object_tab(ui, state, world, brush, status_toast)
        }
        InspectorTab::AutoTexture => draw_auto_texture_tab(ui, world),
        InspectorTab::WorldAndOcean => {
            draw_world_ocean_tab(ui, state, world, camera, status_toast)
        }
        InspectorTab::ViewAndTextures => {
            draw_view_textures_tab(ui, state, world, camera, atlas, status_toast)
        }
    });
}

fn draw_scene_object_tab(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    brush: &mut BrushSettings,
    status_toast: &mut String,
) {
    let Some(uid) = world.selected_scene_uid else {
        ui.label(
            RichText::new(
                "Select a 3D model or schematic in the Outliner (or click it in the 3D viewport) to move, rotate, scale, remap blocks, or press Tab to edit its voxels directly.",
            )
            .weak(),
        );
        return;
    };

    let Some(idx) = world.scene_objects.iter().position(|o| o.uid == uid) else {
        return;
    };

    let mut changed = false;
    let mut snap_to_ground = false;
    let mut duplicate = false;
    let mut bake = false;

    // Mode toggle banner (Blender Object Mode vs Tab Edit Mode!)
    ui.group(|ui| {
        ui.horizontal(|ui| {
            let in_edit = brush.mode == EditorMode::EditMode;
            if ui
                .button(
                    RichText::new(if in_edit {
                        "Exit Edit Mode (Tab)"
                    } else {
                        "Enter Voxel Edit Mode (Tab)"
                    })
                    .strong()
                    .color(if in_edit {
                        Color32::from_rgb(255, 200, 95)
                    } else {
                        Color32::from_rgb(130, 235, 165)
                    }),
                )
                .clicked()
            {
                brush.mode = if in_edit {
                    EditorMode::ObjectMode
                } else {
                    EditorMode::EditMode
                };
            }
        });
    });

    ui.add_space(4.0);
    {
        let obj = &mut world.scene_objects[idx];
        ui.horizontal(|ui| {
            ui.label("Name:");
            ui.text_edit_singleline(&mut obj.name);
        });

        ui.add_space(4.0);
        ui.label(RichText::new("Transform (Position / Rotation / Scale)").strong());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pos").strong());
            ui.label(RichText::new("X").color(Color32::from_rgb(245, 100, 100)));
            changed |= ui
                .add(egui::DragValue::new(&mut obj.position[0]).speed(0.5))
                .changed();
            ui.label(RichText::new("Y").color(Color32::from_rgb(110, 235, 120)));
            changed |= ui
                .add(egui::DragValue::new(&mut obj.position[1]).speed(0.5))
                .changed();
            ui.label(RichText::new("Z").color(Color32::from_rgb(110, 165, 250)));
            changed |= ui
                .add(egui::DragValue::new(&mut obj.position[2]).speed(0.5))
                .changed();
        });

        ui.horizontal(|ui| {
            ui.label(RichText::new("Rot°").strong());
            ui.label("X");
            changed |= ui
                .add(egui::DragValue::new(&mut obj.rotation_deg[0]).speed(1.5).range(-180.0..=180.0))
                .changed();
            ui.label("Y");
            changed |= ui
                .add(egui::DragValue::new(&mut obj.rotation_deg[1]).speed(1.5).range(-180.0..=180.0))
                .changed();
            ui.label("Z");
            changed |= ui
                .add(egui::DragValue::new(&mut obj.rotation_deg[2]).speed(1.5).range(-180.0..=180.0))
                .changed();
        });
        ui.horizontal(|ui| {
            if ui.small_button("Yaw -90°").clicked() {
                obj.rotation_deg[1] = (obj.rotation_deg[1] - 90.0).rem_euclid(360.0);
                changed = true;
            }
            if ui.small_button("Yaw +90°").clicked() {
                obj.rotation_deg[1] = (obj.rotation_deg[1] + 90.0).rem_euclid(360.0);
                changed = true;
            }
            if ui.small_button("Reset Rot").clicked() {
                obj.rotation_deg = [0.0, 0.0, 0.0];
                changed = true;
            }
        });

        ui.checkbox(&mut state.uniform_scale_lock, "Uniform Scale");
        if state.uniform_scale_lock {
            let mut uni = obj.scale[0];
            if ui
                .add(egui::Slider::new(&mut uni, 0.2..=5.0).text("Scale"))
                .changed()
            {
                obj.scale = [uni, uni, uni];
                changed = true;
            }
        } else {
            ui.horizontal(|ui| {
                ui.label("Scale");
                changed |= ui
                    .add(egui::DragValue::new(&mut obj.scale[0]).speed(0.05).range(0.1..=6.0))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut obj.scale[1]).speed(0.05).range(0.1..=6.0))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut obj.scale[2]).speed(0.05).range(0.1..=6.0))
                    .changed();
            });
        }

        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut obj.mirror_x, "Mirror X").changed();
            changed |= ui.checkbox(&mut obj.mirror_z, "Mirror Z").changed();
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Snap to Ground").clicked() {
                snap_to_ground = true;
            }
            if ui.button("Duplicate").clicked() {
                duplicate = true;
            }
            if ui
                .button(RichText::new("Bake to World").color(Color32::from_rgb(245, 198, 120)))
                .clicked()
            {
                bake = true;
            }
        });
    }

    if snap_to_ground {
        let px = world.scene_objects[idx].position[0];
        let pz = world.scene_objects[idx].position[2];
        let gy = world.sample_height_bilinear(px, pz).round() + 1.0;
        world.scene_objects[idx].position[1] = gy;
        changed = true;
    }

    if duplicate {
        world.push_undo_snapshot();
        let mut copy = world.scene_objects[idx].clone();
        let new_uid = world.next_scene_uid;
        world.next_scene_uid += 1;
        copy.uid = new_uid;
        copy.name = format!("{} Copy", copy.name);
        copy.position[0] += 8.0;
        world.scene_objects.push(copy);
        world.selected_scene_uid = Some(new_uid);
        changed = true;
        *status_toast = "Duplicated 3D object".into();
    }

    if bake {
        world.bake_scene_object(uid);
        brush.mode = EditorMode::ObjectMode;
        *status_toast = "Baked 3D object permanently into terrain voxels!".into();
        return;
    }

    // Live Block Material Remapper (swap any block in the 3D model cleanly!)
    ui.separator();
    ui.label(RichText::new("Block Material Remapper").strong());
    let unique_blocks = world.scene_objects[idx].unique_block_ids(&world.objects);
    let all_blocks = builtin_blocks();
    for orig_blk in unique_blocks.into_iter().take(12) {
        let current_target = world.scene_objects[idx]
            .block_remaps
            .get(&orig_blk)
            .cloned()
            .unwrap_or_else(|| orig_blk.clone());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(orig_blk.trim_start_matches("minecraft:"))
                    .small()
                    .weak(),
            );
            ui.label("→");
            egui::ComboBox::from_id_salt(format!("remap_{uid}_{orig_blk}"))
                .width(120.0)
                .selected_text(current_target.trim_start_matches("minecraft:"))
                .show_ui(ui, |ui| {
                    for bdef in all_blocks {
                        if bdef.id == "minecraft:air" {
                            continue;
                        }
                        if ui
                            .selectable_label(current_target == bdef.id, &bdef.display_name)
                            .clicked()
                        {
                            if bdef.id == orig_blk {
                                world.scene_objects[idx].block_remaps.remove(&orig_blk);
                            } else {
                                world.scene_objects[idx]
                                    .block_remaps
                                    .insert(orig_blk.clone(), bdef.id.clone());
                            }
                            changed = true;
                        }
                    }
                });
        });
    }

    if changed {
        world.objects_revision += 1;
    }
}

fn draw_auto_texture_tab(ui: &mut Ui, world: &mut TerrainWorld) {
    let mut dirty = false;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Auto-Texture Rules").strong());
        if ui.button("+ Add Rule").clicked() {
            world.rules.insert(0, MaterialRule::default_grass());
            dirty = true;
        }
    });
    ui.add_space(4.0);

    let mut swap_op: Option<(usize, usize)> = None;
    let mut delete_idx: Option<usize> = None;
    let rule_count = world.rules.len();
    let all_blocks = builtin_blocks();
    let all_biomes = builtin_biomes();

    for (i, rule) in world.rules.iter_mut().enumerate() {
        let header_id = ui.make_persistent_id(format!("mat_rule_{i}"));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), header_id, false)
            .show_header(ui, |ui| {
                if ui.checkbox(&mut rule.enabled, "").changed() {
                    dirty = true;
                }
                if let Some(first) = rule.surface_palette.first() {
                    let c = block_color(&first.block_id);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        Color32::from_rgb(
                            (c[0] * 255.0) as u8,
                            (c[1] * 255.0) as u8,
                            (c[2] * 255.0) as u8,
                        ),
                    );
                }
                ui.label(RichText::new(&rule.name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if rule_count > 1 && ui.small_button("×").clicked() {
                        delete_idx = Some(i);
                    }
                    if i + 1 < rule_count && ui.small_button("v").clicked() {
                        swap_op = Some((i, i + 1));
                    }
                    if i > 0 && ui.small_button("^").clicked() {
                        swap_op = Some((i, i - 1));
                    }
                });
            })
            .body(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Height Y:");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut rule.min_height).range(-64.0..=320.0))
                        .changed();
                    ui.label("..");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut rule.max_height).range(-64.0..=320.0))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Slope °:");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut rule.min_slope).range(0.0..=90.0))
                        .changed();
                    ui.label("..");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut rule.max_slope).range(0.0..=90.0))
                        .changed();
                });
                ui.horizontal(|ui| {
                    dirty |= ui.checkbox(&mut rule.above_water_only, "Above Water").changed();
                    dirty |= ui.checkbox(&mut rule.underwater_only, "Underwater").changed();
                });

                let mut rem_blk: Option<usize> = None;
                let pal_len = rule.surface_palette.len();
                for (bi, entry) in rule.surface_palette.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt(format!("rule_{i}_blk_{bi}"))
                            .width(125.0)
                            .selected_text(entry.block_id.trim_start_matches("minecraft:"))
                            .show_ui(ui, |ui| {
                                for bdef in all_blocks {
                                    if bdef.id == "minecraft:air" {
                                        continue;
                                    }
                                    if ui
                                        .selectable_label(entry.block_id == bdef.id, &bdef.display_name)
                                        .clicked()
                                    {
                                        entry.block_id = bdef.id.clone();
                                        dirty = true;
                                    }
                                }
                            });
                        dirty |= ui
                            .add(egui::DragValue::new(&mut entry.weight).speed(0.05).range(0.05..=5.0))
                            .changed();
                        if pal_len > 1 && ui.small_button("-").clicked() {
                            rem_blk = Some(bi);
                        }
                    });
                }
                if let Some(ri) = rem_blk {
                    rule.surface_palette.remove(ri);
                    dirty = true;
                }
                if ui.small_button("+ Add Mix Block").clicked() {
                    rule.surface_palette
                        .push(WeightedBlock::new("minecraft:andesite", 0.25));
                    dirty = true;
                }

                ui.horizontal(|ui| {
                    ui.label("Auto-Biome:");
                    let current_label = rule
                        .auto_biome
                        .and_then(|idx| all_biomes.get(idx as usize))
                        .map(|b| b.name.as_str())
                        .unwrap_or("Keep Painted");
                    egui::ComboBox::from_id_salt(format!("rule_biome_{i}"))
                        .selected_text(current_label)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(rule.auto_biome.is_none(), "Keep Painted").clicked() {
                                rule.auto_biome = None;
                                dirty = true;
                            }
                            for b in all_biomes {
                                if ui
                                    .selectable_label(rule.auto_biome == Some(b.index), &b.name)
                                    .clicked()
                                {
                                    rule.auto_biome = Some(b.index);
                                    dirty = true;
                                }
                            }
                        });
                });
            });
    }

    if let Some((a, b)) = swap_op {
        world.rules.swap(a, b);
        dirty = true;
    }
    if let Some(di) = delete_idx {
        world.rules.remove(di);
        dirty = true;
    }
    if dirty {
        world.recompute_resolved_blocks_all();
    }
}

fn draw_world_ocean_tab(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    camera: &mut OrbitCamera,
    status_toast: &mut String,
) {
    ui.group(|ui| {
        ui.label(RichText::new("Ocean & Water Table (WorldPainter Style)").strong());
        if ui
            .checkbox(
                &mut world.auto_ocean,
                "Auto-fill Ocean below Sea Level",
            )
            .changed()
        {
            if !world.auto_ocean {
                world.water_levels.fill(-64.0);
            } else {
                world.water_levels.fill(world.sea_level);
            }
            world.recompute_resolved_blocks_all();
        }
        if ui
            .add(egui::Slider::new(&mut world.sea_level, -32.0..=160.0).text("Sea Level Y"))
            .changed()
        {
            if world.auto_ocean {
                world.water_levels.fill(world.sea_level);
            }
            world.recompute_resolved_blocks_all();
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Quick Terrain Generator").strong());
        egui::ComboBox::from_label("Preset")
            .selected_text(state.gen_preset.label())
            .show_ui(ui, |ui| {
                for &p in TerrainPreset::all() {
                    ui.selectable_value(&mut state.gen_preset, p, p.label());
                }
            });
        ui.horizontal(|ui| {
            ui.label("Size:");
            for &sz in &[128usize, 256, 512] {
                ui.selectable_value(&mut state.gen_size, sz, format!("{sz}×{sz}"));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Seed:");
            ui.add(egui::DragValue::new(&mut state.gen_seed));
            if ui.button("Random").clicked() {
                state.gen_seed = rand::random::<u32>() % 100_000;
            }
        });
        if ui
            .button(RichText::new("Generate Terrain").color(Color32::from_rgb(130, 235, 165)))
            .clicked()
        {
            let auto_ocean = world.auto_ocean;
            let sea = world.sea_level;
            if state.gen_size != world.width || state.gen_size != world.depth {
                *world = TerrainWorld::new_configured(
                    state.gen_size,
                    state.gen_size,
                    state.gen_preset,
                    state.gen_seed,
                    sea,
                    auto_ocean,
                    0,
                );
                camera.set_perspective_preset(world.width, world.depth);
            } else {
                world.push_undo_snapshot();
                world.heights =
                    generate_heightfield(world.width, world.depth, state.gen_preset, state.gen_seed);
                world.water_levels.fill(if auto_ocean { sea } else { -64.0 });
                world.painted_blocks.fill(None);
                world.voxel_edits.clear();
                world.placed_objects.clear();
                world.objects_revision += 1;
                world.recompute_all_cached();
            }
            *status_toast = format!("Generated {} ({}×{})", state.gen_preset.label(), world.width, world.depth);
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Physical Erosion").strong());
        ui.add(egui::Slider::new(&mut state.hydraulic_droplets, 5_000..=100_000).text("Droplets"));
        if ui.button("Run Hydraulic Erosion").clicked() {
            world.push_undo_snapshot();
            let params = ErosionParams {
                droplets: state.hydraulic_droplets,
                seed: rand::random(),
                ..Default::default()
            };
            apply_hydraulic_erosion(&mut world.heights, world.width, world.depth, params, None);
            world.recompute_all_cached();
            *status_toast = format!("Simulated {} hydraulic droplets", state.hydraulic_droplets);
        }
        ui.add(egui::Slider::new(&mut state.thermal_iterations, 2..=30).text("Thermal Passes"));
        if ui.button("Run Thermal Erosion").clicked() {
            world.push_undo_snapshot();
            apply_thermal_erosion(
                &mut world.heights,
                world.width,
                world.depth,
                state.thermal_iterations,
                0.85,
                0.32,
            );
            world.recompute_all_cached();
            *status_toast = format!("Applied {} thermal erosion passes", state.thermal_iterations);
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Cleanup").strong());
        if ui.button("Clear Paths & 3D Voxel Edits").clicked() {
            world.push_undo_snapshot();
            world.voxel_edits.clear();
            world.mark_all_dirty();
            *status_toast = "Cleared 3D voxel edits & bridges".into();
        }
        if ui.button("Reset Painted Blocks").clicked() {
            world.push_undo_snapshot();
            world.painted_blocks.fill(None);
            world.recompute_resolved_blocks_all();
            *status_toast = "Restored rule-based auto-texturing".into();
        }
        if ui
            .button(format!("Clear Scattered Props ({})", world.placed_objects.len()))
            .clicked()
        {
            world.push_undo_snapshot();
            world.placed_objects.clear();
            world.objects_revision += 1;
            *status_toast = "Cleared scattered props".into();
        }
    });
}

fn draw_view_textures_tab(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    camera: &mut OrbitCamera,
    atlas: &mut MinecraftTextureAtlas,
    status_toast: &mut String,
) {
    ui.group(|ui| {
        ui.label(RichText::new("Minecraft Block Textures").strong());
        ui.label(RichText::new(&atlas.source_label).small().color(Color32::from_rgb(130, 235, 165)));
        if ui.button("Auto-Load Installed Minecraft Vanilla .jar").clicked() {
            match atlas.try_load_installed_minecraft() {
                Ok(n) => *status_toast = format!("Loaded {n} authentic vanilla Minecraft textures!"),
                Err(e) => *status_toast = e,
            }
        }
        if ui.button("Load Resource Pack (.zip / .jar)...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Minecraft Jar or Resource Pack", &["jar", "zip"])
                .pick_file()
            {
                match atlas.load_from_zip_or_jar(&path) {
                    Ok(n) => *status_toast = format!("Loaded {n} textures from {}", path.display()),
                    Err(e) => *status_toast = format!("Texture load failed: {e}"),
                }
            }
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Atmosphere & Weather Preview").strong());
        egui::ComboBox::from_label("Weather")
            .selected_text(world.weather_mode.label())
            .show_ui(ui, |ui| {
                for &w in WeatherMode::all() {
                    ui.selectable_value(&mut world.weather_mode, w, w.label());
                }
            });
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("3D Visualization Overlay").strong());
        for mode in [
            ViewportOverlay::MinecraftBlocks,
            ViewportOverlay::SlopeHeatmap,
            ViewportOverlay::HeightContour,
            ViewportOverlay::BiomeMap,
        ] {
            if ui.selectable_label(world.overlay == mode, mode.label()).clicked() {
                world.overlay = mode;
                world.mark_all_dirty();
            }
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Viewport Overlays & Sun").strong());
        ui.checkbox(&mut state.show_water, "Render Water");
        ui.checkbox(&mut state.show_chunk_grid, "Show 16×16 Chunk Grid");
        ui.checkbox(&mut state.show_wireframe, "Wireframe Mesh");
        ui.add(egui::Slider::new(&mut state.sun_azimuth_deg, 0.0..=360.0).text("Sun Azimuth °"));
        ui.add(egui::Slider::new(&mut state.sun_elevation_deg, 10.0..=88.0).text("Sun Altitude °"));
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Camera Presets").strong());
        if ui.button("3D Perspective").clicked() {
            camera.set_perspective_preset(world.width, world.depth);
        }
        if ui.button("Top-Down Map").clicked() {
            camera.set_top_down_preset(world.width, world.depth);
        }
        if ui.button("Low Horizon").clicked() {
            camera.set_cinematic_low_preset(world.width, world.depth);
        }
    });
}
