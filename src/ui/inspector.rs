use crate::viewport::camera::OrbitCamera;
use crate::world::biomes::builtin_biomes;
use crate::world::blocks::{block_color, builtin_blocks};
use crate::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use crate::world::generators::{generate_heightfield, TerrainPreset};
use crate::world::material_rules::{MaterialRule, WeightedBlock};
use crate::world::terrain::{TerrainWorld, ViewportOverlay};
use egui::{Color32, RichText, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    AutoTexture,
    WorldAndErosion,
    LightingAndView,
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
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            tab: InspectorTab::AutoTexture,
            gen_preset: TerrainPreset::AlpineMountains,
            gen_size: 512,
            gen_seed: 42,
            hydraulic_droplets: 40_000,
            thermal_iterations: 12,
            sun_azimuth_deg: 42.0,
            sun_elevation_deg: 48.0,
            show_water: true,
            show_wireframe: false,
            show_chunk_grid: false,
        }
    }
}

pub fn draw_inspector_panel(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    camera: &mut OrbitCamera,
    status_toast: &mut String,
) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.tab, InspectorTab::AutoTexture, "Auto-Texture");
        ui.selectable_value(&mut state.tab, InspectorTab::WorldAndErosion, "Terrain");
        ui.selectable_value(&mut state.tab, InspectorTab::LightingAndView, "View");
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| match state.tab {
        InspectorTab::AutoTexture => draw_auto_texture_tab(ui, world),
        InspectorTab::WorldAndErosion => {
            draw_world_erosion_tab(ui, state, world, camera, status_toast)
        }
        InspectorTab::LightingAndView => draw_view_tab(ui, state, world, camera),
    });
}

fn draw_auto_texture_tab(ui: &mut Ui, world: &mut TerrainWorld) {
    let mut dirty = false;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Rule Stack (Top = Highest Priority)").strong());
        if ui.button("+ Add Rule").clicked() {
            world.rules.insert(0, MaterialRule::default_grass());
            dirty = true;
        }
    });
    ui.label(
        RichText::new("Evaluated live in 3D & exported identically into Minecraft .mca chunks.")
            .small()
            .weak(),
    );
    ui.add_space(4.0);

    let mut swap_op: Option<(usize, usize)> = None;
    let mut delete_idx: Option<usize> = None;
    let rule_count = world.rules.len();
    let all_blocks = builtin_blocks();
    let all_biomes = builtin_biomes();

    for (i, rule) in world.rules.iter_mut().enumerate() {
        let header_id = ui.make_persistent_id(format!("mat_rule_{i}"));
        egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            header_id,
            i == 0,
        )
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
                if rule_count > 1 && ui.small_button("X").clicked() {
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
                ui.label("Name:");
                ui.text_edit_singleline(&mut rule.name);
            });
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
                ui.label("Curvature:");
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut rule.min_curvature)
                            .speed(0.02)
                            .range(-1.0..=1.0),
                    )
                    .changed();
                ui.label("..");
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut rule.max_curvature)
                            .speed(0.02)
                            .range(-1.0..=1.0),
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                dirty |= ui.checkbox(&mut rule.above_water_only, "Above Water").changed();
                dirty |= ui.checkbox(&mut rule.underwater_only, "Underwater").changed();
            });
            ui.horizontal(|ui| {
                ui.label("Noise Mask:");
                dirty |= ui
                    .add(egui::Slider::new(&mut rule.noise_threshold, 0.0..=0.95))
                    .changed();
            });

            // Auto-Biome dropdown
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

            // Surface weighted block mix
            ui.label(RichText::new("Surface Block Mix:").small().strong());
            let mut rem_blk: Option<usize> = None;
            let pal_len = rule.surface_palette.len();
            for (bi, entry) in rule.surface_palette.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt(format!("rule_{i}_blk_{bi}"))
                        .width(135.0)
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
                        .add(
                            egui::DragValue::new(&mut entry.weight)
                                .speed(0.05)
                                .range(0.05..=5.0),
                        )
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
                ui.label("Subsurface:");
                egui::ComboBox::from_id_salt(format!("rule_{i}_sub"))
                    .width(115.0)
                    .selected_text(rule.subsurface_block.trim_start_matches("minecraft:"))
                    .show_ui(ui, |ui| {
                        for bdef in all_blocks {
                            if bdef.id == "minecraft:air" {
                                continue;
                            }
                            if ui
                                .selectable_label(rule.subsurface_block == bdef.id, &bdef.display_name)
                                .clicked()
                            {
                                rule.subsurface_block = bdef.id.clone();
                            }
                        }
                    });
                ui.label("Depth:");
                ui.add(egui::DragValue::new(&mut rule.subsurface_depth).range(1..=16));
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
        world.recompute_colors_only();
    }
}

