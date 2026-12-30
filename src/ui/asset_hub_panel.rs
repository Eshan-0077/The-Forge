use crate::assets::brushes::BrushAlpha;
use crate::assets::dem::curated_dem_landmarks;
use crate::assets::web_hub::{HeightmapTarget, WebAssetHub};
use crate::tools::{BrushFalloff, BrushSettings, ToolKind};
use crate::world::material_rules::builtin_material_palettes;
use crate::world::terrain::TerrainWorld;
use egui::{Color32, RichText, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetHubTab {
    RealWorldDem,
    ObjectsAndSchematics,
    MaterialPalettes,
    DirectUrlImport,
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
}

impl Default for AssetHubUiState {
    fn default() -> Self {
        Self {
            open: true,
            tab: AssetHubTab::RealWorldDem,
            place_search: String::new(),
            dem_zoom: 11,
            dem_min_y: 52.0,
            dem_max_y: 225.0,
            github_query: "worldpainter trees schematics".to_string(),
            direct_url: String::new(),
            url_heightmap_as_terrain: false,
            custom_lat: 35.3606,
            custom_lon: 138.7274,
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
    egui::Window::new("1-Click Web Asset Hub")
        .open(&mut is_open)
        .default_size([740.0, 520.0])
        .resizable(true)
        .show(ctx, |ui| {
            // Top tab bar
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::RealWorldDem,
                    "Earth DEMs & Brushes",
                );
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::ObjectsAndSchematics,
                    "3D Objects & Schematics",
                );
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::MaterialPalettes,
                    "Biome & Material Palettes",
                );
                ui.selectable_value(
                    &mut ui_state.tab,
                    AssetHubTab::DirectUrlImport,
                    "1-Click URL / File",
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if hub.busy_count > 0 {
                        ui.spinner();
                        ui.label(RichText::new("Fetching...").color(Color32::from_rgb(110, 210, 255)));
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
                AssetHubTab::RealWorldDem => {
                    draw_dem_tab(ui, ui_state, hub, brush, brushes, status_toast);
                }
                AssetHubTab::ObjectsAndSchematics => {
                    draw_objects_tab(ui, ui_state, hub, world, brush, status_toast);
                }
                AssetHubTab::MaterialPalettes => {
                    draw_palettes_tab(ui, world, status_toast);
                }
                AssetHubTab::DirectUrlImport => {
                    draw_direct_url_tab(ui, ui_state, hub);
                }
            });
        });
    ui_state.open = is_open;
}

