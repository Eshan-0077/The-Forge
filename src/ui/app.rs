use crate::assets::brushes::{builtin_brushes, BrushAlpha};
use crate::assets::model_importer::import_3d_model_file;
use crate::assets::web_hub::{HeightmapTarget, WebAssetEvent, WebAssetHub};
use crate::tools::{
    apply_brush_dab, BrushFalloff, BrushSettings, EditVoxelTool, EditorMode, ToolKind,
};
use crate::ui::asset_hub_panel::{draw_asset_hub_window, AssetHubUiState};
use crate::ui::export_dialog::{draw_export_dialog, ExportDialogState};
use crate::ui::inspector::{draw_inspector_panel, InspectorState, InspectorTab};
use crate::viewport::camera::OrbitCamera;
use crate::viewport::renderer::{
    push_transform_gizmo, push_wireframe_box, GizmoMode, RenderFrameParams, TerrainGlRenderer,
};
use crate::viewport::textures::MinecraftTextureAtlas;
use crate::world::biomes::{biome_by_index, builtin_biomes, BiomePrecipitation};
use crate::world::blocks::{block_color, builtin_blocks};
use crate::world::generators::TerrainPreset;
use crate::world::objects::ray_aabb_intersect;
use crate::world::paths::{
    bake_path_to_world, builtin_path_palettes, compute_path_spine, BridgeStyle, PathDraft,
};
use crate::world::terrain::{TerrainWorld, WeatherMode};
use eframe::egui_glow;
use egui::{Color32, RichText, Sense};
use glam::Vec3;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Clone)]
struct ActiveTransform {
    uid: u64,
    mode: GizmoMode,
    axis_lock: Option<usize>,
    /// True when activated via G/R/S hotkey (click or Enter confirms, Esc/RMB cancels);
    /// False when dragging a 3D gizmo arrow directly (releasing LMB confirms).
    modal: bool,
    orig_pos: [f32; 3],
    orig_rot: [f32; 3],
    orig_scale: [f32; 3],
    start_mouse: [f32; 2],
}

struct NewWorldDialogState {
    open: bool,
    preset: TerrainPreset,
    size: usize,
    seed: u32,
    sea_level: f32,
    auto_ocean: bool,
    default_biome: u8,
}

impl Default for NewWorldDialogState {
    fn default() -> Self {
        Self {
            open: false,
            preset: TerrainPreset::FlatGrassY64,
            size: 256,
            seed: 42,
            sea_level: 62.0,
            auto_ocean: true,
            default_biome: 0, // Plains
        }
    }
}

pub struct TheForgeApp {
    world: TerrainWorld,
    camera: OrbitCamera,
    atlas: MinecraftTextureAtlas,
    brush: BrushSettings,
    brushes: Vec<BrushAlpha>,
    path_draft: PathDraft,
    web_hub: WebAssetHub,
    asset_hub_ui: AssetHubUiState,
    inspector: InspectorState,
    export_ui: ExportDialogState,
    new_world_ui: NewWorldDialogState,
    renderer: Arc<Mutex<Option<TerrainGlRenderer>>>,
    hover_hit: Option<Vec3>,
    edit_hover: Option<([i32; 3], [i32; 3], [i32; 3], String)>,
    gizmo_mode: GizmoMode,
    hovered_gizmo_axis: Option<usize>,
    active_transform: Option<ActiveTransform>,
    last_local_mouse: [f32; 2],
    stroke_active: bool,
    start_time: Instant,
    last_frame: Instant,
    status_toast: String,
}

