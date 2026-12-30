use crate::assets::brushes::BrushAlpha;
use crate::assets::dem::curated_dem_landmarks;
use crate::assets::model_importer::{import_3d_model_file, VoxelizerOptions};
use crate::assets::web_hub::{HeightmapTarget, WebAssetHub};
use crate::tools::{BrushFalloff, BrushSettings, ToolKind};
use crate::world::blocks::VoxelPaletteFilter;
use crate::world::material_rules::builtin_material_palettes;
use crate::world::terrain::TerrainWorld;
use egui::{Color32, RichText, Ui};
use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetHubTab {
    ModelsAndSchematics,
    RealWorldElevation,
    MaterialPalettes,
    ImportUrlOrFile,
}

pub struct AssetHubUiState {
    pub open: bool,
    pub tab: AssetHubTab,
    pub place_search: String,
    pub dem_zoom: u32,
    pub dem_min_y: f32,
    pub dem_max_y: f32,
    pub github_query: String,
    pub direct_url: String,
    pub url_heightmap_as_terrain: bool,
    pub custom_lat: f64,
    pub custom_lon: f64,
    pub voxelizer_opts: VoxelizerOptions,
}

impl Default for AssetHubUiState {
    fn default() -> Self {
        Self {
            // Closed on startup so the crisp Minecraft 3D viewport is completely unobstructed!
            open: false,
            tab: AssetHubTab::ModelsAndSchematics,
            place_search: String::new(),
            dem_zoom: 11,
            dem_min_y: 52.0,
            dem_max_y: 210.0,
            github_query: "minecraft schematic castle trees".to_string(),
            direct_url: String::new(),
            url_heightmap_as_terrain: false,
            custom_lat: 35.3606,
            custom_lon: 138.7274,
            voxelizer_opts: VoxelizerOptions::default(),
        }
    }
}

pub fn draw_asset_hub_window(
    ctx: &egui::Context,
    ui_state: &mut AssetHubUiState,
    hub: &mut WebAssetHub,
    world: &mut TerrainWorld,
    brush: &mut BrushSettings,
    brushes: &[BrushAlpha],
    status_toast: &mut String,
) {
    if !ui_state.open {
        return;
    }

    let mut is_open = ui_state.open;
    egui::Window::new("Asset Library")
        .open(&mut is_open)
        .default_size([740.0, 520.0])
        .resizable(true)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::ModelsAndSchematics,
                    "3D Models & Schematics",
                );
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::RealWorldElevation,
                    "Real-World Elevation & Brushes",
                );
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::MaterialPalettes,
                    "Material Palettes",
                );
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::ImportUrlOrFile,
                    "Import URL / File",
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if hub.busy_count > 0 {
                        ui.spinner();
                        ui.label(
                            RichText::new("Downloading...").color(Color32::from_rgb(110, 210, 255)),
                        );
                    }
                });
            });

            ui.separator();
            ui.label(
                RichText::new(&hub.last_status)
                    .small()
                    .color(Color32::from_rgb(175, 200, 225)),
            );
            ui.add_space(4.0);

            egui::ScrollArea::vertical().show(ui, |ui| match ui_state.tab {
                AssetHubTab::ModelsAndSchematics => {
                    draw_models_tab(ui, ui_state, hub, world, brush, status_toast);
                }
                AssetHubTab::RealWorldElevation => {
                    draw_dem_tab(ui, ui_state, hub, brush, brushes, status_toast);
                }
                AssetHubTab::MaterialPalettes => {
                    draw_palettes_tab(ui, world, status_toast);
                }
                AssetHubTab::ImportUrlOrFile => {
                    draw_direct_url_tab(ui, ui_state, hub, world, brush, status_toast);
                }
            });
        });
    ui_state.open = is_open;
}

