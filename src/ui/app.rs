use crate::assets::brushes::{builtin_brushes, BrushAlpha};
use crate::assets::web_hub::{HeightmapTarget, WebAssetEvent, WebAssetHub};
use crate::tools::{apply_brush_dab, BrushFalloff, BrushSettings, ToolKind};
use crate::ui::asset_hub_panel::{draw_asset_hub_window, AssetHubUiState};
use crate::ui::export_dialog::{draw_export_dialog, ExportDialogState};
use crate::ui::inspector::{draw_inspector_panel, InspectorState};
use crate::viewport::camera::OrbitCamera;
use crate::viewport::renderer::{RenderFrameParams, TerrainGlRenderer};
use crate::world::biomes::{biome_by_index, builtin_biomes};
use crate::world::blocks::{block_color, builtin_blocks};
use crate::world::generators::TerrainPreset;
use crate::world::terrain::TerrainWorld;
use eframe::egui_glow;
use egui::{Color32, RichText, Sense};
use glam::Vec3;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub struct TerraForgeApp {
    world: TerrainWorld,
    camera: OrbitCamera,
    brush: BrushSettings,
    brushes: Vec<BrushAlpha>,
    web_hub: WebAssetHub,
    asset_hub_ui: AssetHubUiState,
    inspector: InspectorState,
    export_ui: ExportDialogState,
    renderer: Arc<Mutex<Option<TerrainGlRenderer>>>,
    hover_hit: Option<Vec3>,
    stroke_active: bool,
    start_time: Instant,
    last_frame: Instant,
    status_toast: String,
}

impl TerraForgeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Sleek dark studio visuals
        let mut visuals = egui::Visuals::dark();
        visuals.window_fill = Color32::from_rgb(22, 25, 32);
        visuals.panel_fill = Color32::from_rgb(20, 23, 30);
        visuals.faint_bg_color = Color32::from_rgb(28, 32, 40);
        cc.egui_ctx.set_visuals(visuals);

        let world = TerrainWorld::new(512, 512, TerrainPreset::AlpineMountains, 42);
        let camera = OrbitCamera::for_world(world.width, world.depth);
        let brushes = builtin_brushes();

        let gl_renderer = cc.gl.as_ref().and_then(|gl| {
            match TerrainGlRenderer::new(gl) {
                Ok(mut r) => {
                    r.sync_world(gl, &world);
                    Some(r)
                }
                Err(e) => {
                    log::error!("OpenGL renderer init failed: {e}");
                    None
                }
            }
        });

        let mut export_ui = ExportDialogState::default();
        export_ui.opts.world_name = world.name.clone();

        Self {
            world,
            camera,
            brush: BrushSettings::default(),
            brushes,
            web_hub: WebAssetHub::new(),
            asset_hub_ui: AssetHubUiState::default(),
            inspector: InspectorState::default(),
            export_ui,
            renderer: Arc::new(Mutex::new(gl_renderer)),
            hover_hit: None,
            stroke_active: false,
            start_time: Instant::now(),
            last_frame: Instant::now(),
            status_toast: "Welcome to TerraForge! LMB sculpts in 3D, RMB orbits, Scroll zooms. Open the 1-Click Web Asset Hub to pull real-world Earth DEMs & schematics!".into(),
        }
    }

    fn process_web_asset_events(&mut self) {
        for ev in self.web_hub.poll_events() {
            match ev {
                WebAssetEvent::HeightmapReady { brush, target } => {
                    let name = brush.name.clone();
                    match target {
                        HeightmapTarget::ApplyToTerrain { min_y, max_y } => {
                            self.world.apply_heightmap_image(
                                brush.width,
                                brush.height,
                                &brush.data,
                                min_y,
                                max_y,
                            );
                            self.status_toast =
                                format!("1-Click Imported real terrain heightmap '{name}'!");
                        }
                        HeightmapTarget::EquipAsBrush => {
                            self.brushes.push(brush);
                            self.brush.active_alpha_index = self.brushes.len() - 1;
                            self.brush.tool = ToolKind::StampBrush;
                            self.brush.falloff = BrushFalloff::ActiveAlpha;
                            self.status_toast =
                                format!("1-Click Equipped '{name}' on Alpha Stamp Brush!");
                        }
                    }
                    self.web_hub.last_status = self.status_toast.clone();
                }
                WebAssetEvent::ObjectsReady {
                    objects,
                    source_label,
                } => {
                    let count = objects.len();
                    let mut first_id = None;
                    for obj in objects {
                        let id = self.world.register_object(obj);
                        if first_id.is_none() {
                            first_id = Some(id);
                        }
                    }
                    if let Some(id) = first_id {
                        self.brush.selected_object_id = id;
                        self.brush.tool = ToolKind::ObjectScatter;
                    }
                    self.status_toast = format!(
                        "1-Click Imported {count} 3D object(s) from '{source_label}' — ready to scatter!"
                    );
                    self.web_hub.last_status = self.status_toast.clone();
                }
                WebAssetEvent::PaletteReady { palette } => {
                    let name = palette.name.clone();
                    self.world.apply_material_palette(&palette);
                    self.status_toast = format!("1-Click Applied web material palette '{name}'!");
                    self.web_hub.last_status = self.status_toast.clone();
                }
                WebAssetEvent::PlacesFound { query, results } => {
                    self.web_hub.last_status =
                        format!("Found {} location(s) for \"{query}\".", results.len());
                    self.web_hub.place_results = results;
                }
                WebAssetEvent::GitHubReposFound { query, repos } => {
                    self.web_hub.last_status = format!(
                        "Found {} GitHub repositories for \"{query}\". Click 'Scan Assets' on any repo.",
                        repos.len()
                    );
                    self.web_hub.github_repos = repos;
                }
                WebAssetEvent::GitHubFilesFound { repo, files } => {
                    self.web_hub.last_status = format!(
                        "Scanned {repo}: found {} importable schematic/brush asset(s).",
                        files.len()
                    );
                    self.web_hub.inspected_repo = Some(repo);
                    self.web_hub.repo_files = files;
                }
                WebAssetEvent::Status(msg) => {
                    self.status_toast = msg;
                }
                WebAssetEvent::Error(err) => {
                    self.status_toast = format!("Asset error: {err}");
                }
            }
        }
    }

    fn sun_direction(&self) -> Vec3 {
        let az = self.inspector.sun_azimuth_deg.to_radians();
        let el = self.inspector.sun_elevation_deg.to_radians();
        Vec3::new(el.cos() * az.cos(), el.sin(), el.cos() * az.sin()).normalize()
    }
}