impl TheForgeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.window_fill = Color32::from_rgb(22, 25, 32);
        visuals.panel_fill = Color32::from_rgb(20, 23, 30);
        visuals.faint_bg_color = Color32::from_rgb(28, 32, 40);
        cc.egui_ctx.set_visuals(visuals);

        // Start cleanly on a crisp Minecraft Flat Grass World at Y=64 with Auto-Ocean at Y=62!
        let mut world = TerrainWorld::new_configured(
            256,
            256,
            TerrainPreset::FlatGrassY64,
            42,
            62.0,
            true,
            0,
        );
        let camera = OrbitCamera::for_world(world.width, world.depth);
        let brushes = builtin_brushes();

        // Build crisp 16x16 Minecraft texture atlas & auto-load authentic vanilla textures if installed!
        let mut atlas = MinecraftTextureAtlas::new_builtin();
        let tex_status = match atlas.try_load_installed_minecraft() {
            Ok(n) => format!("Loaded {n} authentic Minecraft textures from local installation."),
            Err(_) => {
                "Flat Grass World (Y=64, Auto-Ocean Y=62). Tip: click 'Textures' to load your local Minecraft .jar or resource pack.".to_string()
            }
        };

        let gl_renderer = cc.gl.as_ref().and_then(|gl| {
            match TerrainGlRenderer::new(gl, &atlas) {
                Ok(mut r) => {
                    r.sync_world(gl, &mut world, &atlas);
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
            atlas,
            brush: BrushSettings::default(),
            brushes,
            path_draft: PathDraft::default(),
            web_hub: WebAssetHub::new(),
            asset_hub_ui: AssetHubUiState::default(),
            inspector: InspectorState::default(),
            export_ui,
            new_world_ui: NewWorldDialogState::default(),
            renderer: Arc::new(Mutex::new(gl_renderer)),
            hover_hit: None,
            edit_hover: None,
            gizmo_mode: GizmoMode::Move,
            hovered_gizmo_axis: None,
            active_transform: None,
            last_local_mouse: [0.0, 0.0],
            stroke_active: false,
            start_time: Instant::now(),
            last_frame: Instant::now(),
            status_toast: tex_status,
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
                            self.status_toast = format!("Applied heightmap '{name}' to terrain");
                        }
                        HeightmapTarget::EquipAsBrush => {
                            self.brushes.push(brush);
                            self.brush.active_alpha_index = self.brushes.len() - 1;
                            self.brush.tool = ToolKind::StampBrush;
                            self.brush.falloff = BrushFalloff::ActiveAlpha;
                            self.status_toast = format!("Equipped '{name}' on Alpha Stamp Brush");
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
                        let cx = self.world.width as f32 * 0.5;
                        let cz = self.world.depth as f32 * 0.5;
                        let cy = self.world.sample_height_bilinear(cx, cz) + 1.0;
                        self.world.spawn_scene_object(&id, Vec3::new(cx, cy, cz));
                        self.brush.selected_object_id = id;
                        self.brush.tool = ToolKind::ModelPlace;
                        self.inspector.tab = InspectorTab::SceneObject;
                    }
                    self.status_toast = format!(
                        "Imported {count} model/schematic(s) from '{source_label}' and placed in world"
                    );
                    self.web_hub.last_status = self.status_toast.clone();
                }
                WebAssetEvent::PaletteReady { palette } => {
                    let name = palette.name.clone();
                    self.world.apply_material_palette(&palette);
                    self.status_toast = format!("Applied palette '{name}'");
                    self.web_hub.last_status = self.status_toast.clone();
                }
                WebAssetEvent::PlacesFound { query, results } => {
                    self.web_hub.last_status =
                        format!("Found {} location(s) for \"{query}\".", results.len());
                    self.web_hub.place_results = results;
                }
                WebAssetEvent::GitHubReposFound { query, repos } => {
                    self.web_hub.last_status = format!(
                        "Found {} repositories for \"{query}\". Click 'Browse Files' on any repo.",
                        repos.len()
                    );
                    self.web_hub.github_repos = repos;
                }
                WebAssetEvent::GitHubFilesFound { repo, files } => {
                    self.web_hub.last_status = format!(
                        "Found {} compatible asset(s) in {repo}.",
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

    fn current_atmosphere(&self) -> ([f32; 3], [f32; 3], f32, BiomePrecipitation) {
        let cx = (self.camera.target.x.round() as i32).clamp(0, self.world.width as i32 - 1) as usize;
        let cz = (self.camera.target.z.round() as i32).clamp(0, self.world.depth as i32 - 1) as usize;
        let b = biome_by_index(self.world.biomes[cz * self.world.width + cx]);
        let precip = match self.world.weather_mode {
            WeatherMode::AutoByBiome => b.precipitation,
            WeatherMode::Clear => BiomePrecipitation::None,
            WeatherMode::Rain => BiomePrecipitation::Rain,
            WeatherMode::Snow => BiomePrecipitation::Snow,
            WeatherMode::CherryPetals => BiomePrecipitation::CherryPetals,
        };
        (b.sky_color, b.fog_color, b.fog_density, precip)
    }

    fn selected_gizmo_frame(&self) -> Option<(Vec3, f32)> {
        let sobj = self.world.selected_scene_object()?;
        if !sobj.visible {
            return None;
        }
        let (bmin, bmax) = sobj.world_bounds(&self.world.objects);
        let center = (bmin + bmax) * 0.5;
        let span = (bmax - bmin).length().clamp(10.0, 32.0) * 0.50;
        Some((center, span))
    }

    fn pick_gizmo_axis(&self, local_mouse: [f32; 2], rect_w: f32, rect_h: f32) -> Option<usize> {
        let (center, span) = self.selected_gizmo_frame()?;
        let o2d = self.camera.project_to_screen(center, rect_w, rect_h)?;
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let mut best: Option<(f32, usize)> = None;

        for (i, &dir) in axes.iter().enumerate() {
            if let Some(t2d) = self.camera.project_to_screen(center + dir * span, rect_w, rect_h) {
                let d = point_to_seg_dist(local_mouse, o2d, t2d);
                if d < 14.0 && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
            if self.gizmo_mode == GizmoMode::Rotate {
                let (u_vec, v_vec) = match i {
                    0 => (Vec3::Y, Vec3::Z),
                    1 => (Vec3::X, Vec3::Z),
                    _ => (Vec3::X, Vec3::Y),
                };
                let segs = 24usize;
                let r = span * 0.92;
                for s in 0..segs {
                    let a0 = (s as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = ((s + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    if let (Some(p0), Some(p1)) = (
                        self.camera.project_to_screen(
                            center + (u_vec * a0.cos() + v_vec * a0.sin()) * r,
                            rect_w,
                            rect_h,
                        ),
                        self.camera.project_to_screen(
                            center + (u_vec * a1.cos() + v_vec * a1.sin()) * r,
                            rect_w,
                            rect_h,
                        ),
                    ) {
                        let d = point_to_seg_dist(local_mouse, p0, p1);
                        if d < 11.0 && best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, i));
                        }
                    }
                }
            }
        }
        best.map(|(_, idx)| idx)
    }

    fn start_object_transform(
        &mut self,
        mode: GizmoMode,
        axis_lock: Option<usize>,
        modal: bool,
        start_mouse: [f32; 2],
    ) {
        let Some(sobj) = self.world.selected_scene_object().cloned() else {
            return;
        };
        self.world.push_undo_snapshot();
        self.gizmo_mode = mode;
        self.active_transform = Some(ActiveTransform {
            uid: sobj.uid,
            mode,
            axis_lock,
            modal,
            orig_pos: sobj.position,
            orig_rot: sobj.rotation_deg,
            orig_scale: sobj.scale,
            start_mouse,
        });
    }

    fn cancel_active_transform(&mut self) {
        if let Some(tr) = self.active_transform.take() {
            if let Some(sobj) = self.world.scene_objects.iter_mut().find(|o| o.uid == tr.uid) {
                sobj.position = tr.orig_pos;
                sobj.rotation_deg = tr.orig_rot;
                sobj.scale = tr.orig_scale;
                self.world.objects_revision += 1;
            }
            self.status_toast = "Cancelled transform".into();
        }
    }

    fn apply_active_transform(
        &mut self,
        local_mouse: [f32; 2],
        rect_w: f32,
        rect_h: f32,
        fine_precision: bool,
    ) {
        let Some(tr) = self.active_transform.clone() else {
            return;
        };
        let dx = local_mouse[0] - tr.start_mouse[0];
        let dy = local_mouse[1] - tr.start_mouse[1];
        let prec = if fine_precision { 0.25 } else { 1.0 };

        // Precompute screen-space axis projection if locked
        let axis_move_amount = if tr.mode == GizmoMode::Move {
            if let Some(axis_idx) = tr.axis_lock {
                let origin = Vec3::from_array(tr.orig_pos);
                let dir = match axis_idx {
                    0 => Vec3::X,
                    1 => Vec3::Y,
                    _ => Vec3::Z,
                };
                if let (Some(p0), Some(p1)) = (
                    self.camera.project_to_screen(origin, rect_w, rect_h),
                    self.camera.project_to_screen(origin + dir * 10.0, rect_w, rect_h),
                ) {
                    let sdx = p1[0] - p0[0];
                    let sdy = p1[1] - p0[1];
                    let len_sq = (sdx * sdx + sdy * sdy).max(4.0);
                    // Exact world blocks moved along axis matching mouse motion!
                    ((dx * sdx + dy * sdy) / len_sq) * 10.0 * prec
                } else {
                    dx * 0.15 * prec
                }
            } else {
                0.0
            }
        } else {
            0.0
        };

        let cam_forward = (self.camera.target - self.camera.eye()).normalize_or_zero();
        let flat_fwd = Vec3::new(cam_forward.x, 0.0, cam_forward.z).normalize_or_zero();
        let flat_right = flat_fwd.cross(Vec3::Y).normalize_or_zero();
        let move_scale = (self.camera.distance * 0.0022).clamp(0.06, 0.65) * prec;

        if let Some(sobj) = self.world.scene_objects.iter_mut().find(|o| o.uid == tr.uid) {
            match tr.mode {
                GizmoMode::Move => {
                    let mut pos = tr.orig_pos;
                    if let Some(axis_idx) = tr.axis_lock {
                        pos[axis_idx] = (tr.orig_pos[axis_idx] + axis_move_amount).round();
                    } else {
                        let world_delta = flat_right * (dx * move_scale) + flat_fwd * (-dy * move_scale);
                        pos[0] = (tr.orig_pos[0] + world_delta.x).round();
                        pos[2] = (tr.orig_pos[2] + world_delta.z).round();
                    }
                    sobj.position = pos;
                }
                GizmoMode::Rotate => {
                    let mut rot = tr.orig_rot;
                    let deg_delta = dx * 0.55 * prec;
                    let target_axis = tr.axis_lock.unwrap_or(1); // Default free Rotate spins Yaw (Y)!
                    let raw = tr.orig_rot[target_axis] + deg_delta;
                    rot[target_axis] = ((raw + 180.0).rem_euclid(360.0)) - 180.0;
                    sobj.rotation_deg = rot;
                }
                GizmoMode::Scale => {
                    let mut sc = tr.orig_scale;
                    let factor = (1.0 + (dx - dy) * 0.006 * prec).clamp(0.15, 6.0);
                    if let Some(axis_idx) = tr.axis_lock {
                        sc[axis_idx] = (tr.orig_scale[axis_idx] * factor).clamp(0.15, 6.0);
                    } else {
                        sc[0] = (tr.orig_scale[0] * factor).clamp(0.15, 6.0);
                        sc[1] = (tr.orig_scale[1] * factor).clamp(0.15, 6.0);
                        sc[2] = (tr.orig_scale[2] * factor).clamp(0.15, 6.0);
                    }
                    sobj.scale = sc;
                }
            }
            self.world.objects_revision += 1;
        }
    }

    fn build_overlay_lines(&self) -> Vec<([f32; 3], [f32; 3], [f32; 3])> {
        let mut lines = Vec::new();

        // 1. Blender/Axiom-style Orange Selection Box & Interactive RGB Transform Gizmo
        if let Some(sobj) = self.world.selected_scene_object() {
            if sobj.visible {
                let (bmin, bmax) = sobj.world_bounds(&self.world.objects);
                let outline_col = if self.brush.mode == EditorMode::EditMode {
                    [0.35, 0.92, 1.0]
                } else {
                    [1.0, 0.56, 0.14]
                };
                push_wireframe_box(&mut lines, bmin - Vec3::splat(0.08), bmax + Vec3::splat(0.08), outline_col);
                if self.brush.mode == EditorMode::ObjectMode {
                    let center = (bmin + bmax) * 0.5;
                    let span = (bmax - bmin).length().clamp(10.0, 32.0) * 0.50;
                    let hi_axis = self
                        .active_transform
                        .as_ref()
                        .and_then(|t| t.axis_lock)
                        .or(self.hovered_gizmo_axis);
                    let show_rail = self
                        .active_transform
                        .as_ref()
                        .is_some_and(|t| t.axis_lock.is_some());
                    let mode = self
                        .active_transform
                        .as_ref()
                        .map(|t| t.mode)
                        .unwrap_or(self.gizmo_mode);
                    push_transform_gizmo(&mut lines, center, span, mode, hi_axis, show_rail);
                }
            }
        }

        // 2. Edit Mode hovered voxel highlight (yellow = targeted block, green = placement neighbor!)
        if self.brush.mode == EditorMode::EditMode {
            if let Some((wpos, normal, _, _)) = &self.edit_hover {
                let p0 = Vec3::new(wpos[0] as f32, wpos[1] as f32, wpos[2] as f32);
                push_wireframe_box(
                    &mut lines,
                    p0 - Vec3::splat(0.03),
                    p0 + Vec3::splat(1.03),
                    [1.0, 0.92, 0.2],
                );
                if self.brush.edit_tool == EditVoxelTool::PlaceBlock {
                    let np = p0 + Vec3::new(normal[0] as f32, normal[1] as f32, normal[2] as f32);
                    push_wireframe_box(
                        &mut lines,
                        np + Vec3::splat(0.04),
                        np + Vec3::splat(0.96),
                        [0.32, 0.98, 0.52],
                    );
                }
            }
        }

        // 3. Live 3D Path & Bridge Maker spline preview (cyan = road, amber = winding switchback, green = bridge arch!)
        if !self.path_draft.waypoints.is_empty() {
            for wp in &self.path_draft.waypoints {
                let base = [wp.x, wp.y, wp.z];
                let top = [wp.x, wp.y + 6.0, wp.z];
                lines.push((base, top, [1.0, 0.32, 0.42]));
            }
            let spine = compute_path_spine(&self.world, &self.path_draft);
            for pair in spine.windows(2) {
                let a = pair[0].pos + Vec3::new(0.0, 1.35, 0.0);
                let b = pair[1].pos + Vec3::new(0.0, 1.35, 0.0);
                let col = if pair[0].is_bridge || pair[1].is_bridge {
                    [0.25, 0.98, 0.55] // Bridge arch
                } else if pair[0].is_switchback || pair[1].is_switchback {
                    [1.0, 0.78, 0.22] // Automatic mountain switchback
                } else {
                    [0.22, 0.88, 1.0] // Standard terrain path
                };
                lines.push((a.to_array(), b.to_array(), col));
            }
        }

        lines
    }

    fn pick_scene_object(&self, origin: Vec3, dir: Vec3) -> Option<u64> {
        let mut best: Option<(f32, u64)> = None;
        for sobj in &self.world.scene_objects {
            if !sobj.visible {
                continue;
            }
            let (bmin, bmax) = sobj.world_bounds(&self.world.objects);
            if let Some((t, _)) = ray_aabb_intersect(origin, dir, bmin, bmax) {
                if best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, sobj.uid));
                }
            }
        }
        best.map(|(_, uid)| uid)
    }

    fn draw_new_world_dialog(&mut self, ctx: &egui::Context) {
        if !self.new_world_ui.open {
            return;
        }
        let mut is_open = self.new_world_ui.open;
        let mut create_now = false;
        egui::Window::new("New Minecraft World")
            .open(&mut is_open)
            .default_width(390.0)
            .resizable(false)
            .show(ctx, |ui| {
                egui::ComboBox::from_label("World Template")
                    .selected_text(self.new_world_ui.preset.label())
                    .show_ui(ui, |ui| {
                        for &p in TerrainPreset::all() {
                            ui.selectable_value(&mut self.new_world_ui.preset, p, p.label());
                        }
                    });

                ui.horizontal(|ui| {
                    ui.label("World Size:");
                    for &sz in &[128usize, 256, 512] {
                        ui.selectable_value(&mut self.new_world_ui.size, sz, format!("{sz}×{sz}"));
                    }
                });

                ui.checkbox(
                    &mut self.new_world_ui.auto_ocean,
                    "Automatically fill Ocean below water level (WorldPainter style)",
                );
                ui.add(
                    egui::Slider::new(&mut self.new_world_ui.sea_level, -32.0..=120.0)
                        .text("Water / Ocean Level Y"),
                );

                let biomes = builtin_biomes();
                egui::ComboBox::from_label("Starting Biome")
                    .selected_text(&biomes[self.new_world_ui.default_biome as usize].name)
                    .show_ui(ui, |ui| {
                        for b in biomes {
                            ui.selectable_value(&mut self.new_world_ui.default_biome, b.index, &b.name);
                        }
                    });

                if self.new_world_ui.preset != TerrainPreset::FlatGrassY64
                    && self.new_world_ui.preset != TerrainPreset::OceanCanvas
                {
                    ui.horizontal(|ui| {
                        ui.label("Seed:");
                        ui.add(egui::DragValue::new(&mut self.new_world_ui.seed));
                        if ui.button("Random").clicked() {
                            self.new_world_ui.seed = rand::random::<u32>() % 100_000;
                        }
                    });
                }

                ui.separator();
                if ui
                    .button(
                        RichText::new("Create World")
                            .strong()
                            .color(Color32::from_rgb(130, 235, 165)),
                    )
                    .clicked()
                {
                    create_now = true;
                }
            });

        self.new_world_ui.open = is_open;
        if create_now {
            self.world = TerrainWorld::new_configured(
                self.new_world_ui.size,
                self.new_world_ui.size,
                self.new_world_ui.preset,
                self.new_world_ui.seed,
                self.new_world_ui.sea_level,
                self.new_world_ui.auto_ocean,
                self.new_world_ui.default_biome,
            );
            self.camera.set_perspective_preset(self.world.width, self.world.depth);
            self.path_draft.waypoints.clear();
            self.brush.mode = EditorMode::ObjectMode;
            self.new_world_ui.open = false;
            self.status_toast = format!(
                "Created {} ({}×{}, Water Y={:.0}, Auto-Ocean: {})",
                self.new_world_ui.preset.label(),
                self.world.width,
                self.world.depth,
                self.world.sea_level,
                if self.world.auto_ocean { "ON" } else { "OFF" }
            );
        }
    }
}

impl eframe::App for TheForgeApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.1);
        self.last_frame = now;

        self.process_web_asset_events();

        // Keep repainting smoothly if weather particles are active or web assets are downloading
        let (_, _, _, active_precip) = self.current_atmosphere();
        if self.web_hub.busy_count > 0 || active_precip != BiomePrecipitation::None {
            ctx.request_repaint();
        }

        // Blender / Axiom-style keyboard shortcuts (when not typing in a text box)
        if !ctx.wants_keyboard_input() {
            let mut start_modal: Option<GizmoMode> = None;
            let mut dup_and_grab = false;
            let mut confirm_tr = false;
            let mut cancel_tr = false;
            let mut toggle_axis: Option<usize> = None;

            ctx.input(|i| {
                if i.modifiers.ctrl && i.key_pressed(egui::Key::Z) && self.world.undo() {
                    self.active_transform = None;
                    self.status_toast = "Undo".into();
                }
                if i.modifiers.ctrl && i.key_pressed(egui::Key::Y) && self.world.redo() {
                    self.active_transform = None;
                    self.status_toast = "Redo".into();
                }
                if i.key_pressed(egui::Key::OpenBracket) {
                    self.brush.radius = (self.brush.radius - 3.0).max(2.0);
                }
                if i.key_pressed(egui::Key::CloseBracket) {
                    self.brush.radius = (self.brush.radius + 3.0).min(120.0);
                }

                // Active modal transform shortcuts: X/Y/Z lock axis, Enter confirms, Esc cancels
                if self.active_transform.is_some() {
                    if i.key_pressed(egui::Key::X) {
                        toggle_axis = Some(0);
                    }
                    if i.key_pressed(egui::Key::Y) {
                        toggle_axis = Some(1);
                    }
                    if i.key_pressed(egui::Key::Z) {
                        toggle_axis = Some(2);
                    }
                    if i.key_pressed(egui::Key::Enter) {
                        confirm_tr = true;
                    }
                    if i.key_pressed(egui::Key::Escape) {
                        cancel_tr = true;
                    }
                } else if self.brush.mode == EditorMode::ObjectMode
                    && self.world.selected_scene_uid.is_some()
                {
                    if i.key_pressed(egui::Key::G) {
                        start_modal = Some(GizmoMode::Move);
                    } else if i.key_pressed(egui::Key::R) {
                        start_modal = Some(GizmoMode::Rotate);
                    } else if i.key_pressed(egui::Key::S) {
                        start_modal = Some(GizmoMode::Scale);
                    } else if i.modifiers.shift && i.key_pressed(egui::Key::D) {
                        dup_and_grab = true;
                    }
                }

                // Tab toggles Blender Object Mode <-> Voxel Edit Mode on the selected 3D model!
                if i.key_pressed(egui::Key::Tab) {
                    self.active_transform = None;
                    if self.brush.mode == EditorMode::EditMode {
                        self.brush.mode = EditorMode::ObjectMode;
                        self.status_toast = "Switched to Object & World Mode".into();
                    } else if self.world.selected_scene_uid.is_some() {
                        self.brush.mode = EditorMode::EditMode;
                        self.status_toast =
                            "Entered Voxel Edit Mode — click model faces to add/carve/paint blocks!".into();
                    } else {
                        self.status_toast =
                            "Select a placed 3D model first to enter Voxel Edit Mode (Tab).".into();
                    }
                }
                // Delete removes selected 3D model in Object Mode
                if i.key_pressed(egui::Key::Delete) && self.brush.mode == EditorMode::ObjectMode {
                    self.active_transform = None;
                    if let Some(uid) = self.world.selected_scene_uid {
                        self.world.push_undo_snapshot();
                        self.world.scene_objects.retain(|o| o.uid != uid);
                        self.world.selected_scene_uid = None;
                        self.world.objects_revision += 1;
                        self.status_toast = "Deleted selected 3D object".into();
                    }
                }
            });

            if let Some(ax) = toggle_axis {
                if let Some(ref mut tr) = self.active_transform {
                    tr.axis_lock = if tr.axis_lock == Some(ax) { None } else { Some(ax) };
                }
            }
            if confirm_tr {
                self.active_transform = None;
                self.status_toast = "Applied 3D transform".into();
            }
            if cancel_tr {
                self.cancel_active_transform();
            }
            if let Some(mode) = start_modal {
                let m = self.last_local_mouse;
                self.start_object_transform(mode, None, true, m);
                self.status_toast = format!(
                    "{} active — move mouse, press X/Y/Z to lock axis, LMB/Enter to confirm, Esc to cancel.",
                    mode.label()
                );
            }
            if dup_and_grab {
                if let Some(orig) = self.world.selected_scene_object().cloned() {
                    self.world.push_undo_snapshot();
                    let new_uid = self.world.next_scene_uid;
                    self.world.next_scene_uid += 1;
                    let mut copy = orig;
                    copy.uid = new_uid;
                    copy.name = format!("{} Copy", copy.name);
                    self.world.scene_objects.push(copy);
                    self.world.selected_scene_uid = Some(new_uid);
                    self.world.objects_revision += 1;
                    let m = self.last_local_mouse;
                    self.start_object_transform(GizmoMode::Move, None, true, m);
                    self.status_toast = "Duplicated object — move mouse to position, LMB/Enter to place.".into();
                }
            }
        }

        // 1. Clean Top Studio Header Bar
        egui::TopBottomPanel::top("top_toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("THE FORGE")
                        .strong()
                        .size(16.0)
                        .color(Color32::from_rgb(100, 225, 175)),
                );
                ui.separator();

                if ui.button("New World").clicked() {
                    self.new_world_ui.open = true;
                }
                if ui.button("Open").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("The Forge Project", &["forge"])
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
                if ui.button("Save").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("The Forge Project", &["forge"])
                        .set_file_name(format!("{}.forge", self.world.name))
                        .save_file()
                    {
                        match self.world.save_project(&path) {
                            Ok(()) => self.status_toast = format!("Saved {}", path.display()),
                            Err(e) => self.status_toast = format!("Save failed: {e}"),
                        }
                    }
                }

                ui.separator();

                // Blender-style Object Mode / Edit Mode selector right in the header!
                let is_obj = self.brush.mode == EditorMode::ObjectMode;
                if ui.selectable_label(is_obj, "Object Mode").clicked() {
                    self.brush.mode = EditorMode::ObjectMode;
                }
                let can_edit = self.world.selected_scene_uid.is_some();
                if ui
                    .add_enabled(
                        can_edit,
                        egui::SelectableLabel::new(
                            !is_obj,
                            RichText::new("Edit Mode (Tab)").color(if !is_obj {
                                Color32::from_rgb(255, 210, 95)
                            } else {
                                Color32::from_rgb(170, 195, 215)
                            }),
                        ),
                    )
                    .clicked()
                {
                    self.active_transform = None;
                    self.brush.mode = EditorMode::EditMode;
                }

                // Axiom / Blender 3D Gizmo Mode buttons when a 3D model is selected!
                if is_obj && can_edit {
                    ui.separator();
                    for gm in [GizmoMode::Move, GizmoMode::Rotate, GizmoMode::Scale] {
                        if ui.selectable_label(self.gizmo_mode == gm, gm.label()).clicked() {
                            self.gizmo_mode = gm;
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
                if ui.button("Textures").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Minecraft Client .jar or Resource Pack .zip", &["jar", "zip"])
                        .pick_file()
                    {
                        match self.atlas.load_from_zip_or_jar(&path) {
                            Ok(n) => {
                                self.status_toast =
                                    format!("Loaded {n} Minecraft textures from {}", path.display())
                            }
                            Err(e) => self.status_toast = format!("Texture load error: {e}"),
                        }
                    }
                }

                if ui
                    .selectable_label(
                        self.asset_hub_ui.open,
                        RichText::new("Asset Library")
                            .strong()
                            .color(Color32::from_rgb(120, 210, 255)),
                    )
                    .clicked()
                {
                    self.asset_hub_ui.open = !self.asset_hub_ui.open;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(
                            RichText::new("Export to Minecraft")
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
                        let bdef = biome_by_index(self.world.biomes[idx]);
                        ui.label(
                            RichText::new(format!(
                                "X: {}  Y: {:.0}  Z: {}  |  Slope: {:.0}°  |  Biome: {}  |  Auto-Ocean: {}",
                                ix,
                                hit.y,
                                iz,
                                slope,
                                bdef.name,
                                if self.world.auto_ocean { "ON" } else { "OFF" }
                            ))
                            .small()
                            .color(Color32::from_rgb(185, 215, 240)),
                        );
                    } else {
                        ui.label(RichText::new(self.brush.tool.hint()).small().weak());
                    }
                });
            });
        });

        // 3. Left Tool Shelf (Adapts seamlessly between Object/World Mode and Blender Edit Mode!)
        egui::SidePanel::left("tool_shelf")
            .default_width(248.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.brush.mode == EditorMode::EditMode {
                        draw_edit_mode_sidebar(ui, &mut self.brush, &mut self.world, &mut self.status_toast);
                        return;
                    }

                    ui.label(RichText::new("Tools").strong());
                    ui.add_space(4.0);
                    for &tool in ToolKind::all() {
                        let sel = self.brush.tool == tool;
                        if ui
                            .add_sized(
                                [ui.available_width(), 24.0],
                                egui::SelectableLabel::new(sel, tool.label()),
                            )
                            .clicked()
                        {
                            self.brush.tool = tool;
                        }
                    }

                    ui.separator();

                    // Context controls based on active tool
                    match self.brush.tool {
                        ToolKind::PathBridge => {
                            draw_path_maker_sidebar(
                                ui,
                                &mut self.path_draft,
                                &mut self.world,
                                &mut self.status_toast,
                            );
                        }
                        ToolKind::ModelPlace => {
                            draw_model_place_sidebar(
                                ui,
                                &mut self.brush,
                                &mut self.world,
                                &mut self.asset_hub_ui,
                                &mut self.inspector,
                                &mut self.status_toast,
                            );
                        }
                        _ => {
                            ui.label(RichText::new("Brush Settings").strong());
                            ui.add(egui::Slider::new(&mut self.brush.radius, 2.0..=120.0).text("Radius"));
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
                                    egui::Slider::new(&mut self.brush.terrace_step, 2.0..=24.0)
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
                                ui.label(RichText::new("Minecraft Block").strong());
                                draw_block_picker(ui, &mut self.brush.selected_block);
                            }

                            if self.brush.tool == ToolKind::BiomePaint {
                                ui.separator();
                                ui.label(RichText::new("Minecraft Biome Brush").strong());
                                ui.label(
                                    RichText::new("Changes grass, foliage, water tint, sky, fog & weather.")
                                        .small()
                                        .weak(),
                                );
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
                                        let tag = match bdef.precipitation {
                                            BiomePrecipitation::Snow => " [Snow]",
                                            BiomePrecipitation::CherryPetals => " [Petals]",
                                            BiomePrecipitation::None => " [Dry]",
                                            BiomePrecipitation::Rain => "",
                                        };
                                        if ui
                                            .selectable_label(
                                                self.brush.selected_biome == bdef.index,
                                                format!("{}{}", bdef.name, tag),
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
                                ui.label(RichText::new("Forest / Prop Scatter").strong());
                                ui.add(
                                    egui::Slider::new(&mut self.brush.scatter_spacing, 3.0..=32.0)
                                        .text("Spacing"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.brush.scatter_max_slope, 5.0..=85.0)
                                        .text("Max Slope °"),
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
                        }
                    }
                });
            });

        // 4. Right Blender-Style Scene Outliner + Inspector
        egui::SidePanel::right("studio_inspector")
            .default_width(295.0)
            .resizable(true)
            .show(ctx, |ui| {
                draw_inspector_panel(
                    ui,
                    &mut self.inspector,
                    &mut self.world,
                    &mut self.brush,
                    &mut self.camera,
                    &mut self.atlas,
                    &mut self.status_toast,
                );
            });

        // 5. Central Hardware-Accelerated OpenGL 3.3 Cubic Minecraft Viewport
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let response = ui.allocate_rect(rect, Sense::click_and_drag());
                let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);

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

                // Track local viewport mouse coords & compute cursor ray
                let local_mouse = response
                    .hover_pos()
                    .or_else(|| ctx.input(|i| i.pointer.interact_pos()))
                    .map(|p| [p.x - rect.left(), p.y - rect.top()]);
                if let Some(lm) = local_mouse {
                    self.last_local_mouse = lm;
                }

                let cursor_ray = response.hover_pos().map(|pos| {
                    let nx = (pos.x - rect.left()) / rect.width().max(1.0);
                    let ny = (pos.y - rect.top()) / rect.height().max(1.0);
                    self.camera.screen_to_ray(nx, ny, aspect)
                });

                self.hover_hit = cursor_ray.and_then(|(o, d)| self.world.raycast(o, d));

                // Hover detection for interactive 3D RGB Gizmo axes/rings in Object Mode
                self.hovered_gizmo_axis = if self.brush.mode == EditorMode::ObjectMode
                    && self.active_transform.is_none()
                    && self.world.selected_scene_uid.is_some()
                {
                    local_mouse.and_then(|lm| self.pick_gizmo_axis(lm, rect.width(), rect.height()))
                } else {
                    None
                };

                // Handle ongoing interactive gizmo drag OR G/R/S modal transform first!
                let mut transform_consumed_input = false;
                if let Some(active_tr) = self.active_transform.clone() {
                    transform_consumed_input = true;
                    if let Some(lm) = local_mouse {
                        self.apply_active_transform(lm, rect.width(), rect.height(), shift_down);
                        ctx.request_repaint();
                    }
                    if active_tr.modal {
                        if response.clicked_by(egui::PointerButton::Primary) {
                            self.active_transform = None;
                            self.status_toast = "Confirmed 3D transform".into();
                        } else if response.clicked_by(egui::PointerButton::Secondary) {
                            self.cancel_active_transform();
                        }
                    } else if !ctx.input(|i| i.pointer.primary_down()) {
                        self.active_transform = None;
                        self.status_toast = "Finished gizmo transform".into();
                    }
                } else if !alt_down
                    && self.brush.mode == EditorMode::ObjectMode
                    && response.drag_started_by(egui::PointerButton::Primary)
                {
                    if let (Some(axis_idx), Some(lm)) = (self.hovered_gizmo_axis, local_mouse) {
                        self.start_object_transform(self.gizmo_mode, Some(axis_idx), false, lm);
                        transform_consumed_input = true;
                    }
                }

                // Edit Mode voxel picking vs Object/World Mode interactions
                self.edit_hover = None;
                if transform_consumed_input {
                    // Already handled by interactive gizmo or G/R/S modal transform
                } else if self.brush.mode == EditorMode::EditMode {
                    if let (Some((orig, dir)), Some(sobj)) =
                        (cursor_ray, self.world.selected_scene_object())
                    {
                        self.edit_hover = sobj.raycast_voxels(&self.world.objects, orig, dir);
                    }

                    if !alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        if let Some((_, normal, lpos, hit_block)) = self.edit_hover.clone() {
                            if let Some(uid) = self.world.selected_scene_uid {
                                self.world.push_undo_snapshot();
                                let lib = self.world.objects.clone();
                                if let Some(sobj) =
                                    self.world.scene_objects.iter_mut().find(|o| o.uid == uid)
                                {
                                    let tool = if shift_down {
                                        EditVoxelTool::RemoveBlock
                                    } else {
                                        self.brush.edit_tool
                                    };
                                    match tool {
                                        EditVoxelTool::PlaceBlock => {
                                            let nx = lpos[0] + normal[0];
                                            let ny = lpos[1] + normal[1];
                                            let nz = lpos[2] + normal[2];
                                            sobj.edit_set_voxel(
                                                &lib,
                                                nx,
                                                ny,
                                                nz,
                                                self.brush.edit_block.clone(),
                                            );
                                            if self.brush.edit_symmetry_x && nx != 0 {
                                                sobj.edit_set_voxel(
                                                    &lib,
                                                    -nx,
                                                    ny,
                                                    nz,
                                                    self.brush.edit_block.clone(),
                                                );
                                            }
                                        }
                                        EditVoxelTool::RemoveBlock => {
                                            sobj.edit_remove_voxel(&lib, lpos[0], lpos[1], lpos[2]);
                                            if self.brush.edit_symmetry_x && lpos[0] != 0 {
                                                sobj.edit_remove_voxel(&lib, -lpos[0], lpos[1], lpos[2]);
                                            }
                                        }
                                        EditVoxelTool::PaintBlock => {
                                            sobj.edit_set_voxel(
                                                &lib,
                                                lpos[0],
                                                lpos[1],
                                                lpos[2],
                                                self.brush.edit_block.clone(),
                                            );
                                        }
                                        EditVoxelTool::BucketFill => {
                                            let n = sobj.edit_flood_replace(
                                                &lib,
                                                (lpos[0], lpos[1], lpos[2]),
                                                &self.brush.edit_block,
                                            );
                                            self.status_toast = format!(
                                                "Replaced {n} connected '{}' blocks",
                                                hit_block.trim_start_matches("minecraft:")
                                            );
                                        }
                                    }
                                    self.world.objects_revision += 1;
                                }
                            }
                        }
                    } else if alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        // Eyedropper in Edit Mode
                        if let Some((_, _, _, hit_block)) = self.edit_hover.clone() {
                            self.brush.edit_block = hit_block.clone();
                            self.status_toast = format!(
                                "Eyedropper picked '{}'",
                                hit_block.trim_start_matches("minecraft:")
                            );
                        }
                    }
                } else if self.brush.tool == ToolKind::PathBridge {
                    if !alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        if let Some(hit) = self.hover_hit {
                            self.path_draft.waypoints.push(hit);
                            self.status_toast = format!(
                                "Added path waypoint #{} at ({:.0}, {:.0}, {:.0}) — click 'Build Path' when ready.",
                                self.path_draft.waypoints.len(),
                                hit.x,
                                hit.y,
                                hit.z
                            );
                        }
                    }
                } else if self.brush.tool == ToolKind::ModelPlace {
                    if !alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        if let Some((orig, dir)) = cursor_ray {
                            if let Some(picked_uid) = self.pick_scene_object(orig, dir) {
                                self.world.selected_scene_uid = Some(picked_uid);
                                self.inspector.tab = InspectorTab::SceneObject;
                                self.status_toast = format!(
                                    "Selected Scene Object #{picked_uid} — drag 3D gizmo, press G/R/S (+ X/Y/Z), or Tab for Edit Mode."
                                );
                            } else if let Some(hit) = self.hover_hit {
                                let asset_id = self.brush.selected_object_id.clone();
                                if let Some(uid) = self.world.spawn_scene_object(&asset_id, hit) {
                                    self.inspector.tab = InspectorTab::SceneObject;
                                    self.status_toast = format!(
                                        "Placed Scene Object #{uid} — drag 3D gizmo, press G/R/S (+ X/Y/Z), or Tab to edit voxels."
                                    );
                                }
                            }
                        }
                    }
                } else {
                    // Continuous sculpting, biome painting, block painting, ocean carving, forest scattering
                    let sculpting_now = !alt_down
                        && (response.dragged_by(egui::PointerButton::Primary)
                            || (response.is_pointer_button_down_on()
                                && ctx.input(|i| i.pointer.primary_down())));

                    if sculpting_now {
                        if let Some(hit) = self.hover_hit {
                            if !self.stroke_active {
                                self.world.push_undo_snapshot();
                                if self.brush.tool == ToolKind::Flatten {
                                    self.brush.flatten_height = hit.y - 1.0;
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
                }

                // Sync GPU voxel chunks, 3D objects, and texture atlas
                if let Some(gl) = frame.gl() {
                    if let Ok(mut guard) = self.renderer.lock() {
                        if let Some(ref mut r) = *guard {
                            r.sync_world(gl, &mut self.world, &self.atlas);
                        }
                    }
                }

                let (sky_color, fog_color, fog_density, precipitation) = self.current_atmosphere();
                let show_brush_ring = self.brush.mode == EditorMode::ObjectMode
                    && self.active_transform.is_none()
                    && self.hovered_gizmo_axis.is_none()
                    && !matches!(self.brush.tool, ToolKind::PathBridge | ToolKind::ModelPlace);

                let brush_color = if shift_down {
                    [1.0, 0.35, 0.25]
                } else {
                    [0.25, 0.92, 0.98]
                };

                let params = RenderFrameParams {
                    view_proj: self.camera.view_proj(aspect),
                    camera_pos: self.camera.eye(),
                    sun_dir: self.sun_direction(),
                    sky_color,
                    fog_color,
                    fog_density,
                    precipitation,
                    show_water: self.inspector.show_water,
                    show_wireframe: self.inspector.show_wireframe,
                    show_chunk_grid: self.inspector.show_chunk_grid,
                    brush_hit: if show_brush_ring { self.hover_hit } else { None },
                    brush_radius: self.brush.radius,
                    brush_color,
                    time_sec: self.start_time.elapsed().as_secs_f32(),
                    overlay_lines: self.build_overlay_lines(),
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

                // Subtle top-left viewport HUD badge
                let hud_pos = rect.left_top() + egui::vec2(12.0, 10.0);
                let hud_text = if let Some(ref tr) = self.active_transform {
                    let axis_name = match tr.axis_lock {
                        Some(0) => "X Axis",
                        Some(1) => "Y Axis",
                        Some(2) => "Z Axis",
                        _ => "Free",
                    };
                    format!(
                        "{} [{}]  •  X/Y/Z: Lock Axis  •  Shift: Fine Precision  •  LMB/Enter: Confirm  •  Esc/RMB: Cancel",
                        tr.mode.label().to_uppercase(),
                        axis_name
                    )
                } else if self.brush.mode == EditorMode::EditMode {
                    format!(
                        "EDIT MODE  •  {}  •  LMB: Apply  •  Shift+LMB: Delete  •  Alt+LMB: Eyedropper  •  Tab: Exit",
                        self.brush.edit_tool.label()
                    )
                } else {
                    format!(
                        "{}  •  {}  •  G/R/S: Transform  •  Tab: Edit Selected Model  •  RMB: Orbit",
                        self.brush.tool.label(),
                        self.world.overlay.label()
                    )
                };
                ui.painter().text(
                    hud_pos,
                    egui::Align2::LEFT_TOP,
                    hud_text,
                    egui::FontId::proportional(12.5),
                    Color32::from_rgba_unmultiplied(245, 250, 255, 235),
                );
            });

        // 6. Floating Modals (Asset Library, New World, Export)
        draw_asset_hub_window(
            ctx,
            &mut self.asset_hub_ui,
            &mut self.web_hub,
            &mut self.world,
            &mut self.brush,
            &self.brushes,
            &mut self.status_toast,
        );
        self.draw_new_world_dialog(ctx);
        draw_export_dialog(ctx, &mut self.export_ui, &self.world, &mut self.status_toast);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            if let Ok(mut guard) = self.renderer.lock() {
                if let Some(mut r) = guard.take() {
                    r.destroy(gl);
                }
            }
        }
    }
}

