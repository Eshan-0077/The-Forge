use crate::export::anvil::{
    detect_minecraft_saves_dir, ExportOptions, ExportReport, MinecraftVersion,
};
use crate::export::export_heightmap_png;
use crate::export::schem::export_sponge_schem;
use crate::ui::mc_widgets::{
    mc_button, mc_button_full, mc_card, mc_section, mc_slider_usize, McButtonTone,
};
use crate::world::terrain::TerrainWorld;
use egui::{Color32, RichText};
use std::path::PathBuf;

/// Returned when the user starts an Anvil world export so the app can run it off-thread
/// behind the Minecraft Generating World loading screen.
pub struct ExportAnvilRequest {
    pub destination: PathBuf,
    pub opts: ExportOptions,
}

pub struct ExportDialogState {
    pub open: bool,
    pub opts: ExportOptions,
    pub last_report: Option<ExportReport>,
    pub last_error: Option<String>,
    pub schem_max_size: usize,
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self {
            open: false,
            opts: ExportOptions::default(),
            last_report: None,
            last_error: None,
            schem_max_size: 256,
        }
    }
}

pub fn draw_export_dialog(
    ctx: &egui::Context,
    state: &mut ExportDialogState,
    world: &TerrainWorld,
    status_toast: &mut String,
) -> Option<ExportAnvilRequest> {
    if !state.open {
        return None;
    }

    let mut pending_export: Option<ExportAnvilRequest> = None;
    let mut is_open = state.open;

    egui::Window::new("Export to Minecraft Java Edition")
        .open(&mut is_open)
        .default_width(500.0)
        .resizable(false)
        .show(ctx, |ui| {
            let total_w = world.world_block_width();
            let total_d = world.world_block_depth();
            let chunks_x = (total_w + 15) / 16;
            let chunks_z = (total_d + 15) / 16;
            let regions_x = (chunks_x + 31) / 32;
            let regions_z = (chunks_z + 31) / 32;
            let total_regions = regions_x * regions_z;
            let scale_suffix = if world.world_scale > 1 {
                format!(" • {}× scale", world.world_scale)
            } else {
                String::new()
            };

            mc_card(ui, "World Summary", None, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}×{} blocks  •  {} chunks ({} region{}){}",
                        total_w,
                        total_d,
                        chunks_x * chunks_z,
                        total_regions,
                        if total_regions == 1 { "" } else { "s" },
                        scale_suffix,
                    ))
                    .color(Color32::from_rgb(165, 225, 185)),
                );
                ui.label(
                    RichText::new(format!(
                        "{} layers  •  {} 3D objects  •  {} voxel edits",
                        world.layers.len(),
                        world.scene_objects.len(),
                        world.voxel_edits.len()
                    ))
                    .small()
                    .weak(),
                );
                if total_regions > 16 {
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(format!(
                            "Large world ({total_regions} .mca regions): streams one region at a time to keep RAM low."
                        ))
                        .small()
                        .color(Color32::from_rgb(245, 205, 120)),
                    );
                }
            });

            mc_card(ui, "World Options", None, |ui| {
                ui.horizontal(|ui| {
                    ui.label("World Name:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.opts.world_name)
                            .desired_width(240.0),
                    );
                });

                egui::ComboBox::from_label("Minecraft Version")
                    .selected_text(state.opts.version.label())
                    .show_ui(ui, |ui| {
                        for &v in MinecraftVersion::all() {
                            ui.selectable_value(&mut state.opts.version, v, v.label());
                        }
                    });

                ui.horizontal(|ui| {
                    ui.checkbox(&mut state.opts.creative_mode, "Creative Mode");
                    ui.checkbox(&mut state.opts.allow_cheats, "Allow Cheats");
                    ui.checkbox(&mut state.opts.bedrock_floor, "Bedrock Floor");
                });
            });

            mc_card(
                ui,
                "Playable Minecraft World (.mca + level.dat)",
                Some("Ready to open straight inside Minecraft Java Edition"),
                |ui| {
                    if let Some(saves_dir) = detect_minecraft_saves_dir() {
                        if mc_button_full(
                            ui,
                            &format!("Export Directly to .minecraft/saves/{}", state.opts.world_name),
                            McButtonTone::Emerald,
                        )
                        .clicked()
                        {
                            let mut opts = state.opts.clone();
                            opts.export_zip = false;
                            pending_export = Some(ExportAnvilRequest {
                                destination: saves_dir.join(&opts.world_name),
                                opts,
                            });
                        }
                        ui.add_space(4.0);
                    } else {
                        ui.label(
                            RichText::new(
                                "Tip: On Windows, %APPDATA%\\.minecraft\\saves is detected automatically.",
                            )
                            .small()
                            .weak(),
                        );
                    }

                    ui.horizontal(|ui| {
                        if mc_button(ui, "Export World Folder...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                let mut opts = state.opts.clone();
                                opts.export_zip = false;
                                pending_export = Some(ExportAnvilRequest {
                                    destination: dir.join(&opts.world_name),
                                    opts,
                                });
                            }
                        }
                        if mc_button(ui, "Export Playable .zip...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("ZIP World Archive", &["zip"])
                                .set_file_name(format!("{}.zip", state.opts.world_name))
                                .save_file()
                            {
                                let mut opts = state.opts.clone();
                                opts.export_zip = true;
                                pending_export = Some(ExportAnvilRequest {
                                    destination: path,
                                    opts,
                                });
                            }
                        }
                    });
                },
            );

            mc_section(
                ui,
                "export_advanced_formats",
                "Schematics & Heightmaps",
                Some("For WorldEdit / Axiom (.schem) or external terrain tools (.png)"),
                false,
                |ui| {
                    mc_slider_usize(
                        ui,
                        &mut state.schem_max_size,
                        32..=512,
                        "Max .schem Span",
                        " blocks",
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if mc_button(ui, "Export .schem...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Sponge Schematic", &["schem"])
                                .set_file_name(format!("{}.schem", state.opts.world_name))
                                .save_file()
                            {
                                match export_sponge_schem(
                                    world,
                                    &path,
                                    state.opts.version,
                                    state.schem_max_size,
                                ) {
                                    Ok((w, h, l)) => {
                                        *status_toast = format!(
                                            "Exported {w}×{h}×{l} Sponge Schematic to {}",
                                            path.display()
                                        );
                                        state.last_error = None;
                                    }
                                    Err(e) => state.last_error = Some(e),
                                }
                            }
                        }
                        if mc_button(ui, "Export Heightmap .png...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("PNG Image", &["png"])
                                .set_file_name(format!("{}_heightmap.png", state.opts.world_name))
                                .save_file()
                            {
                                match export_heightmap_png(world, &path) {
                                    Ok(()) => {
                                        *status_toast =
                                            format!("Exported heightmap PNG to {}", path.display());
                                        state.last_error = None;
                                    }
                                    Err(e) => state.last_error = Some(e),
                                }
                            }
                        }
                    });
                },
            );

            if let Some(ref rep) = state.last_report {
                mc_card(ui, "Last Export Succeeded", None, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} chunks ({} regions) • {} custom voxels in {} ms",
                            rep.chunks_written,
                            rep.regions_written,
                            rep.placed_voxels,
                            rep.elapsed_ms
                        ))
                        .small()
                        .color(Color32::from_rgb(130, 235, 165)),
                    );
                    ui.label(
                        RichText::new(format!("Saved to: {}", rep.output_path.display()))
                            .small()
                            .weak(),
                    );
                });
            }

            if let Some(ref err) = state.last_error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).color(Color32::from_rgb(255, 120, 120)));
            }
        });

    state.open = is_open;
    if pending_export.is_some() {
        state.open = false;
    }
    pending_export
}