fn draw_dem_tab(
    ui: &mut Ui,
    ui_state: &mut AssetHubUiState,
    hub: &mut WebAssetHub,
    brush: &mut BrushSettings,
    brushes: &[BrushAlpha],
    status_toast: &mut String,
) {
    // Live Earth Place Search
    ui.group(|ui| {
        ui.label(RichText::new("Search Any Mountain, Island, or Canyon on Earth (Live Satellite DEM)").strong());
        ui.horizontal(|ui| {
            let enter = ui
                .add(
                    egui::TextEdit::singleline(&mut ui_state.place_search)
                        .hint_text("e.g. Mount Rainier, Bora Bora, Dolomites, Kilimanjaro...")
                        .desired_width(340.0),
                )
                .lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Search Earth").clicked() || enter {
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
                    if ui.button("1-Click Apply Terrain").clicked() {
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
                    if ui.button("Equip Brush").clicked() {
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
    ui.label(RichText::new("Iconic Real-World Landmarks (1-Click Live AWS Terrarium DEM)").strong());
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
                        if ui.button("1-Click Brush Stamp").clicked() {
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
                            .button(RichText::new("1-Click Load World").color(Color32::from_rgb(130, 235, 165)))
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
    ui.label(RichText::new("Equipped Alpha Brushes & Imported Heightmaps").strong());
    ui.horizontal_wrapped(|ui| {
        for (i, b) in brushes.iter().enumerate() {
            let selected = brush.active_alpha_index == i;
            if ui
                .selectable_label(selected, format!("{} ({}x{})", b.name, b.width, b.height))
                .clicked()
            {
                brush.active_alpha_index = i;
                brush.tool = ToolKind::StampBrush;
                brush.falloff = BrushFalloff::ActiveAlpha;
                *status_toast = format!("Equipped alpha brush '{}'", b.name);
            }
        }
    });
}

fn draw_objects_tab(
    ui: &mut Ui,
    ui_state: &mut AssetHubUiState,
    hub: &mut WebAssetHub,
    world: &TerrainWorld,
    brush: &mut BrushSettings,
    status_toast: &mut String,
) {
    // 1. Live GitHub Schematic & Asset Pack Search
    ui.group(|ui| {
        ui.label(RichText::new("Live Web Search: GitHub Minecraft Schematics & BO2 Packs").strong());
        ui.horizontal(|ui| {
            let enter = ui
                .add(
                    egui::TextEdit::singleline(&mut ui_state.github_query)
                        .hint_text("e.g. schematic trees, medieval castle schem, bo2 pack")
                        .desired_width(360.0),
                )
                .lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Search GitHub").clicked() || enter {
                hub.search_github_repos_async(ui_state.github_query.clone());
            }
            if ui.button("Quick: Tree Packs").clicked() {
                ui_state.github_query = "minecraft schematic trees bo2".into();
                hub.search_github_repos_async(ui_state.github_query.clone());
            }
        });

        if !hub.github_repos.is_empty() {
            ui.add_space(4.0);
            for repo in hub.github_repos.clone() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("★ {}  {}", repo.stars, repo.full_name)).strong());
                    if ui.button("Scan Assets").clicked() {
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
            ui.label(RichText::new(format!("Found {} assets in {repo_name}:", hub.repo_files.len())).strong());
            if hub.repo_files.is_empty() {
                ui.label("No .schem / .bo2 / brush files found in this repo. Try another repository.");
            } else {
                for f in hub.repo_files.clone().into_iter().take(40) {
                    ui.horizontal(|ui| {
                        ui.label(format!("[{}] {}", f.kind.label(), f.name));
                        if ui
                            .button(RichText::new("1-Click Import").color(Color32::from_rgb(130, 235, 165)))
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
            "Loaded 3D Objects & Schematics ({} available)",
            world.objects.len()
        ))
        .strong(),
    );

    for id in &world.object_order {
        if let Some(obj) = world.objects.get(id) {
            let dims = obj.dimensions();
            let active = brush.selected_object_id == obj.id && brush.tool == ToolKind::ObjectScatter;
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
                                    "{} • {}×{}×{} blocks • {} voxels • {}",
                                    obj.category.label(),
                                    dims[0],
                                    dims[1],
                                    dims[2],
                                    obj.voxels.len(),
                                    obj.source
                                ))
                                .small()
                                .weak(),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("1-Click Equip Scatter").clicked() {
                                brush.selected_object_id = obj.id.clone();
                                brush.tool = ToolKind::ObjectScatter;
                                *status_toast = format!(
                                    "Equipped '{}' on 3D Object Scatter Brush — paint on terrain!",
                                    obj.name
                                );
                            }
                        });
                    });
                });
        }
    }
}

fn draw_palettes_tab(ui: &mut Ui, world: &mut TerrainWorld, status_toast: &mut String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("1-Click Biome & Auto-Texturing Block Palettes").strong());
        if ui.button("Export Active Palette (.json)").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("TerraForge Palette", &["json"])
                .set_file_name("custom_palette.json")
                .save_file()
            {
                let preset = crate::world::material_rules::MaterialPalettePreset {
                    id: "custom_exported".into(),
                    name: format!("{} Palette", world.name),
                    description: "Exported custom TerraForge auto-texturing palette".into(),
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
                    // 4-color swatch bar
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
                                "{} auto-texture rules • Sea level Y={:.0} • Tags: {}",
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
                            .button(RichText::new("1-Click Apply").color(Color32::from_rgb(130, 235, 165)))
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

fn draw_direct_url_tab(ui: &mut Ui, ui_state: &mut AssetHubUiState, hub: &mut WebAssetHub) {
    ui.group(|ui| {
        ui.label(RichText::new("Universal 1-Click Web URL Importer").strong());
        ui.label(
            RichText::new(
                "Paste ANY direct or GitHub link to a .schem, .schematic, .bo2, .png/.jpg heightmap/brush, .json palette, or .zip asset pack.",
            )
            .small(),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut ui_state.direct_url)
                    .hint_text("https://github.com/.../tree.schem  or  https://.../mountain_brush.png")
                    .desired_width(470.0),
            );
            if ui
                .button(RichText::new("1-Click Import").color(Color32::from_rgb(130, 235, 165)))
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
            "For image URLs: replace entire terrain heightmap (unchecked = equip as Stamp Brush)",
        );
    });

    ui.add_space(8.0);
    ui.group(|ui| {
        ui.label(RichText::new("Custom Coordinates Real-World Elevation").strong());
        ui.horizontal(|ui| {
            ui.label("Lat:");
            ui.add(egui::DragValue::new(&mut ui_state.custom_lat).speed(0.05).range(-85.0..=85.0));
            ui.label("Lon:");
            ui.add(egui::DragValue::new(&mut ui_state.custom_lon).speed(0.05).range(-180.0..=180.0));
            ui.label("Zoom:");
            ui.add(egui::DragValue::new(&mut ui_state.dem_zoom).range(8..=13));
            if ui.button("Fetch DEM").clicked() {
                hub.fetch_dem_async(
                    format!("dem_custom_{:.2}_{:.2}", ui_state.custom_lat, ui_state.custom_lon),
                    format!("DEM ({:.2}, {:.2})", ui_state.custom_lat, ui_state.custom_lon),
                    ui_state.custom_lat,
                    ui_state.custom_lon,
                    ui_state.dem_zoom,
                    HeightmapTarget::ApplyToTerrain {
                        min_y: ui_state.dem_min_y,
                        max_y: ui_state.dem_max_y,
                    },
                );
            }
        });
    });

    ui.add_space(8.0);
    ui.group(|ui| {
        ui.label(RichText::new("Import Local Asset File (.schem, .schematic, .bo2, .png, .json, .zip)").strong());
        if ui.button("Browse Computer...").clicked() {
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
}
