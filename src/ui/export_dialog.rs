use crate::export::anvil::{
    detect_minecraft_saves_dir, export_anvil_world, ExportOptions, ExportReport, MinecraftVersion,
};
use crate::export::export_heightmap_png;
use crate::export::schem::export_sponge_schem;
use crate::world::terrain::TerrainWorld;
use egui::{Color32, RichText};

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
) {
    if !state.open {
        return;
    }

    let mut is_open = state.open;
    egui::Window::new("Export Minecraft Java World")
        .open(&mut is_open)
        .default_width(480.0)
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
            ui.label(
                RichText::new(format!(
                    "Terrain: {}×{} blocks ({} chunks, {} region{}){} • {} 3D objects • {} edits",
                    total_w,
                    total_d,
                    chunks_x * chunks_z,
                    total_regions,
                    if total_regions == 1 { "" } else { "s" },
                    scale_suffix,
                    world.scene_objects.len(),
                    world.voxel_edits.len()
                ))
                .small()
                .weak(),
            );
            if total_regions > 16 {
                ui.label(
                    RichText::new(format!(
                        "Large multi-region export ({total_regions} .mca files): streams one region at a time to keep RAM low; writing may take extra disk space & time."
                    ))
                    .small()
                    .color(Color32::from_rgb(240, 200, 120)),
                );
            }
            ui.separator();

            ui.horizontal(|ui| {
                ui.label("World Name:");
                ui.text_edit_singleline(&mut state.opts.world_name);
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
                ui.checkbox(&mut state.opts.bedrock_floor, "Bedrock at Y=-64");
            });

            ui.add_space(8.0);
            ui.label(RichText::new("Playable Anvil World (.mca + level.dat)").strong());

            if let Some(saves_dir) = detect_minecraft_saves_dir() {
                if ui
                    .button(
                        RichText::new(format!(
                            "Export Directly to .minecraft/saves/{}",
                            state.opts.world_name
                        ))
                        .color(Color32::from_rgb(130, 235, 165))
                        .strong(),
                    )
                    .clicked()
                {
                    let mut opts = state.opts.clone();
                    opts.export_zip = false;
                    let target = saves_dir.join(&opts.world_name);
                    match export_anvil_world(world, &target, &opts) {
                        Ok(rep) => {
                            *status_toast = format!(
                                "Exported playable world ({} chunks) in {} ms",
                                rep.chunks_written, rep.elapsed_ms
                            );
                            state.last_error = None;
                            state.last_report = Some(rep);
                        }
                        Err(e) => state.last_error = Some(e),
                    }
                }
            } else {
                ui.label(
                    RichText::new("Tip: On Windows, %APPDATA%\\.minecraft\\saves is detected automatically.")
                        .small()
                        .weak(),
                );
            }

            ui.horizontal(|ui| {
                if ui.button("Export World Folder...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        let mut opts = state.opts.clone();
                        opts.export_zip = false;
                        let target = dir.join(&opts.world_name);
                        match export_anvil_world(world, &target, &opts) {
                            Ok(rep) => {
                                *status_toast = format!(
                                    "Exported {} chunks to {}",
                                    rep.chunks_written,
                                    rep.output_path.display()
                                );
                                state.last_error = None;
                                state.last_report = Some(rep);
                            }
                            Err(e) => state.last_error = Some(e),
                        }
                    }
                }

                if ui.button("Export Playable .zip...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("ZIP World Archive", &["zip"])
                        .set_file_name(format!("{}.zip", state.opts.world_name))
                        .save_file()
                    {
                        let mut opts = state.opts.clone();
                        opts.export_zip = true;
                        match export_anvil_world(world, &path, &opts) {
                            Ok(rep) => {
                                *status_toast = format!(
                                    "Exported ZIP ({} chunks) in {} ms",
                                    rep.chunks_written, rep.elapsed_ms
                                );
                                state.last_error = None;
                                state.last_report = Some(rep);
                            }
                            Err(e) => state.last_error = Some(e),
                        }
                    }
                }
            });

            ui.separator();
            ui.label(RichText::new("Schematics & Heightmaps").strong());
            ui.horizontal(|ui| {
                ui.label("Max .schem span:");
                ui.add(egui::DragValue::new(&mut state.schem_max_size).range(32..=512));
                if ui.button("Export WorldEdit .schem...").clicked() {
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
                if ui.button("Export Heightmap .png...").clicked() {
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

            if let Some(ref rep) = state.last_report {
                ui.add_space(6.0);
                egui::Frame::group(ui.style())
                    .fill(Color32::from_rgb(24, 48, 36))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "Exported {} chunks ({} .mca region) + {} custom voxels in {} ms.",
                                rep.chunks_written,
                                rep.regions_written,
                                rep.placed_voxels,
                                rep.elapsed_ms
                            ))
                            .color(Color32::from_rgb(155, 245, 180)),
                        );
                        ui.label(RichText::new(rep.output_path.display().to_string()).small());
                    });
            }

            if let Some(ref err) = state.last_error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).color(Color32::from_rgb(255, 120, 120)));
            }
        });
    state.open = is_open;
}