impl eframe::App for TerraForgeApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.1);
        self.last_frame = now;

        self.process_web_asset_events();
        if self.web_hub.busy_count > 0 {
            ctx.request_repaint();
        }

        // Global shortcuts: Ctrl+Z / Ctrl+Y / [ and ] for brush size
        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Z) {
                if self.world.undo() {
                    self.status_toast = "Undo".into();
                }
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Y) {
                if self.world.redo() {
                    self.status_toast = "Redo".into();
                }
            }
            if i.key_pressed(egui::Key::OpenBracket) {
                self.brush.radius = (self.brush.radius - 4.0).max(3.0);
            }
            if i.key_pressed(egui::Key::CloseBracket) {
                self.brush.radius = (self.brush.radius + 4.0).min(140.0);
            }
        });

        // 1. Top Studio Header Bar
        egui::TopBottomPanel::top("top_toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("TERRAFORGE")
                        .strong()
                        .size(16.0)
                        .color(Color32::from_rgb(100, 225, 175)),
                );
                ui.separator();

                if ui.button("Open .tforge").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("TerraForge Project", &["tforge"])
                        .pick_file()
                    {
                        match TerrainWorld::load_project(&path) {
                            Ok(loaded) => {
                                self.camera.set_perspective_preset(loaded.width, loaded.depth);
                                self.export_ui.opts.world_name = loaded.name.clone();
                                self.world = loaded;
                                self.status_toast = format!("Opened {}", path.display());
                            }
                            Err(e) => self.status_toast = format!("Open failed: {e}"),
                        }
                    }
                }
                if ui.button("Save .tforge").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("TerraForge Project", &["tforge"])
                        .set_file_name(format!("{}.tforge", self.world.name))
                        .save_file()
                    {
                        match self.world.save_project(&path) {
                            Ok(()) => self.status_toast = format!("Saved {}", path.display()),
                            Err(e) => self.status_toast = format!("Save failed: {e}"),
                        }
                    }
                }

                ui.separator();
                if ui
                    .add_enabled(self.world.can_undo(), egui::Button::new("Undo"))
                    .clicked()
                {
                    self.world.undo();
                }
                if ui
                    .add_enabled(self.world.can_redo(), egui::Button::new("Redo"))
                    .clicked()
                {
                    self.world.redo();
                }

                ui.separator();
                let hub_btn = ui.selectable_label(
                    self.asset_hub_ui.open,
                    RichText::new("1-Click Web Asset Hub")
                        .strong()
                        .color(Color32::from_rgb(115, 210, 255)),
                );
                if hub_btn.clicked() {
                    self.asset_hub_ui.open = !self.asset_hub_ui.open;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(
                            RichText::new("Export Minecraft World (.mca / .schem)")
                                .strong()
                                .color(Color32::from_rgb(130, 240, 155)),
                        )
                        .clicked()
                    {
                        self.export_ui.open = true;
                    }
                });
            });
        });

        // 2. Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.status_toast).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(hit) = self.hover_hit {
                        let ix = (hit.x.round() as usize).min(self.world.width - 1);
                        let iz = (hit.z.round() as usize).min(self.world.depth - 1);
                        let idx = self.world.idx(ix, iz);
                        let slope = self.world.slopes_deg[idx];
                        let bname = &biome_by_index(self.world.biomes[idx]).name;
                        ui.label(
                            RichText::new(format!(
                                "X: {}  Y: {:.1}  Z: {}  |  Slope: {:.1}°  |  Biome: {}  |  Objects: {}",
                                ix,
                                hit.y,
                                iz,
                                slope,
                                bname,
                                self.world.placed_objects.len()
                            ))
                            .small()
                            .color(Color32::from_rgb(185, 215, 240)),
                        );
                    } else {
                        ui.label(
                            RichText::new(self.brush.tool.hint())
                                .small()
                                .weak(),
                        );
                    }
                });
            });
        });

        // 3. Left Tool & Brush Shelf
        egui::SidePanel::left("tool_shelf")
            .default_width(235.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new("3D Sculpt & Paint Tools").strong());
                    ui.add_space(4.0);
                    for &tool in ToolKind::all() {
                        let sel = self.brush.tool == tool;
                        if ui
                            .add_sized(
                                [ui.available_width(), 26.0],
                                egui::SelectableLabel::new(sel, tool.label()),
                            )
                            .clicked()
                        {
                            self.brush.tool = tool;
                        }
                    }

                    ui.separator();
                    ui.label(RichText::new("Brush Settings").strong());
                    ui.add(egui::Slider::new(&mut self.brush.radius, 3.0..=140.0).text("Radius"));
                    ui.add(egui::Slider::new(&mut self.brush.strength, 0.05..=2.0).text("Strength"));

                    egui::ComboBox::from_label("Falloff")
                        .selected_text(self.brush.falloff.label())
                        .show_ui(ui, |ui| {
                            for &f in BrushFalloff::all() {
                                ui.selectable_value(&mut self.brush.falloff, f, f.label());
                            }
                        });

                    if matches!(self.brush.tool, ToolKind::StampBrush)
                        || self.brush.falloff == BrushFalloff::ActiveAlpha
                    {
                        ui.add(
                            egui::Slider::new(&mut self.brush.rotation_deg, 0.0..=360.0)
                                .text("Angle °"),
                        );
                        let cur_name = self
                            .brushes
                            .get(self.brush.active_alpha_index)
                            .map(|b| b.name.as_str())
                            .unwrap_or("None");
                        egui::ComboBox::from_label("Alpha")
                            .selected_text(cur_name)
                            .show_ui(ui, |ui| {
                                for (i, b) in self.brushes.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.brush.active_alpha_index,
                                        i,
                                        &b.name,
                                    );
                                }
                            });
                    }

                    if self.brush.tool == ToolKind::Terrace {
                        ui.add(
                            egui::Slider::new(&mut self.brush.terrace_step, 2.0..=28.0)
                                .text("Step Height"),
                        );
                    }

                    if self.brush.tool == ToolKind::Flatten {
                        ui.add(
                            egui::Slider::new(&mut self.brush.flatten_height, -40.0..=260.0)
                                .text("Target Y"),
                        );
                    }

                    if self.brush.tool == ToolKind::BlockPaint {
                        ui.separator();
                        ui.label(RichText::new("Paint Block").strong());
                        for bdef in builtin_blocks() {
                            if bdef.id == "minecraft:air" {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                let c = block_color(&bdef.id);
                                let (r, _) = ui.allocate_exact_size(
                                    egui::vec2(12.0, 12.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    r,
                                    2.0,
                                    Color32::from_rgb(
                                        (c[0] * 255.0) as u8,
                                        (c[1] * 255.0) as u8,
                                        (c[2] * 255.0) as u8,
                                    ),
                                );
                                if ui
                                    .selectable_label(
                                        self.brush.selected_block == bdef.id,
                                        &bdef.display_name,
                                    )
                                    .clicked()
                                {
                                    self.brush.selected_block = bdef.id.clone();
                                }
                            });
                        }
                    }

                    if self.brush.tool == ToolKind::BiomePaint {
                        ui.separator();
                        ui.label(RichText::new("Paint Biome").strong());
                        for bdef in builtin_biomes() {
                            ui.horizontal(|ui| {
                                let c = bdef.color;
                                let (r, _) = ui.allocate_exact_size(
                                    egui::vec2(12.0, 12.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    r,
                                    2.0,
                                    Color32::from_rgb(
                                        (c[0] * 255.0) as u8,
                                        (c[1] * 255.0) as u8,
                                        (c[2] * 255.0) as u8,
                                    ),
                                );
                                if ui
                                    .selectable_label(
                                        self.brush.selected_biome == bdef.index,
                                        &bdef.name,
                                    )
                                    .clicked()
                                {
                                    self.brush.selected_biome = bdef.index;
                                }
                            });
                        }
                    }

                    if self.brush.tool == ToolKind::ObjectScatter {
                        ui.separator();
                        ui.label(RichText::new("3D Object Scatter").strong());
                        ui.add(
                            egui::Slider::new(&mut self.brush.scatter_spacing, 3.0..=32.0)
                                .text("Min Spacing"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.brush.scatter_max_slope, 5.0..=85.0)
                                .text("Max Slope °"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.brush.scatter_sink, -4..=2)
                                .text("Root Sink Y"),
                        );
                        for id in &self.world.object_order {
                            if let Some(obj) = self.world.objects.get(id) {
                                if ui
                                    .selectable_label(
                                        self.brush.selected_object_id == obj.id,
                                        &obj.name,
                                    )
                                    .clicked()
                                {
                                    self.brush.selected_object_id = obj.id.clone();
                                }
                            }
                        }
                    }
                });
            });

        // 4. Right Studio Inspector (Auto-Texture Rules, Generators/Erosion, View)
        egui::SidePanel::right("studio_inspector")
            .default_width(290.0)
            .resizable(true)
            .show(ctx, |ui| {
                draw_inspector_panel(
                    ui,
                    &mut self.inspector,
                    &mut self.world,
                    &mut self.camera,
                    &mut self.status_toast,
                );
            });

        // 5. Central Hardware-Accelerated OpenGL 3D Viewport
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let response = ui.allocate_rect(rect, Sense::click_and_drag());
                let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);

                // Camera navigation: RMB or Alt+LMB orbits, MMB or Shift+RMB pans, Scroll zooms
                let alt_down = ctx.input(|i| i.modifiers.alt);
                let shift_down = ctx.input(|i| i.modifiers.shift);

                if response.dragged_by(egui::PointerButton::Secondary) {
                    let delta = response.drag_delta();
                    if shift_down {
                        self.camera.pan(delta.x, delta.y);
                    } else {
                        self.camera.orbit(delta.x, delta.y);
                    }
                } else if response.dragged_by(egui::PointerButton::Middle) {
                    let delta = response.drag_delta();
                    self.camera.pan(delta.x, delta.y);
                } else if alt_down && response.dragged_by(egui::PointerButton::Primary) {
                    let delta = response.drag_delta();
                    self.camera.orbit(delta.x, delta.y);
                }

                if response.hovered() {
                    let scroll = ctx.input(|i| i.raw_scroll_delta.y);
                    if scroll.abs() > 0.01 {
                        self.camera.zoom(scroll);
                    }
                }

                // Raycast cursor into 3D terrain
                self.hover_hit = response.hover_pos().and_then(|pos| {
                    let nx = (pos.x - rect.left()) / rect.width().max(1.0);
                    let ny = (pos.y - rect.top()) / rect.height().max(1.0);
                    let (orig, dir) = self.camera.screen_to_ray(nx, ny, aspect);
                    self.world.raycast(orig, dir)
                });

                // 3D Sculpting / Painting on Left Mouse Button
                let sculpting_now = !alt_down
                    && (response.dragged_by(egui::PointerButton::Primary)
                        || response.is_pointer_button_down_on()
                            && ctx.input(|i| i.pointer.primary_down()));

                if sculpting_now {
                    if let Some(hit) = self.hover_hit {
                        if !self.stroke_active {
                            self.world.push_undo_snapshot();
                            if self.brush.tool == ToolKind::Flatten {
                                self.brush.flatten_height = hit.y;
                            }
                            self.stroke_active = true;
                        }
                        apply_brush_dab(
                            &mut self.world,
                            &mut self.brush,
                            &self.brushes,
                            hit.x,
                            hit.z,
                            shift_down,
                            dt,
                        );
                        ctx.request_repaint();
                    }
                } else {
                    self.stroke_active = false;
                }

                // Sync GPU buffers if terrain or placed objects changed
                if let Some(gl) = frame.gl() {
                    if let Ok(mut guard) = self.renderer.lock() {
                        if let Some(ref mut r) = *guard {
                            r.sync_world(gl, &self.world);
                        }
                    }
                }

                // Paint 3D OpenGL scene inside egui central rect
                let brush_color = if shift_down {
                    [1.0, 0.35, 0.25]
                } else {
                    [0.25, 0.92, 0.98]
                };
                let params = RenderFrameParams {
                    view_proj: self.camera.view_proj(aspect),
                    camera_pos: self.camera.eye(),
                    sun_dir: self.sun_direction(),
                    sea_level: self.world.sea_level,
                    world_width: (self.world.width - 1) as f32,
                    world_depth: (self.world.depth - 1) as f32,
                    show_water: self.inspector.show_water,
                    show_wireframe: self.inspector.show_wireframe,
                    show_chunk_grid: self.inspector.show_chunk_grid,
                    brush_hit: self.hover_hit,
                    brush_radius: self.brush.radius,
                    brush_color,
                    time_sec: self.start_time.elapsed().as_secs_f32(),
                };

                let renderer_arc = self.renderer.clone();
                let cb = egui_glow::CallbackFn::new(move |_info, painter| {
                    if let Ok(guard) = renderer_arc.lock() {
                        if let Some(ref r) = *guard {
                            r.paint(painter.gl(), &params);
                        }
                    }
                });
                ui.painter().add(egui::PaintCallback {
                    rect,
                    callback: Arc::new(cb),
                });

                // Subtle floating HUD pill in top-left of 3D viewport
                let hud_pos = rect.left_top() + egui::vec2(12.0, 10.0);
                ui.painter().text(
                    hud_pos,
                    egui::Align2::LEFT_TOP,
                    format!(
                        "{}  •  {}  •  [ / ] Brush Size  •  RMB Orbit  •  Shift+RMB Pan",
                        self.brush.tool.label(),
                        self.world.overlay.label()
                    ),
                    egui::FontId::proportional(12.5),
                    Color32::from_rgba_unmultiplied(235, 245, 255, 210),
                );
            });

        // 6. Floating 1-Click Web Asset Hub & Export Dialog
        draw_asset_hub_window(
            ctx,
            &mut self.asset_hub_ui,
            &mut self.web_hub,
            &mut self.world,
            &mut self.brush,
            &self.brushes,
            &mut self.status_toast,
        );
        draw_export_dialog(ctx, &mut self.export_ui, &self.world, &mut self.status_toast);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            if let Ok(mut guard) = self.renderer.lock() {
                if let Some(r) = guard.take() {
                    r.destroy(gl);
                }
            }
        }
    }
}