fn draw_models_tab(
    ui: &mut Ui,
    ui_state: &mut AssetHubUiState,
    hub: &mut WebAssetHub,
    world: &mut TerrainWorld,
    brush: &mut BrushSettings,
    status_toast: &mut String,
) {
    // Local 3D Model (.obj / .glb / .gltf / .stl) Voxelizer Import Bar
    ui.group(|ui| {
        ui.label(
            RichText::new("Import 3D Model into Minecraft (.obj, .glb, .gltf, .stl)")
                .strong()
                .color(Color32::from_rgb(245, 198, 120)),
        );
        ui.horizontal(|ui| {
            ui.label("Resolution (blocks):");
            ui.add(egui::DragValue::new(&mut ui_state.voxelizer_opts.target_size).range(8..=96));
            ui.label("Blocks:");
            egui::ComboBox::from_id_salt("vox_palette_filter")
                .selected_text(ui_state.voxelizer_opts.palette_filter.label())
                .show_ui(ui, |ui| {
                    for &f in VoxelPaletteFilter::all() {
                        ui.selectable_value(
                            &mut ui_state.voxelizer_opts.palette_filter,
                            f,
                            f.label(),
                        );
                    }
                });
            ui.checkbox(&mut ui_state.voxelizer_opts.solid_fill, "Solid Fill");
        });
        ui.horizontal(|ui| {
            if ui
                .button(
                    RichText::new("Load 3D Model File...")
                        .strong()
                        .color(Color32::from_rgb(130, 235, 165)),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("3D Models", &["obj", "glb", "gltf", "stl"])
                    .pick_file()
                {
                    match import_3d_model_file(&path, ui_state.voxelizer_opts) {
                        Ok(obj) => {
                            let name = obj.name.clone();
                            let vcount = obj.voxels.len();
                            let id = world.register_object(obj);
                            let cx = world.width as f32 * 0.5;
                            let cz = world.depth as f32 * 0.5;
                            let cy = world.sample_height_bilinear(cx, cz) + 1.0;
                            world.spawn_scene_object(&id, Vec3::new(cx, cy, cz));
                            brush.selected_object_id = id;
                            brush.tool = ToolKind::ModelPlace;
                            *status_toast = format!(
                                "Voxelized '{name}' ({vcount} Minecraft blocks) and placed in scene! Use Inspector to scale/rotate or press Tab to edit."
                            );
                        }
                        Err(e) => *status_toast = format!("Model import failed: {e}"),
                    }
                }
            }
            if ui.button("Load Schematic (.schem / .bo2)...").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Minecraft Schematics", &["schem", "schematic", "bo2"])
                    .pick_file()
                {
                    hub.import_local_file(&path, HeightmapTarget::EquipAsBrush);
                }
            }
        });
    });

    ui.add_space(6.0);

    // Web Search (GitHub repositories containing schematics & 3D models)
    ui.group(|ui| {
        ui.label(RichText::new("Search Community Repositories (GitHub Schematics & 3D Models)").strong());
        ui.horizontal(|ui| {
            let enter = ui
                .add(
                    egui::TextEdit::singleline(&mut ui_state.github_query)
                        .hint_text("e.g. minecraft schematic castle, trees bo2, lowpoly obj")
                        .desired_width(360.0),
                )
                .lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Search").clicked() || enter {
                hub.search_github_repos_async(ui_state.github_query.clone());
            }
            if ui.button("Tree Packs").clicked() {
                ui_state.github_query = "minecraft schematic trees bo2".into();
                hub.search_github_repos_async(ui_state.github_query.clone());
            }
        });

        if !hub.github_repos.is_empty() {
            ui.add_space(4.0);
            for repo in hub.github_repos.clone() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("★ {}  {}", repo.stars, repo.full_name)).strong());
                    if ui.button("Browse Files").clicked() {
                        hub.inspect_github_repo_async(repo.full_name.clone(), repo.default_branch.clone());
                    }
                });
                if !repo.description.is_empty() {
                    let desc: String = repo.description.chars().take(90).collect();
                    ui.label(RichText::new(desc).small().weak());
                }
            }
        }

        if let Some(ref repo_name) = hub.inspected_repo {
            ui.separator();
            ui.label(
                RichText::new(format!("Assets in {repo_name} ({} found):", hub.repo_files.len()))
                    .strong(),
            );
            if hub.repo_files.is_empty() {
                ui.label("No .schem / .bo2 / .obj / .glb / brush files found in this repo.");
            } else {
                for f in hub.repo_files.clone().into_iter().take(40) {
                    ui.horizontal(|ui| {
                        ui.label(format!("[{}] {}", f.kind.label(), f.name));
                        if ui
                            .button(RichText::new("Download").color(Color32::from_rgb(130, 235, 165)))
                            .clicked()
                        {
                            hub.import_url_async(
                                f.download_url.clone(),
                                HeightmapTarget::EquipAsBrush,
                            );
                        }
                    });
                }
            }
        }
    });

    ui.add_space(8.0);
    ui.label(
        RichText::new(format!(
            "Loaded Models & Schematics ({} in library)",
            world.objects.len()
        ))
        .strong(),
    );

    let order = world.object_order.clone();
    let mut spawn_req: Option<String> = None;

    for id in &order {
        if let Some(obj) = world.objects.get(id) {
            let dims = obj.dimensions();
            let active = brush.selected_object_id == obj.id;
            egui::Frame::group(ui.style())
                .fill(if active {
                    Color32::from_rgb(35, 58, 52)
                } else {
                    Color32::from_rgb(28, 33, 42)
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let c = obj.accent_color;
                        let swatch = Color32::from_rgb(
                            (c[0] * 255.0) as u8,
                            (c[1] * 255.0) as u8,
                            (c[2] * 255.0) as u8,
                        );
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 3.0, swatch);

                        ui.vertical(|ui| {
                            ui.label(RichText::new(&obj.name).strong());
                            ui.label(
                                RichText::new(format!(
                                    "{} • {}×{}×{} blocks • {} voxels",
                                    obj.category.label(),
                                    dims[0],
                                    dims[1],
                                    dims[2],
                                    obj.voxels.len(),
                                ))
                                .small()
                                .weak(),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Scatter Brush").clicked() {
                                brush.selected_object_id = obj.id.clone();
                                brush.tool = ToolKind::ObjectScatter;
                                *status_toast = format!("Equipped '{}' on Forest/Prop Scatter", obj.name);
                            }
                            if ui
                                .button(RichText::new("Place in World").color(Color32::from_rgb(130, 235, 165)))
                                .clicked()
                            {
                                spawn_req = Some(obj.id.clone());
                            }
                        });
                    });
                });
        }
    }

    if let Some(asset_id) = spawn_req {
        let cx = world.width as f32 * 0.5;
        let cz = world.depth as f32 * 0.5;
        let cy = world.sample_height_bilinear(cx, cz) + 1.0;
        if let Some(uid) = world.spawn_scene_object(&asset_id, Vec3::new(cx, cy, cz)) {
            brush.selected_object_id = asset_id;
            brush.tool = ToolKind::ModelPlace;
            *status_toast = format!(
                "Placed Scene Object #{uid} at center — move/scale/rotate in Inspector or press Tab for Edit Mode."
            );
        }
    }
}