fn draw_edit_mode_sidebar(
    ui: &mut egui::Ui,
    brush: &mut BrushSettings,
    world: &mut TerrainWorld,
    status_toast: &mut String,
) {
    ui.label(
        RichText::new("VOXEL EDIT MODE")
            .strong()
            .color(Color32::from_rgb(255, 210, 95)),
    );
    if let Some(sobj) = world.selected_scene_object() {
        ui.label(RichText::new(format!("Editing: {}", sobj.name)).small());
    }
    if ui.button("Exit to Object Mode (Tab)").clicked() {
        brush.mode = EditorMode::ObjectMode;
    }
    ui.separator();

    ui.label(RichText::new("Edit Tools").strong());
    for &et in EditVoxelTool::all() {
        let sel = brush.edit_tool == et;
        if ui
            .add_sized(
                [ui.available_width(), 24.0],
                egui::SelectableLabel::new(sel, et.label()),
            )
            .clicked()
        {
            brush.edit_tool = et;
        }
    }
    ui.checkbox(&mut brush.edit_symmetry_x, "Mirror X Symmetry");
    ui.label(
        RichText::new("Tip: Shift+Click deletes a voxel. Alt+Click picks a block.")
            .small()
            .weak(),
    );
    ui.separator();
    ui.label(RichText::new("Active Edit Block").strong());
    draw_block_picker(ui, &mut brush.edit_block);
    let _ = status_toast;
}