fn draw_world_erosion_tab(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    camera: &mut OrbitCamera,
    status_toast: &mut String,
) {
    ui.group(|ui| {
        ui.label(RichText::new("Procedural World Generator").strong());
        egui::ComboBox::from_label("Preset")
            .selected_text(state.gen_preset.label())
            .show_ui(ui, |ui| {
                for &p in TerrainPreset::all() {
                    ui.selectable_value(&mut state.gen_preset, p, p.label());
                }
            });
        ui.horizontal(|ui| {
            ui.label("Size:");
            for &sz in &[256usize, 512, 1024] {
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
            .button(RichText::new("Generate New Terrain").color(Color32::from_rgb(130, 235, 165)))
            .clicked()
        {
            if state.gen_size != world.width || state.gen_size != world.depth {
                let rules = world.rules.clone();
                let sea = world.sea_level;
                *world = TerrainWorld::new(state.gen_size, state.gen_size, state.gen_preset, state.gen_seed);
                world.rules = rules;
                world.sea_level = sea;
                world.water_levels.fill(sea);
                world.recompute_all_cached();
                camera.set_perspective_preset(world.width, world.depth);
            } else {
                world.push_undo_snapshot();
                world.heights =
                    generate_heightfield(world.width, world.depth, state.gen_preset, state.gen_seed);
                world.water_levels.fill(world.sea_level);
                world.painted_blocks.fill(None);
                world.placed_objects.clear();
                world.objects_revision += 1;
                world.recompute_all_cached();
            }
            *status_toast = format!(
                "Generated {} ({}×{}, seed {})",
                state.gen_preset.label(),
                world.width,
                world.depth,
                state.gen_seed
            );
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Global Sea Level").strong());
        if ui
            .add(egui::Slider::new(&mut world.sea_level, -32.0..=180.0).text("Y Level"))
            .changed()
        {
            for wl in &mut world.water_levels {
                if *wl < world.sea_level {
                    *wl = world.sea_level;
                }
            }
            world.recompute_colors_only();
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Physical Erosion Simulators").strong());
        ui.add(
            egui::Slider::new(&mut state.hydraulic_droplets, 5_000..=120_000)
                .text("Rain Droplets"),
        );
        if ui.button("Run Hydraulic Erosion").clicked() {
            world.push_undo_snapshot();
            let params = ErosionParams {
                droplets: state.hydraulic_droplets,
                seed: rand::random(),
                ..Default::default()
            };
            apply_hydraulic_erosion(&mut world.heights, world.width, world.depth, params, None);
            world.recompute_all_cached();
            *status_toast = format!(
                "Simulated {} hydraulic erosion droplets",
                state.hydraulic_droplets
            );
        }

        ui.add_space(4.0);
        ui.add(
            egui::Slider::new(&mut state.thermal_iterations, 2..=35).text("Thermal Passes"),
        );
        if ui.button("Run Thermal Talus Erosion").clicked() {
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
            *status_toast = format!("Applied {} passes of thermal erosion", state.thermal_iterations);
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Scene Maintenance").strong());
        if ui.button("Reset Painted Block Overrides").clicked() {
            world.push_undo_snapshot();
            world.painted_blocks.fill(None);
            world.recompute_colors_only();
            *status_toast = "Cleared manual painted blocks — restored full auto-texturing".into();
        }
        if ui
            .button(format!(
                "Clear Placed 3D Objects ({})",
                world.placed_objects.len()
            ))
            .clicked()
        {
            world.push_undo_snapshot();
            world.placed_objects.clear();
            world.objects_revision += 1;
            *status_toast = "Cleared all placed 3D objects".into();
        }
    });
}

fn draw_view_tab(
    ui: &mut Ui,
    state: &mut InspectorState,
    world: &mut TerrainWorld,
    camera: &mut OrbitCamera,
) {
    ui.group(|ui| {
        ui.label(RichText::new("3D Visualization Overlay").strong());
        for mode in [
            ViewportOverlay::MinecraftBlocks,
            ViewportOverlay::SlopeHeatmap,
            ViewportOverlay::HeightContour,
            ViewportOverlay::BiomeMap,
            ViewportOverlay::Curvature,
        ] {
            if ui
                .selectable_label(world.overlay == mode, mode.label())
                .clicked()
            {
                world.overlay = mode;
                world.recompute_colors_only();
            }
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Viewport Overlays & Lighting").strong());
        ui.checkbox(&mut state.show_water, "Render Water Surface");
        ui.checkbox(&mut state.show_chunk_grid, "Show 16×16 Chunk Grid");
        ui.checkbox(&mut state.show_wireframe, "Wireframe Mesh");
        ui.add(egui::Slider::new(&mut state.sun_azimuth_deg, 0.0..=360.0).text("Sun Azimuth °"));
        ui.add(egui::Slider::new(&mut state.sun_elevation_deg, 8.0..=88.0).text("Sun Altitude °"));
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Camera Presets").strong());
        if ui.button("3D Perspective (Default)").clicked() {
            camera.set_perspective_preset(world.width, world.depth);
        }
        if ui.button("Top-Down Map (WorldPainter Style)").clicked() {
            camera.set_top_down_preset(world.width, world.depth);
        }
        if ui.button("Low Cinematic Horizon").clicked() {
            camera.set_cinematic_low_preset(world.width, world.depth);
        }
    });
}