fn draw_dem_tab(
    ui: &mut Ui,
    ui_state: &mut AssetHubUiState,
    hub: &mut WebAssetHub,
    brush: &mut BrushSettings,
    brushes: &[BrushAlpha],
    status_toast: &mut String,
) {
    ui.group(|ui| {
        ui.label(RichText::new("Real-World Satellite Elevation (DEM) Search").strong());
        ui.horizontal(|ui| {
            let enter = ui
                .add(
                    egui::TextEdit::singleline(&mut ui_state.place_search)
                        .hint_text("e.g. Mount Rainier, Bora Bora, Dolomites, Kilimanjaro...")
                        .desired_width(340.0),
                )
                .lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Search Location").clicked() || enter {
                hub.search_places_async(ui_state.place_search.clone());
            }
            ui.label("Zoom:");
            ui.add(egui::DragValue::new(&mut ui_state.dem_zoom).range(8..=13));
            ui.label("Y:");
            ui.add(egui::DragValue::new(&mut ui_state.dem_min_y).range(-40.0..=180.0));
            ui.label("..");
            ui.add(egui::DragValue::new(&mut ui_state.dem_max_y).range(60.0..=300.0));
        });

        if !hub.place_results.is_empty() {
            ui.add_space(4.0);
            for (name, lat, lon) in hub.place_results.clone() {
                ui.horizontal(|ui| {
                    let short: String = name.chars().take(54).collect();
                    ui.label(short);
                    if ui.button("Apply Terrain").clicked() {
                        hub.fetch_dem_async(
                            format!("dem_search_{:.2}_{:.2}", lat, lon),
                            name.chars().take(28).collect(),
                            lat,
                            lon,
                            ui_state.dem_zoom,
                            HeightmapTarget::ApplyToTerrain {
                                min_y: ui_state.dem_min_y,
                                max_y: ui_state.dem_max_y,
                            },
                        );
                    }
                    if ui.button("Use as Brush").clicked() {
                        hub.fetch_dem_async(
                            format!("dem_brush_{:.2}_{:.2}", lat, lon),
                            name.chars().take(28).collect(),
                            lat,
                            lon,
                            ui_state.dem_zoom,
                            HeightmapTarget::EquipAsBrush,
                        );
                    }
                });
            }
        }
    });

    ui.add_space(6.0);
    ui.label(RichText::new("Real-World Terrain Landmarks (AWS Terrarium DEM)").strong());
    ui.add_space(4.0);

    for lm in curated_dem_landmarks() {
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(28, 33, 42))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("{} — {}", lm.name, lm.region))
                                .strong()
                                .color(Color32::from_rgb(225, 238, 255)),
                        );
                        ui.label(RichText::new(lm.description).small());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Use as Brush").clicked() {
                            hub.fetch_dem_async(
                                format!("{}_brush", lm.id),
                                lm.name.to_string(),
                                lm.lat,
                                lm.lon,
                                lm.zoom,
                                HeightmapTarget::EquipAsBrush,
                            );
                        }
                        if ui
                            .button(RichText::new("Load Terrain").color(Color32::from_rgb(130, 235, 165)))
                            .clicked()
                        {
                            hub.fetch_dem_async(
                                lm.id.to_string(),
                                lm.name.to_string(),
                                lm.lat,
                                lm.lon,
                                lm.zoom,
                                HeightmapTarget::ApplyToTerrain {
                                    min_y: lm.recommended_min_y,
                                    max_y: lm.recommended_max_y,
                                },
                            );
                        }
                    });
                });
            });
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Alpha Stamp Brushes").strong());
    ui.horizontal_wrapped(|ui| {
        for (i, b) in brushes.iter().enumerate() {
            let selected = brush.active_alpha_index == i;
            if ui
                .selectable_label(selected, format!("{} ({}×{})", b.name, b.width, b.height))
                .clicked()
            {
                brush.active_alpha_index = i;
                brush.tool = ToolKind::StampBrush;
                brush.falloff = BrushFalloff::ActiveAlpha;
                *status_toast = format!("Selected brush '{}'", b.name);
            }
        }
    });
}