fn draw_path_maker_sidebar(
    ui: &mut egui::Ui,
    draft: &mut PathDraft,
    world: &mut TerrainWorld,
    status_toast: &mut String,
) {
    ui.label(
        RichText::new("Path & Bridge Maker")
            .strong()
            .color(Color32::from_rgb(130, 235, 165)),
    );
    ui.label(
        RichText::new(
            "Click across the 3D terrain to lay waypoints. Steep slopes auto-wind into switchbacks; water & ravines auto-build arched bridges.",
        )
        .small()
        .weak(),
    );
    ui.add_space(4.0);

    let palettes = builtin_path_palettes();
    egui::ComboBox::from_label("Path Style")
        .selected_text(palettes[draft.palette_idx].name)
        .show_ui(ui, |ui| {
            for (i, p) in palettes.iter().enumerate() {
                ui.selectable_value(&mut draft.palette_idx, i, p.name);
            }
        });
    ui.label(RichText::new(palettes[draft.palette_idx].description).small().weak());

    egui::ComboBox::from_label("Bridge Style")
        .selected_text(draft.bridge_style.label())
        .show_ui(ui, |ui| {
            for &bs in BridgeStyle::all() {
                ui.selectable_value(&mut draft.bridge_style, bs, bs.label());
            }
        });

    ui.add(egui::Slider::new(&mut draft.width, 2..=9).text("Width (blocks)"));
    ui.checkbox(&mut draft.auto_switchbacks, "Auto-Wind Steep Slopes");
    if draft.auto_switchbacks {
        ui.add(egui::Slider::new(&mut draft.max_grade, 0.22..=0.75).text("Max Slope Grade"));
    }
    ui.checkbox(&mut draft.auto_bridges, "Auto-Generate Bridges");
    if draft.auto_bridges {
        ui.add(egui::Slider::new(&mut draft.bridge_arch_height, 1.0..=10.0).text("Bridge Arch"));
    }
    ui.checkbox(&mut draft.add_railings, "Parapets & Railings");
    ui.checkbox(&mut draft.add_lanterns, "Roadside Lanterns");

    ui.separator();
    ui.label(format!("Waypoints placed: {}", draft.waypoints.len()));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(draft.waypoints.len() >= 2, egui::Button::new(RichText::new("Build Path").strong().color(Color32::from_rgb(130, 240, 155))))
            .clicked()
        {
            let count = bake_path_to_world(world, draft);
            draft.waypoints.clear();
            *status_toast = format!("Built winding path & bridges ({count} blocks placed)");
        }
        if ui
            .add_enabled(!draft.waypoints.is_empty(), egui::Button::new("Undo Pt"))
            .clicked()
        {
            draft.waypoints.pop();
        }
        if ui
            .add_enabled(!draft.waypoints.is_empty(), egui::Button::new("Clear"))
            .clicked()
        {
            draft.waypoints.clear();
        }
    });
}

