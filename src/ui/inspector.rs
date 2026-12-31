use crate::tools::{BrushSettings, EditorMode};
use crate::viewport::camera::OrbitCamera;
use crate::viewport::textures::MinecraftTextureAtlas;
use crate::world::biomes::builtin_biomes;
use crate::world::blocks::{block_color, builtin_blocks};
use crate::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use crate::world::generators::{generate_heightfield, TerrainPreset};
use crate::world::groves::GroveScatterParams;
use crate::world::landforms::{GeologicalLandformsParams, PadShape};
use crate::world::layers::{AutoPolishParams, LayerKind};
use crate::world::massing::{convert_massing_to_voxel_object, BuildingStyle};
use crate::world::material_rules::{MaterialRule, WeightedBlock};
use crate::world::objects::GroveCategory;
use crate::world::paths::{builtin_path_palettes, BridgeStyle};
use crate::world::terraces::ContourFieldsParams;
use crate::world::terrain::{
    snap_world_size_pow2, world_grid_and_scale, TerrainWorld, ViewportOverlay, WeatherMode,
    MAX_WORLD_SIZE_EXP, MIN_WORLD_SIZE_EXP,
};
use egui::{Color32, RichText, Ui};
use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Layers,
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
            tab: InspectorTab::Layers,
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
                                "No 3D models in scene yet. Use '3D Model / Select' or 'Asset Library' to place .obj / .glb / .schem models.",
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
        ui.selectable_value(
            &mut state.tab,
            InspectorTab::Layers,
            format!("Layers ({})", world.layers.len()),
        );
        ui.selectable_value(&mut state.tab, InspectorTab::SceneObject, "Object");
        ui.selectable_value(&mut state.tab, InspectorTab::AutoTexture, "Rules");
        ui.selectable_value(&mut state.tab, InspectorTab::WorldAndOcean, "World");
        ui.selectable_value(&mut state.tab, InspectorTab::ViewAndTextures, "View");
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| match state.tab {
        InspectorTab::Layers => draw_layers_tab(ui, world, status_toast),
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

fn draw_layers_tab(ui: &mut Ui, world: &mut TerrainWorld, status_toast: &mut String) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("World Layer Stack")
                .strong()
                .color(Color32::from_rgb(130, 235, 165)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!world.layers.is_empty(), egui::Button::new("Flatten"))
                .on_hover_text("Bake all enabled layers permanently into the base terrain")
                .clicked()
            {
                world.flatten_layers_into_base();
                *status_toast = "Flattened all layers into base terrain".into();
            }
        });
    });

    ui.horizontal_wrapped(|ui| {
        if ui
            .small_button(RichText::new("+ Fields & Terraces").color(Color32::from_rgb(245, 215, 105)))
            .on_hover_text("Add contour-following Rice Terraces, Wheat Fields, and Wildflowers")
            .clicked()
        {
            let seed = rand::random::<u64>() % 100_000 + 1;
            let n = world.layers.len() + 1;
            world.add_layer(
                format!("Fields & Terraces #{n}"),
                LayerKind::ContourFields(ContourFieldsParams::default()),
                seed,
            );
            *status_toast = "Added non-destructive Contour Fields & Terraces layer".into();
        }
        if ui
            .small_button(RichText::new("+ 3D Landforms").color(Color32::from_rgb(215, 165, 255)))
            .on_hover_text("Add 3D SDF Outcrops, Monoliths, Overhanging Cliffs & Natural Arches")
            .clicked()
        {
            let seed = rand::random::<u64>() % 100_000 + 1;
            let n = world.layers.len() + 1;
            world.add_layer(
                format!("3D Landforms #{n}"),
                LayerKind::GeologicalLandforms(GeologicalLandformsParams::default()),
                seed,
            );
            *status_toast = "Added 3D SDF Geological Landforms layer".into();
        }
        if ui
            .small_button(RichText::new("+ Grove Scatter").color(Color32::from_rgb(130, 235, 130)))
            .on_hover_text("Add a procedural woodland/prop grove layer from your Asset & Grove Library")
            .clicked()
        {
            let seed = rand::random::<u64>() % 100_000 + 1;
            let n = world.layers.len() + 1;
            world.add_layer(
                format!("Oak Grove #{n}"),
                LayerKind::GroveScatter(GroveScatterParams::default()),
                seed,
            );
            *status_toast = "Added non-destructive Grove Scatter layer".into();
        }
        if ui
            .small_button(RichText::new("+ Auto-Polish").color(Color32::from_rgb(140, 220, 255)))
            .on_hover_text("Add spike smoothing + natural rock & biome foliage scatter")
            .clicked()
        {
            let seed = rand::random::<u64>() % 100_000 + 1;
            let n = world.layers.len() + 1;
            world.add_layer(
                format!("Auto-Polish #{n}"),
                LayerKind::AutoPolish(AutoPolishParams::default()),
                seed,
            );
            *status_toast = "Added non-destructive Auto-Polish layer".into();
        }
    });

    ui.label(
        RichText::new("Toggle, reorder, or tune parametric layers non-destructively.")
            .small()
            .weak(),
    );
    ui.add_space(4.0);

    if world.layers.is_empty() {
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(18, 22, 29))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "No layers yet. Add parametric layers above, or place a Spline River, Path, or Site Pad from the left toolbar.",
                    )
                    .small()
                    .weak(),
                );
            });
        return;
    }

    let mut toggle_uid: Option<u64> = None;
    let mut select_uid: Option<u64> = None;
    let mut delete_uid: Option<u64> = None;
    let mut swap_pair: Option<(usize, usize)> = None;
    let layer_count = world.layers.len();

    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(16, 19, 25))
        .show(ui, |ui| {
            for (i, layer) in world.layers.iter().enumerate() {
                let selected = world.selected_layer_uid == Some(layer.uid);
                ui.horizontal(|ui| {
                    let eye = if layer.enabled { "👁" } else { "○" };
                    if ui.small_button(eye).on_hover_text("Toggle visibility").clicked() {
                        toggle_uid = Some(layer.uid);
                    }
                    let badge_col = match layer.kind {
                        LayerKind::SplineRiver(_) => Color32::from_rgb(90, 190, 255),
                        LayerKind::SplinePath(_) => Color32::from_rgb(245, 200, 110),
                        LayerKind::AutoPolish(_) => Color32::from_rgb(135, 235, 165),
                        LayerKind::ContourFields(_) => Color32::from_rgb(245, 225, 100),
                        LayerKind::GeologicalLandforms(_) => Color32::from_rgb(210, 160, 255),
                        LayerKind::SitePad(_) => Color32::from_rgb(100, 240, 200),
                        LayerKind::GroveScatter(_) => Color32::from_rgb(125, 235, 130),
                        LayerKind::ArchitecturalMassing(_) => Color32::from_rgb(255, 170, 110),
                    };
                    ui.label(
                        RichText::new(format!("[{}]", layer.kind.category_badge()))
                            .small()
                            .color(badge_col),
                    );
                    if ui.selectable_label(selected, &layer.name).clicked() {
                        select_uid = Some(layer.uid);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Remove layer").clicked() {
                            delete_uid = Some(layer.uid);
                        }
                        if i + 1 < layer_count && ui.small_button("v").on_hover_text("Move down").clicked() {
                            swap_pair = Some((i, i + 1));
                        }
                        if i > 0 && ui.small_button("^").on_hover_text("Move up").clicked() {
                            swap_pair = Some((i, i - 1));
                        }
                    });
                });
            }
        });

    if let Some(uid) = select_uid {
        world.selected_layer_uid = Some(uid);
    }
    if let Some(uid) = toggle_uid {
        world.toggle_layer(uid);
        *status_toast = "Toggled layer visibility".into();
    }
    if let Some((a, b)) = swap_pair {
        world.swap_layers(a, b);
    }
    if let Some(uid) = delete_uid {
        world.remove_layer(uid);
        *status_toast = "Removed layer".into();
        return;
    }

    // Selected layer live parametric controls
    let Some(sel_uid) = world.selected_layer_uid else {
        return;
    };
    let Some(sel_idx) = world.layers.iter().position(|l| l.uid == sel_uid) else {
        return;
    };

    ui.add_space(6.0);
    let mut needs_recompose = false;
    let mut convert_massing_uid: Option<u64> = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let layer = &mut world.layers[sel_idx];
        ui.label(RichText::new("Layer Settings").strong());
        ui.horizontal(|ui| {
            ui.label("Name:");
            ui.text_edit_singleline(&mut layer.name);
        });
        needs_recompose |= ui
            .add(egui::Slider::new(&mut layer.strength, 0.0..=1.0).text("Strength"))
            .changed();

        match &mut layer.kind {
            LayerKind::SplineRiver(params) => {
                ui.label(
                    RichText::new(format!(
                        "River Spline ({} control points)",
                        params.spline.len()
                    ))
                    .small()
                    .weak(),
                );
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.width, 3.0..=28.0).text("Width"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.depth, 2.0..=18.0).text("Depth"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.bank_feather, 2.0..=22.0).text("Bank Feather"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.water_recess, 0.0..=4.0).text("Water Recess"))
                    .changed();
            }
            LayerKind::SplinePath(draft) => {
                let palettes = builtin_path_palettes();
                let cur_pal = palettes
                    .get(draft.palette_idx)
                    .unwrap_or(&palettes[0]);
                egui::ComboBox::from_id_salt(format!("layer_path_pal_{sel_uid}"))
                    .selected_text(cur_pal.name)
                    .show_ui(ui, |ui| {
                        for (pi, p) in palettes.iter().enumerate() {
                            if ui.selectable_value(&mut draft.palette_idx, pi, p.name).changed() {
                                needs_recompose = true;
                            }
                        }
                    });
                egui::ComboBox::from_id_salt(format!("layer_path_bridge_{sel_uid}"))
                    .selected_text(draft.bridge_style.label())
                    .show_ui(ui, |ui| {
                        for &bs in BridgeStyle::all() {
                            if ui.selectable_value(&mut draft.bridge_style, bs, bs.label()).changed() {
                                needs_recompose = true;
                            }
                        }
                    });
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut draft.width, 1..=9).text("Width"))
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut draft.auto_switchbacks, "Auto-Wind Steep Slopes")
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut draft.avoid_obstacles, "Avoid Cliffs & Trees")
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut draft.use_stairs_and_slabs, "Stairs & Slabs on Slopes")
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut draft.auto_bridges, "Auto-Generate Bridges")
                    .changed();
                if draft.auto_bridges {
                    needs_recompose |= ui
                        .add(
                            egui::Slider::new(&mut draft.bridge_arch_height, 1.0..=10.0)
                                .text("Bridge Arch"),
                        )
                        .changed();
                }
                needs_recompose |= ui
                    .checkbox(&mut draft.add_railings, "Parapets & Railings")
                    .changed();
                ui.horizontal(|ui| {
                    needs_recompose |= ui
                        .checkbox(&mut draft.add_props, "Roadside Props")
                        .changed();
                    if ui
                        .small_button("Shuffle")
                        .on_hover_text("Re-roll roadside lanterns, bushes, rocks & edge weathering")
                        .clicked()
                    {
                        draft.prop_seed = draft.prop_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        needs_recompose = true;
                    }
                });
            }
            LayerKind::AutoPolish(params) => {
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.smooth_strength, 0.0..=1.0)
                            .text("Smooth Artifacts"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.rock_density, 0.0..=1.0)
                            .text("Natural Rocks"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.foliage_density, 0.0..=1.0)
                            .text("Biome Foliage"),
                    )
                    .changed();
                if ui.small_button("Shuffle Scatter Seed").clicked() {
                    layer.seed = layer.seed.wrapping_mul(6364136223846793005).wrapping_add(17);
                    needs_recompose = true;
                }
            }
            LayerKind::ContourFields(params) => {
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.rice_terraces_pct, 0.0..=100.0)
                            .text("Rice Terraces %"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.wheat_fields_pct, 0.0..=100.0)
                            .text("Wheat Fields %"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.flowers_pct, 0.0..=100.0)
                            .text("Flowers %"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.step_height, 1.0..=4.0)
                            .text("Terrace Step"),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("Alt Y:");
                    needs_recompose |= ui
                        .add(egui::DragValue::new(&mut params.min_altitude).range(0.0..=260.0))
                        .changed();
                    ui.label("..");
                    needs_recompose |= ui
                        .add(egui::DragValue::new(&mut params.max_altitude).range(10.0..=300.0))
                        .changed();
                });
                if ui.small_button("Shuffle Pattern Seed").clicked() {
                    layer.seed = layer.seed.wrapping_mul(6364136223846793005).wrapping_add(31);
                    needs_recompose = true;
                }
            }
            LayerKind::GeologicalLandforms(params) => {
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.outcrops, 0.0..=1.0).text("Outcrops"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.monoliths, 0.0..=1.0).text("Monoliths"))
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.overhanging_cliffs, 0.0..=1.0)
                            .text("Overhanging Cliffs"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.natural_arches, 0.0..=1.0)
                            .text("Natural Arches"),
                    )
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.scale, 0.5..=2.0).text("Feature Scale"))
                    .changed();
                if ui.small_button("Shuffle Landforms Seed").clicked() {
                    layer.seed = layer.seed.wrapping_mul(6364136223846793005).wrapping_add(97);
                    needs_recompose = true;
                }
            }
            LayerKind::SitePad(params) => {
                ui.horizontal(|ui| {
                    for &sh in PadShape::all() {
                        if ui.selectable_value(&mut params.shape, sh, sh.label()).changed() {
                            needs_recompose = true;
                        }
                    }
                });
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.radius, 4.0..=64.0).text("Radius"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.feather, 2.0..=36.0).text("Edge Feather"))
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut params.auto_y, "Auto-Y Local Elevation")
                    .changed();
                if !params.auto_y {
                    needs_recompose |= ui
                        .add(egui::Slider::new(&mut params.target_y, -32.0..=260.0).text("Target Y"))
                        .changed();
                }
                ui.horizontal(|ui| {
                    ui.label("Center:");
                    needs_recompose |= ui
                        .add(egui::DragValue::new(&mut params.center_x).speed(1.0))
                        .changed();
                    needs_recompose |= ui
                        .add(egui::DragValue::new(&mut params.center_z).speed(1.0))
                        .changed();
                });
                let surf_label = params
                    .surface_block
                    .as_deref()
                    .map(|b| b.trim_start_matches("minecraft:"))
                    .unwrap_or("Natural Auto-Texture");
                egui::ComboBox::from_id_salt(format!("pad_surf_{sel_uid}"))
                    .selected_text(surf_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(params.surface_block.is_none(), "Natural Auto-Texture")
                            .clicked()
                        {
                            params.surface_block = None;
                            needs_recompose = true;
                        }
                        for &bid in &[
                            "minecraft:grass_block",
                            "minecraft:dirt_path",
                            "minecraft:cobblestone",
                            "minecraft:stone_bricks",
                            "minecraft:gravel",
                            "minecraft:sand",
                        ] {
                            let sel = params.surface_block.as_deref() == Some(bid);
                            if ui
                                .selectable_label(sel, bid.trim_start_matches("minecraft:"))
                                .clicked()
                            {
                                params.surface_block = Some(bid.to_string());
                                needs_recompose = true;
                            }
                        }
                    });
            }
            LayerKind::GroveScatter(params) => {
                egui::ComboBox::from_id_salt(format!("grove_layer_cat_{sel_uid}"))
                    .selected_text(params.category.label())
                    .show_ui(ui, |ui| {
                        for &c in GroveCategory::all() {
                            if ui.selectable_value(&mut params.category, c, c.label()).changed() {
                                params.asset_ids.clear();
                                needs_recompose = true;
                            }
                        }
                    });
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.density, 0.05..=1.0).text("Grove Density"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.min_spacing, 3.0..=28.0).text("Min Spacing"))
                    .changed();
                needs_recompose |= ui
                    .add(egui::Slider::new(&mut params.max_slope, 5.0..=60.0).text("Max Slope °"))
                    .changed();
                needs_recompose |= ui
                    .add(
                        egui::Slider::new(&mut params.cluster_patchiness, 0.0..=1.0)
                            .text("Woodland Clustering"),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("Alt Y:");
                    needs_recompose |= ui
                        .add(egui::DragValue::new(&mut params.min_altitude).range(0.0..=260.0))
                        .changed();
                    ui.label("..");
                    needs_recompose |= ui
                        .add(egui::DragValue::new(&mut params.max_altitude).range(10.0..=300.0))
                        .changed();
                });
                if ui.small_button("Shuffle Grove Seed").clicked() {
                    layer.seed = layer.seed.wrapping_mul(6364136223846793005).wrapping_add(113);
                    needs_recompose = true;
                }
            }
            LayerKind::ArchitecturalMassing(params) => {
                ui.label(
                    RichText::new(format!("{} coarse volume(s)", params.volumes.len()))
                        .small()
                        .weak(),
                );
                egui::ComboBox::from_id_salt(format!("massing_style_{sel_uid}"))
                    .selected_text(params.style.label())
                    .show_ui(ui, |ui| {
                        for &st in BuildingStyle::all() {
                            if ui.selectable_value(&mut params.style, st, st.label()).changed() {
                                needs_recompose = true;
                            }
                        }
                    });
                needs_recompose |= ui
                    .checkbox(&mut params.auto_roof, "Auto-Generate Pitched Roofs")
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut params.roof_overhang, "Overhanging Roof Eaves")
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut params.add_window_details, "Window Shutters & Sills")
                    .changed();
                needs_recompose |= ui
                    .checkbox(&mut params.add_chimney_and_lanterns, "Chimney & Lanterns")
                    .changed();
                ui.horizontal(|ui| {
                    if ui.small_button("Shuffle Weathering").clicked() {
                        layer.seed = layer.seed.wrapping_mul(6364136223846793005).wrapping_add(59);
                        needs_recompose = true;
                    }
                    if ui
                        .small_button(
                            RichText::new("Convert to Editable 3D Object")
                                .color(Color32::from_rgb(245, 200, 110)),
                        )
                        .on_hover_text("Turn this building into a Blender-style Scene Object for G/R/S transforms & Tab Edit Mode")
                        .clicked()
                    {
                        convert_massing_uid = Some(sel_uid);
                    }
                });
            }
        }
    });

    if let Some(uid) = convert_massing_uid {
        if let Some(pos_idx) = world.layers.iter().position(|l| l.uid == uid) {
            let layer_clone = world.layers[pos_idx].clone();
            if let LayerKind::ArchitecturalMassing(ref mparams) = layer_clone.kind {
                let asset_id = format!("massing_build_{uid}");
                if let Some((obj, anchor)) = convert_massing_to_voxel_object(
                    world,
                    mparams,
                    asset_id,
                    layer_clone.name.clone(),
                    layer_clone.seed,
                ) {
                    let reg_id = world.register_object(obj);
                    world.remove_layer(uid);
                    world.spawn_scene_object(&reg_id, Vec3::from_array(anchor));
                    *status_toast = format!(
                        "Converted '{}' into an Editable 3D Scene Object — press Tab to edit blocks!",
                        layer_clone.name
                    );
                    return;
                }
            }
        }
    }

    if needs_recompose {
        world.recompose_layers();
    }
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
            let lvl = if world.auto_ocean { world.sea_level } else { -64.0 };
            world.base_water_levels.fill(lvl);
            world.recompose_layers();
        }
        if ui
            .add(egui::Slider::new(&mut world.sea_level, -32.0..=160.0).text("Sea Level Y"))
            .changed()
        {
            if world.auto_ocean {
                world.base_water_levels.fill(world.sea_level);
            }
            world.recompose_layers();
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
        world_size_pow2_slider(ui, &mut state.gen_size);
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
            let rec_biome = state.gen_preset.recommended_biome();
            let (target_grid, target_scale) = world_grid_and_scale(state.gen_size);
            if target_grid != world.width
                || target_grid != world.depth
                || target_scale != world.world_scale
            {
                *world = TerrainWorld::new_sized(
                    state.gen_size,
                    state.gen_preset,
                    state.gen_seed,
                    sea,
                    auto_ocean,
                    rec_biome,
                );
                camera.set_perspective_preset(world.width, world.depth);
            } else {
                world.push_undo_snapshot();
                world.base_heights =
                    generate_heightfield(world.width, world.depth, state.gen_preset, state.gen_seed);
                world
                    .base_water_levels
                    .fill(if auto_ocean { sea } else { -64.0 });
                world.base_biomes.fill(rec_biome);
                world.base_painted_blocks.fill(None);
                world.base_voxel_edits.clear();
                world.base_placed_objects.clear();
                world.recompose_layers();
            }
            *status_toast = format!(
                "Generated {} ({}×{} blocks)",
                state.gen_preset.label(),
                world.world_block_width(),
                world.world_block_depth()
            );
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
            apply_hydraulic_erosion(&mut world.base_heights, world.width, world.depth, params, None);
            world.recompose_layers();
            *status_toast = format!("Simulated {} hydraulic droplets", state.hydraulic_droplets);
        }
        ui.add(egui::Slider::new(&mut state.thermal_iterations, 2..=30).text("Thermal Passes"));
        if ui.button("Run Thermal Erosion").clicked() {
            world.push_undo_snapshot();
            apply_thermal_erosion(
                &mut world.base_heights,
                world.width,
                world.depth,
                state.thermal_iterations,
                0.85,
                0.32,
            );
            world.recompose_layers();
            *status_toast = format!("Applied {} thermal erosion passes", state.thermal_iterations);
        }
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.label(RichText::new("Cleanup").strong());
        if ui.button("Clear Base Voxel Edits").clicked() {
            world.push_undo_snapshot();
            world.base_voxel_edits.clear();
            world.recompose_layers();
            *status_toast = "Cleared base 3D voxel edits".into();
        }
        if ui.button("Reset Painted Blocks").clicked() {
            world.push_undo_snapshot();
            world.base_painted_blocks.fill(None);
            world.recompose_layers();
            *status_toast = "Restored rule-based auto-texturing".into();
        }
        if ui
            .button(format!("Clear Base Props ({})", world.base_placed_objects.len()))
            .clicked()
        {
            world.push_undo_snapshot();
            world.base_placed_objects.clear();
            world.recompose_layers();
            *status_toast = "Cleared base scattered props".into();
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

/// Power-of-two snapping world size slider (`128 × 128` up to `32,768 × 32,768`).
/// Dragging snaps evenly across every power of two (`128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768`),
/// and typing any number (e.g. `30000`, `30k`, or `3500`) automatically snaps to the closest power of two.
pub fn world_size_pow2_slider(ui: &mut Ui, size: &mut usize) -> bool {
    *size = snap_world_size_pow2(*size);
    let mut exp = (*size)
        .trailing_zeros()
        .clamp(MIN_WORLD_SIZE_EXP, MAX_WORLD_SIZE_EXP);
    let resp = ui.add(
        egui::Slider::new(&mut exp, MIN_WORLD_SIZE_EXP..=MAX_WORLD_SIZE_EXP)
            .step_by(1.0)
            .custom_formatter(|v, _| {
                let sz = 1usize
                    << (v.round() as u32).clamp(MIN_WORLD_SIZE_EXP, MAX_WORLD_SIZE_EXP);
                format!("{sz} × {sz}")
            })
            .custom_parser(|s| {
                let trimmed = s.trim().to_ascii_lowercase();
                let first = trimmed
                    .split(|c: char| c == '×' || c == 'x' || c.is_whitespace())
                    .next()
                    .unwrap_or("");
                let (num_str, mult) = if let Some(stripped) = first.strip_suffix('k') {
                    (stripped, 1000.0_f64)
                } else {
                    (first, 1.0_f64)
                };
                let cleaned: String = num_str
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                let parsed = cleaned.parse::<f64>().ok()?;
                let blocks = (parsed * mult).round().max(0.0) as usize;
                let snapped = snap_world_size_pow2(blocks);
                Some(snapped.trailing_zeros() as f64)
            })
            .text("World Size"),
    );
    let new_size = 1usize << exp;
    let changed = new_size != *size;
    *size = new_size;

    let (grid, scale) = world_grid_and_scale(*size);
    let chunks_side = (*size + 15) / 16;
    let regions_side = (chunks_side + 31) / 32;
    let total_regions = regions_side * regions_side;
    let scale_note = if scale == 1 {
        "1:1 native live voxel grid".to_string()
    } else {
        format!("{grid}×{grid} live edit grid @ {scale}× export scale")
    };
    ui.label(
        RichText::new(format!(
            "{}×{} blocks • {}×{} chunks ({} region{}) • {}",
            *size,
            *size,
            chunks_side,
            chunks_side,
            total_regions,
            if total_regions == 1 { "" } else { "s" },
            scale_note
        ))
        .small()
        .weak(),
    );
    resp.changed() || changed
}