fn draw_palettes_tab(ui: &mut Ui, world: &mut TerrainWorld, status_toast: &mut String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Auto-Texturing Material Palettes").strong());
        if ui.button("Export Active Palette (.json)").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("The Forge Palette", &["json"])
                .set_file_name("custom_palette.json")
                .save_file()
            {
                let preset = crate::world::material_rules::MaterialPalettePreset {
                    id: "custom_exported".into(),
                    name: format!("{} Palette", world.name),
                    description: "Exported custom The Forge auto-texturing palette".into(),
                    tags: vec!["Custom".into()],
                    sea_level: world.sea_level,
                    default_biome: 0,
                    rules: world.rules.clone(),
                    preview_colors: [
                        [0.4, 0.7, 0.3],
                        [0.5, 0.5, 0.5],
                        [0.85, 0.80, 0.6],
                        [0.95, 0.98, 1.0],
                    ],
                };
                match serde_json::to_string_pretty(&preset)
                    .map_err(|e| e.to_string())
                    .and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string()))
                {
                    Ok(_) => *status_toast = format!("Saved palette to {}", path.display()),
                    Err(e) => *status_toast = format!("Save palette failed: {e}"),
                }
            }
        }
    });
    ui.add_space(4.0);

    for preset in builtin_material_palettes() {
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(28, 33, 42))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for col in preset.preview_colors {
                        let c32 = Color32::from_rgb(
                            (col[0] * 255.0) as u8,
                            (col[1] * 255.0) as u8,
                            (col[2] * 255.0) as u8,
                        );
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(14.0, 28.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, c32);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&preset.name).strong());
                        ui.label(RichText::new(&preset.description).small());
                        ui.label(
                            RichText::new(format!(
                                "{} rules • Sea level Y={:.0} • {}",
                                preset.rules.len(),
                                preset.sea_level,
                                preset.tags.join(", ")
                            ))
                            .small()
                            .weak(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Apply").color(Color32::from_rgb(130, 235, 165)))
                            .clicked()
                        {
                            world.apply_material_palette(&preset);
                            *status_toast = format!("Applied material palette '{}'", preset.name);
                        }
                    });
                });
            });
    }
}