fn draw_model_place_sidebar(
    ui: &mut egui::Ui,
    brush: &mut BrushSettings,
    world: &mut TerrainWorld,
    asset_hub_ui: &mut AssetHubUiState,
    inspector: &mut InspectorState,
    status_toast: &mut String,
) {
    ui.label(
        RichText::new("3D Model & Schematic Placement")
            .strong()
            .color(Color32::from_rgb(245, 198, 120)),
    );
    ui.label(
        RichText::new("Click any placed model in 3D to select it, or click terrain to place the active model below.")
            .small()
            .weak(),
    );

    if ui
        .button(
            RichText::new("Import 3D Model (.obj / .glb / .stl)...")
                .color(Color32::from_rgb(130, 235, 165)),
        )
        .clicked()
    {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("3D Models", &["obj", "glb", "gltf", "stl"])
            .pick_file()
        {
            match import_3d_model_file(&path, asset_hub_ui.voxelizer_opts) {
                Ok(obj) => {
                    let name = obj.name.clone();
                    let vox = obj.voxels.len();
                    let id = world.register_object(obj);
                    let cx = world.width as f32 * 0.5;
                    let cz = world.depth as f32 * 0.5;
                    let cy = world.sample_height_bilinear(cx, cz) + 1.0;
                    world.spawn_scene_object(&id, Vec3::new(cx, cy, cz));
                    brush.selected_object_id = id;
                    inspector.tab = InspectorTab::SceneObject;
                    *status_toast = format!("Voxelized '{name}' ({vox} blocks) & placed in scene!");
                }
                Err(e) => *status_toast = format!("Model import failed: {e}"),
            }
        }
    }

    ui.separator();
    ui.label(RichText::new("Active Model / Schematic to Place").strong());
    for id in &world.object_order {
        if let Some(obj) = world.objects.get(id) {
            if ui
                .selectable_label(brush.selected_object_id == obj.id, &obj.name)
                .clicked()
            {
                brush.selected_object_id = obj.id.clone();
            }
        }
    }
}

fn draw_block_picker(ui: &mut egui::Ui, selected_block: &mut String) {
    for bdef in builtin_blocks() {
        if bdef.id == "minecraft:air" {
            continue;
        }
        ui.horizontal(|ui| {
            let c = block_color(&bdef.id);
            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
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
                .selectable_label(*selected_block == bdef.id, &bdef.display_name)
                .clicked()
            {
                *selected_block = bdef.id.clone();
            }
        });
    }
}

/// Euclidean distance in pixels from point `p` to 2D line segment `a..b`.
fn point_to_seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq > 1e-4 {
        ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = a[0] + abx * t;
    let cy = a[1] + aby * t;
    ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt()
}