fn draw_direct_url_tab(
    ui: &mut Ui,
    ui_state: &mut AssetHubUiState,
    hub: &mut WebAssetHub,
    world: &mut TerrainWorld,
    brush: &mut BrushSettings,
    status_toast: &mut String,
) {
    ui.group(|ui| {
        ui.label(RichText::new("Import from Web URL").strong());
        ui.label(
            RichText::new(
                "Paste any direct or GitHub link to a .obj, .glb, .stl, .schem, .schematic, .bo2, .png/.jpg heightmap/brush, .json palette, or .zip pack.",
            )
            .small(),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut ui_state.direct_url)
                    .hint_text("https://github.com/.../castle.schem  or  https://.../statue.glb")
                    .desired_width(470.0),
            );
            if ui
                .button(RichText::new("Import").color(Color32::from_rgb(130, 235, 165)))
                .clicked()
            {
                let target = if ui_state.url_heightmap_as_terrain {
                    HeightmapTarget::ApplyToTerrain {
                        min_y: ui_state.dem_min_y,
                        max_y: ui_state.dem_max_y,
                    }
                } else {
                    HeightmapTarget::EquipAsBrush
                };
                hub.import_url_async(ui_state.direct_url.clone(), target);
            }
        });
        ui.checkbox(
            &mut ui_state.url_heightmap_as_terrain,
            "For image URLs: replace terrain heightmap (unchecked = equip as Stamp Brush)",
        );
    });

    ui.add_space(8.0);
    ui.group(|ui| {
        ui.label(RichText::new("Import Local File").strong());
        ui.horizontal(|ui| {
            if ui.button("Import 3D Model (.obj / .glb / .gltf / .stl)...").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("3D Models", &["obj", "glb", "gltf", "stl"])
                    .pick_file()
                {
                    match import_3d_model_file(&path, ui_state.voxelizer_opts) {
                        Ok(obj) => {
                            let name = obj.name.clone();
                            let id = world.register_object(obj);
                            let cx = world.width as f32 * 0.5;
                            let cz = world.depth as f32 * 0.5;
                            let cy = world.sample_height_bilinear(cx, cz) + 1.0;
                            world.spawn_scene_object(&id, Vec3::new(cx, cy, cz));
                            brush.selected_object_id = id;
                            brush.tool = ToolKind::ModelPlace;
                            *status_toast = format!("Imported and placed 3D model '{name}'");
                        }
                        Err(e) => *status_toast = format!("Import failed: {e}"),
                    }
                }
            }
            if ui.button("Import Schematic / Brush / Pack...").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        "Minecraft & Terrain Assets",
                        &["schem", "schematic", "bo2", "png", "jpg", "jpeg", "webp", "json", "zip"],
                    )
                    .pick_file()
                {
                    let target = if ui_state.url_heightmap_as_terrain {
                        HeightmapTarget::ApplyToTerrain {
                            min_y: ui_state.dem_min_y,
                            max_y: ui_state.dem_max_y,
                        }
                    } else {
                        HeightmapTarget::EquipAsBrush
                    };
                    hub.import_local_file(&path, target);
                }
            }
        });
    });
}
