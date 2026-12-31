use crate::assets::brushes::{builtin_brushes, BrushAlpha};
use crate::assets::model_importer::import_3d_model_file;
use crate::assets::web_hub::{HeightmapTarget, WebAssetEvent, WebAssetHub};
use crate::tools::{
    apply_brush_dab, BrushFalloff, BrushSettings, EditVoxelTool, EditorMode, ToolKind,
};
use crate::ui::asset_hub_panel::{draw_asset_hub_window, AssetHubUiState};
use crate::ui::export_dialog::{draw_export_dialog, ExportDialogState};
use crate::ui::inspector::{
    draw_inspector_panel, world_size_pow2_slider, InspectorState, InspectorTab,
};
use crate::viewport::camera::OrbitCamera;
use crate::viewport::renderer::{
    push_transform_gizmo, push_wireframe_box, GizmoMode, RenderFrameParams, TerrainGlRenderer,
};
use crate::viewport::textures::MinecraftTextureAtlas;
use crate::world::biomes::{biome_by_index, builtin_biomes, BiomePrecipitation};
use crate::world::blocks::{block_color, builtin_blocks};
use crate::world::generators::TerrainPreset;
use crate::world::landforms::{
    compute_auto_pad_y, preview_site_pad_voxels, PadShape, SitePadParams,
};
use crate::world::layers::{preview_river_voxels, LayerKind, RiverLayerParams};
use crate::world::massing::{
    compute_massing_snap_y, convert_massing_to_voxel_object, preview_massing_voxels,
    BuildingStyle, FacingDir, MassingBrushDraft, MassingRole, MassingVolume,
};
use crate::world::objects::ray_aabb_intersect;
use crate::world::paths::{
    builtin_path_palettes, compute_path_spine, evaluate_path, BridgeStyle, PathDraft,
};
use crate::world::splines::SplineCurve;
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
    river_draft: RiverLayerParams,
    site_pad_draft: SitePadParams,
    massing_draft: MassingBrushDraft,
    hovered_spline_pt: Option<usize>,
    dragging_spline_pt: Option<usize>,
    hovered_spline_seg: Option<(usize, Vec3)>,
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
            river_draft: RiverLayerParams::default(),
            site_pad_draft: SitePadParams::default(),
            massing_draft: MassingBrushDraft::default(),
            hovered_spline_pt: None,
            dragging_spline_pt: None,
            hovered_spline_seg: None,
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

    fn active_spline(&self) -> Option<&SplineCurve> {
        match self.brush.tool {
            ToolKind::PathBridge => Some(&self.path_draft.spline),
            ToolKind::RiverSpline => Some(&self.river_draft.spline),
            _ => None,
        }
    }

    fn active_spline_mut(&mut self) -> Option<&mut SplineCurve> {
        match self.brush.tool {
            ToolKind::PathBridge => Some(&mut self.path_draft.spline),
            ToolKind::RiverSpline => Some(&mut self.river_draft.spline),
            _ => None,
        }
    }

    fn commit_active_spline(&mut self) {
        match self.brush.tool {
            ToolKind::PathBridge => {
                if self.path_draft.spline.len() >= 2 {
                    let palettes = builtin_path_palettes();
                    let style = palettes
                        .get(self.path_draft.palette_idx)
                        .map(|p| p.name)
                        .unwrap_or("Path");
                    let layer_num = self.world.layers.len() + 1;
                    let seed = self.path_draft.prop_seed;
                    let draft_clone = self.path_draft.clone();
                    self.world.add_layer(
                        format!("Path #{layer_num} ({style})"),
                        LayerKind::SplinePath(draft_clone),
                        seed,
                    );
                    self.path_draft.spline.clear();
                    self.hovered_spline_pt = None;
                    self.dragging_spline_pt = None;
                    self.hovered_spline_seg = None;
                    self.inspector.tab = InspectorTab::Layers;
                    self.status_toast =
                        "Added non-destructive Path & Bridge layer (editable anytime in Layers tab)."
                            .into();
                }
            }
            ToolKind::RiverSpline => {
                if self.river_draft.spline.len() >= 2 {
                    let layer_num = self.world.layers.len() + 1;
                    let seed = rand::random::<u64>() % 100_000 + 1;
                    let river_clone = self.river_draft.clone();
                    self.world.add_layer(
                        format!("River #{layer_num}"),
                        LayerKind::SplineRiver(river_clone),
                        seed,
                    );
                    self.river_draft.spline.clear();
                    self.hovered_spline_pt = None;
                    self.dragging_spline_pt = None;
                    self.hovered_spline_seg = None;
                    self.inspector.tab = InspectorTab::Layers;
                    self.status_toast =
                        "Added non-destructive Spline River layer (adjust Width/Depth live in Layers tab)."
                            .into();
                }
            }
            _ => {}
        }
    }

    fn clear_active_spline(&mut self) {
        if let Some(sp) = self.active_spline_mut() {
            sp.clear();
            self.hovered_spline_pt = None;
            self.dragging_spline_pt = None;
            self.hovered_spline_seg = None;
            self.status_toast = "Cleared spline draft".into();
        }
    }

    fn commit_massing_draft(&mut self) {
        if self.massing_draft.params.volumes.is_empty() {
            return;
        }
        let n = self.world.layers.len() + 1;
        let seed = rand::random::<u64>() % 100_000 + 1;
        let style_lbl = self.massing_draft.params.style.label();
        let params = self.massing_draft.params.clone();
        self.world.add_layer(
            format!("Building #{n} ({style_lbl})"),
            LayerKind::ArchitecturalMassing(params),
            seed,
        );
        self.massing_draft.params.volumes.clear();
        self.inspector.tab = InspectorTab::Layers;
        self.status_toast =
            "Applied Architectural Massing layer (change style or convert to 3D Object in Layers tab)."
                .into();
    }

    fn convert_massing_draft_to_object(&mut self) {
        if self.massing_draft.params.volumes.is_empty() {
            return;
        }
        let seed = rand::random::<u64>() % 100_000 + 1;
        let n = self.world.scene_objects.len() + 1;
        let id = format!("massing_obj_{n}_{seed}");
        let name = format!("{} #{n}", self.massing_draft.params.style.label());
        if let Some((obj, anchor)) = convert_massing_to_voxel_object(
            &self.world,
            &self.massing_draft.params,
            id,
            name.clone(),
            seed,
        ) {
            let reg_id = self.world.register_object(obj);
            self.world.spawn_scene_object(&reg_id, Vec3::from_array(anchor));
            self.massing_draft.params.volumes.clear();
            self.brush.tool = ToolKind::ModelPlace;
            self.inspector.tab = InspectorTab::SceneObject;
            self.status_toast = format!(
                "Converted '{name}' into an Editable 3D Object — press G/R/S to transform or Tab to edit blocks!"
            );
        }
    }

    fn build_ghost_voxels(&self) -> Vec<([i32; 3], [f32; 3])> {
        if self.brush.mode != EditorMode::ObjectMode {
            return Vec::new();
        }
        match self.brush.tool {
            ToolKind::PathBridge if self.path_draft.spline.len() >= 2 => {
                evaluate_path(&self.world, &self.path_draft).ghost_preview
            }
            ToolKind::RiverSpline if self.river_draft.spline.len() >= 2 => {
                preview_river_voxels(&self.world, &self.river_draft)
            }
            ToolKind::SitePad => {
                if let Some(hit) = self.hover_hit {
                    let mut preview = self.site_pad_draft.clone();
                    preview.center_x = hit.x;
                    preview.center_z = hit.z;
                    preview_site_pad_voxels(&self.world, &preview)
                } else {
                    Vec::new()
                }
            }
            ToolKind::MassingBrush => {
                let hover_xz = self
                    .hover_hit
                    .map(|h| (h.x.round() as i32, h.z.round() as i32));
                preview_massing_voxels(&self.world, &self.massing_draft, hover_xz)
            }
            _ => Vec::new(),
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
        if !self.path_draft.spline.is_empty() {
            let active_hi = if self.brush.tool == ToolKind::PathBridge {
                self.dragging_spline_pt.or(self.hovered_spline_pt)
            } else {
                None
            };
            push_spline_control_pins(
                &mut lines,
                &self.path_draft.spline,
                active_hi,
                [1.0, 0.34, 0.42],
            );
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

        // 4. Live 3D Spline-Carved River preview (aqua centerline + draggable pins!)
        if !self.river_draft.spline.is_empty() {
            let active_hi = if self.brush.tool == ToolKind::RiverSpline {
                self.dragging_spline_pt.or(self.hovered_spline_pt)
            } else {
                None
            };
            push_spline_control_pins(
                &mut lines,
                &self.river_draft.spline,
                active_hi,
                [0.25, 0.78, 1.0],
            );
            let samples = self.river_draft.spline.sample_uniform(1.25);
            for pair in samples.windows(2) {
                let ya = self
                    .world
                    .sample_height_bilinear(pair[0].pos.x, pair[0].pos.z)
                    .max(self.world.sea_level)
                    + 1.35;
                let yb = self
                    .world
                    .sample_height_bilinear(pair[1].pos.x, pair[1].pos.z)
                    .max(self.world.sea_level)
                    + 1.35;
                lines.push((
                    [pair[0].pos.x, ya, pair[0].pos.z],
                    [pair[1].pos.x, yb, pair[1].pos.z],
                    [0.22, 0.84, 1.0],
                ));
            }
        }

        // 5. Hovered segment bend handle (drag to insert & pull curve!)
        if self.dragging_spline_pt.is_none()
            && self.hovered_spline_pt.is_none()
            && matches!(self.brush.tool, ToolKind::PathBridge | ToolKind::RiverSpline)
        {
            if let Some((_, wp)) = self.hovered_spline_seg {
                let c = Vec3::new(
                    wp.x,
                    self.world.sample_height_bilinear(wp.x, wp.z).max(self.world.sea_level) + 1.5,
                    wp.z,
                );
                push_wireframe_box(&mut lines, c - Vec3::splat(0.7), c + Vec3::splat(0.7), [1.0, 0.94, 0.24]);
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
            .default_width(430.0)
            .resizable(false)
            .show(ctx, |ui| {
                let prev_preset = self.new_world_ui.preset;
                egui::ComboBox::from_label("World Template")
                    .selected_text(self.new_world_ui.preset.label())
                    .show_ui(ui, |ui| {
                        for &p in TerrainPreset::all() {
                            ui.selectable_value(&mut self.new_world_ui.preset, p, p.label());
                        }
                    });
                if self.new_world_ui.preset != prev_preset {
                    self.new_world_ui.default_biome = self.new_world_ui.preset.recommended_biome();
                }

                world_size_pow2_slider(ui, &mut self.new_world_ui.size);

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
            self.world = TerrainWorld::new_sized(
                self.new_world_ui.size,
                self.new_world_ui.preset,
                self.new_world_ui.seed,
                self.new_world_ui.sea_level,
                self.new_world_ui.auto_ocean,
                self.new_world_ui.default_biome,
            );
            self.inspector.gen_size = self.world.world_block_width();
            self.camera.set_perspective_preset(self.world.width, self.world.depth);
            self.path_draft.spline.clear();
            self.river_draft.spline.clear();
            self.massing_draft.params.volumes.clear();
            self.hovered_spline_pt = None;
            self.dragging_spline_pt = None;
            self.hovered_spline_seg = None;
            self.brush.mode = EditorMode::ObjectMode;
            self.new_world_ui.open = false;
            self.status_toast = format!(
                "Created {} ({}×{} blocks, Water Y={:.0}, Auto-Ocean: {})",
                self.new_world_ui.preset.label(),
                self.world.world_block_width(),
                self.world.world_block_depth(),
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

        // Native Drag-and-Drop import for .schem, .bp, .bo2, .obj, .glb, .stl, .png, .zip files!
        let dropped: Vec<egui::DroppedFile> = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let mut imported_names = Vec::new();
            for file in dropped {
                if let Some(path) = file.path {
                    let ext = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if matches!(ext.as_str(), "obj" | "glb" | "gltf" | "stl") {
                        match import_3d_model_file(&path, self.asset_hub_ui.voxelizer_opts) {
                            Ok(obj) => {
                                let name = obj.name.clone();
                                let id = self.world.register_object(obj);
                                let cx = self.world.width as f32 * 0.5;
                                let cz = self.world.depth as f32 * 0.5;
                                let cy = self.world.sample_height_bilinear(cx, cz) + 1.0;
                                self.world.spawn_scene_object(&id, Vec3::new(cx, cy, cz));
                                self.brush.selected_object_id = id;
                                self.brush.tool = ToolKind::ModelPlace;
                                self.inspector.tab = InspectorTab::SceneObject;
                                imported_names.push(name);
                            }
                            Err(e) => self.status_toast = format!("Drop import failed: {e}"),
                        }
                    } else {
                        self.web_hub
                            .import_local_file(&path, HeightmapTarget::EquipAsBrush);
                        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                            imported_names.push(fname.to_string());
                        }
                    }
                }
            }
            if !imported_names.is_empty() {
                self.status_toast = format!(
                    "Imported dropped asset(s): {}",
                    imported_names.join(", ")
                );
            }
        }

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
            let mut commit_spline = false;
            let mut clear_spline = false;
            let mut pop_spline_pt = false;
            let mut commit_massing = false;
            let mut clear_massing = false;
            let mut pop_massing = false;
            let mut rotate_massing = false;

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
                    if self.brush.tool == ToolKind::SitePad {
                        self.site_pad_draft.radius = (self.site_pad_draft.radius - 2.0).max(4.0);
                    } else {
                        self.brush.radius = (self.brush.radius - 3.0).max(2.0);
                    }
                }
                if i.key_pressed(egui::Key::CloseBracket) {
                    if self.brush.tool == ToolKind::SitePad {
                        self.site_pad_draft.radius = (self.site_pad_draft.radius + 2.0).min(64.0);
                    } else {
                        self.brush.radius = (self.brush.radius + 3.0).min(120.0);
                    }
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
                    && matches!(self.brush.tool, ToolKind::PathBridge | ToolKind::RiverSpline)
                {
                    if i.key_pressed(egui::Key::Enter) {
                        commit_spline = true;
                    } else if i.key_pressed(egui::Key::Escape) {
                        clear_spline = true;
                    } else if i.key_pressed(egui::Key::Backspace) {
                        pop_spline_pt = true;
                    }
                } else if self.brush.mode == EditorMode::ObjectMode
                    && self.brush.tool == ToolKind::MassingBrush
                {
                    if i.key_pressed(egui::Key::Enter) {
                        commit_massing = true;
                    } else if i.key_pressed(egui::Key::Escape) {
                        clear_massing = true;
                    } else if i.key_pressed(egui::Key::Backspace) {
                        pop_massing = true;
                    } else if i.key_pressed(egui::Key::R) {
                        rotate_massing = true;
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
            if commit_spline {
                self.commit_active_spline();
            }
            if clear_spline {
                self.clear_active_spline();
            }
            if pop_spline_pt {
                if let Some(sp) = self.active_spline_mut() {
                    sp.points.pop();
                    self.hovered_spline_pt = None;
                    self.dragging_spline_pt = None;
                }
            }
            if commit_massing {
                self.commit_massing_draft();
            }
            if clear_massing {
                self.massing_draft.params.volumes.clear();
                self.status_toast = "Cleared architectural massing draft".into();
            }
            if pop_massing {
                self.massing_draft.params.volumes.pop();
                self.status_toast = "Removed last massing volume".into();
            }
            if rotate_massing {
                self.massing_draft.facing = self.massing_draft.facing.rotate_cw();
                self.massing_draft.brush_size.swap(0, 2);
                self.status_toast = format!(
                    "Massing facing rotated to {}",
                    self.massing_draft.facing.label()
                );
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
                                let block_span = loaded.world_block_width();
                                self.inspector.gen_size = block_span;
                                self.new_world_ui.size = block_span;
                                self.world = loaded;
                                self.status_toast = format!(
                                    "Opened {} ({}×{} blocks)",
                                    path.display(),
                                    self.world.world_block_width(),
                                    self.world.world_block_depth()
                                );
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

        // 2. Clean Contextual Control Hint Bar + Live Telemetry
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let context_hint: &str = if self.active_transform.is_some() {
                    "Move mouse: transform | X/Y/Z: lock axis | Shift: fine | Click/Enter: confirm | Esc: cancel"
                } else if self.brush.mode == EditorMode::EditMode {
                    "Click face: apply voxel tool | Shift+Click: delete | Alt+Click: eyedropper | Tab: exit Edit Mode"
                } else {
                    self.brush.tool.hint()
                };
                ui.label(
                    RichText::new(context_hint)
                        .small()
                        .strong()
                        .color(Color32::from_rgb(228, 242, 255)),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let scale = self.world.world_scale.max(1);
                    if let Some(hit) = self.hover_hit {
                        let ix = (hit.x.round() as usize).min(self.world.width - 1);
                        let iz = (hit.z.round() as usize).min(self.world.depth - 1);
                        let idx = self.world.idx(ix, iz);
                        let slope = self.world.slopes_deg[idx];
                        let bdef = biome_by_index(self.world.biomes[idx]);
                        let size_tag = if scale > 1 {
                            format!(
                                " | {}×{} ({}×)",
                                self.world.world_block_width(),
                                self.world.world_block_depth(),
                                scale
                            )
                        } else {
                            String::new()
                        };
                        ui.label(
                            RichText::new(format!(
                                "X:{} Y:{:.0} Z:{} | {:.0}° | {} | Layers:{}{}",
                                ix * scale,
                                hit.y,
                                iz * scale,
                                slope,
                                bdef.name,
                                self.world.layers.len(),
                                size_tag
                            ))
                            .small()
                            .color(Color32::from_rgb(165, 205, 235)),
                        );
                    }
                    if !self.status_toast.is_empty() {
                        ui.separator();
                        ui.label(RichText::new(&self.status_toast).small().weak());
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
                            self.hovered_spline_pt = None;
                            self.dragging_spline_pt = None;
                            self.hovered_spline_seg = None;
                        }
                    }

                    ui.separator();

                    // Context controls based on active tool
                    match self.brush.tool {
                        ToolKind::SitePad => {
                            draw_site_pad_sidebar(ui, &mut self.site_pad_draft, &self.world, self.hover_hit);
                        }
                        ToolKind::RiverSpline => {
                            let mut commit = false;
                            draw_river_spline_sidebar(
                                ui,
                                &mut self.river_draft,
                                &mut commit,
                            );
                            if commit {
                                self.commit_active_spline();
                            }
                        }
                        ToolKind::PathBridge => {
                            let mut commit = false;
                            draw_path_maker_sidebar(
                                ui,
                                &mut self.path_draft,
                                &mut commit,
                            );
                            if commit {
                                self.commit_active_spline();
                            }
                        }
                        ToolKind::MassingBrush => {
                            let mut commit_layer = false;
                            let mut convert_obj = false;
                            draw_massing_brush_sidebar(
                                ui,
                                &mut self.massing_draft,
                                &mut commit_layer,
                                &mut convert_obj,
                            );
                            if commit_layer {
                                self.commit_massing_draft();
                            } else if convert_obj {
                                self.convert_massing_draft_to_object();
                            }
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

                // Hover detection for interactive spline points & segments (RiverSpline / PathBridge)
                let spline_tool_active = self.brush.mode == EditorMode::ObjectMode
                    && self.active_transform.is_none()
                    && matches!(self.brush.tool, ToolKind::PathBridge | ToolKind::RiverSpline);

                if spline_tool_active && self.dragging_spline_pt.is_none() {
                    if let Some(lm) = local_mouse {
                        let (pt_hit, seg_hit) = if let Some(sp) = self.active_spline() {
                            let pt = sp.pick_control_point(
                                &self.camera,
                                lm,
                                rect.width(),
                                rect.height(),
                                18.0,
                            );
                            let seg = if pt.is_none() {
                                sp.pick_segment(&self.camera, lm, rect.width(), rect.height(), 14.0)
                            } else {
                                None
                            };
                            (pt, seg)
                        } else {
                            (None, None)
                        };
                        self.hovered_spline_pt = pt_hit;
                        self.hovered_spline_seg = seg_hit;
                    } else {
                        self.hovered_spline_pt = None;
                        self.hovered_spline_seg = None;
                    }
                } else if !spline_tool_active {
                    self.hovered_spline_pt = None;
                    self.hovered_spline_seg = None;
                    self.dragging_spline_pt = None;
                }

                // Scroll wheel: adjust spline point tension when hovering a control point, else zoom camera
                if response.hovered() {
                    let scroll = ctx.input(|i| i.raw_scroll_delta.y);
                    if scroll.abs() > 0.01 {
                        if spline_tool_active && !alt_down {
                            if let Some(pt_idx) = self.hovered_spline_pt {
                                let delta_t = if scroll > 0.0 { 0.12 } else { -0.12 };
                                let mut new_t = None;
                                if let Some(sp) = self.active_spline_mut() {
                                    if let Some(pt) = sp.points.get_mut(pt_idx) {
                                        pt.tension = (pt.tension + delta_t).clamp(-0.9, 0.9);
                                        new_t = Some(pt.tension);
                                    }
                                }
                                if let Some(tval) = new_t {
                                    self.status_toast = format!(
                                        "Point #{} bend sharpness (tension): {:.2}",
                                        pt_idx + 1,
                                        tval
                                    );
                                }
                            } else {
                                self.camera.zoom(scroll);
                            }
                        } else {
                            self.camera.zoom(scroll);
                        }
                    }
                }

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
                } else if matches!(self.brush.tool, ToolKind::PathBridge | ToolKind::RiverSpline) {
                    let primary_down = ctx.input(|i| i.pointer.primary_down());
                    if let Some(drag_idx) = self.dragging_spline_pt {
                        if primary_down {
                            if let Some(hit) = self.hover_hit {
                                if let Some(sp) = self.active_spline_mut() {
                                    if let Some(pt) = sp.points.get_mut(drag_idx) {
                                        pt.pos = hit.to_array();
                                    }
                                }
                                ctx.request_repaint();
                            }
                        } else {
                            self.dragging_spline_pt = None;
                            self.status_toast = format!("Moved control point #{}", drag_idx + 1);
                        }
                    } else if !alt_down && response.drag_started_by(egui::PointerButton::Primary) {
                        if let Some(pt_idx) = self.hovered_spline_pt {
                            self.dragging_spline_pt = Some(pt_idx);
                        } else if let Some((seg_idx, wp)) = self.hovered_spline_seg {
                            let target_pos = self.hover_hit.unwrap_or(wp);
                            let inserted = self
                                .active_spline_mut()
                                .map(|sp| sp.insert_after(seg_idx, target_pos));
                            if let Some(new_idx) = inserted {
                                self.dragging_spline_pt = Some(new_idx);
                                self.hovered_spline_pt = Some(new_idx);
                                self.hovered_spline_seg = None;
                                self.status_toast =
                                    "Dragging curved segment — release to place bend point".into();
                            }
                        }
                    } else if !alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        if self.hovered_spline_pt.is_none() {
                            if let Some(hit) = self.hover_hit {
                                let count = if let Some(sp) = self.active_spline_mut() {
                                    sp.push(hit);
                                    sp.len()
                                } else {
                                    0
                                };
                                let kind_lbl = if self.brush.tool == ToolKind::RiverSpline {
                                    "river"
                                } else {
                                    "path"
                                };
                                self.status_toast = format!(
                                    "Placed {kind_lbl} point #{count} at ({:.0}, {:.0}, {:.0}) — press Enter to apply layer",
                                    hit.x, hit.y, hit.z
                                );
                            }
                        }
                    }
                } else if self.brush.tool == ToolKind::SitePad {
                    if !alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        if let Some(hit) = self.hover_hit {
                            let mut pad = self.site_pad_draft.clone();
                            pad.center_x = hit.x;
                            pad.center_z = hit.z;
                            let resolved_y = if pad.auto_y {
                                compute_auto_pad_y(&self.world, &pad)
                            } else {
                                pad.target_y
                            };
                            pad.target_y = resolved_y;
                            let n = self.world.layers.len() + 1;
                            self.world.add_layer(
                                format!("Site Pad #{n} (Y={:.0})", resolved_y),
                                LayerKind::SitePad(pad),
                                n as u64,
                            );
                            self.inspector.tab = InspectorTab::Layers;
                            self.status_toast = format!(
                                "Placed feathered build pad at ({:.0}, Y={:.0}, {:.0}) — editable anytime in Layers tab.",
                                hit.x, resolved_y, hit.z
                            );
                        }
                    }
                } else if self.brush.tool == ToolKind::MassingBrush {
                    if !alt_down && response.clicked_by(egui::PointerButton::Primary) {
                        if let Some(hit) = self.hover_hit {
                            let hx = hit.x.round() as i32;
                            let hz = hit.z.round() as i32;
                            let base_y = compute_massing_snap_y(&self.world, &self.massing_draft, hx, hz);
                            let vol = MassingVolume::from_center_bottom(
                                self.massing_draft.active_role,
                                hx,
                                base_y,
                                hz,
                                self.massing_draft.brush_size,
                                self.massing_draft.facing,
                            );
                            let role_lbl = vol.role.label();
                            self.massing_draft.params.volumes.push(vol);
                            self.status_toast = format!(
                                "Added {role_lbl} volume #{} at ({hx}, Y={base_y}, {hz}) — click again to stack or press Enter to build!",
                                self.massing_draft.params.volumes.len()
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
                    } else if self.stroke_active {
                        self.stroke_active = false;
                        // Re-conform non-destructive layers (rivers, paths, polish) over newly sculpted terrain!
                        if !self.world.layers.is_empty() {
                            self.world.recompose_layers();
                        }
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
                    && !matches!(
                        self.brush.tool,
                        ToolKind::PathBridge
                            | ToolKind::RiverSpline
                            | ToolKind::SitePad
                            | ToolKind::MassingBrush
                            | ToolKind::ModelPlace
                    );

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
                    ghost_voxels: self.build_ghost_voxels(),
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
                        "{}  •  {}  •  RMB: Orbit  •  MMB/Shift+RMB: Pan",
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

        // 7. Drag-and-drop file hover indicator banner
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("file_drop_overlay"),
            ));
            painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(12, 22, 34, 175));
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Drop .schem / .bp / .bo2 / .obj / .glb / .stl / .png files to import into The Forge",
                egui::FontId::proportional(22.0),
                Color32::from_rgb(140, 240, 190),
            );
        }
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

fn draw_site_pad_sidebar(
    ui: &mut egui::Ui,
    draft: &mut SitePadParams,
    world: &TerrainWorld,
    hover_hit: Option<Vec3>,
) {
    ui.label(
        RichText::new("Parametric Site Flattening Pad")
            .strong()
            .color(Color32::from_rgb(100, 240, 200)),
    );
    ui.label(
        RichText::new(
            "Hover the 3D terrain for a live ghost preview, then click to stamp a feathered build pad as a non-destructive layer.",
        )
        .small()
        .weak(),
    );
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        for &sh in PadShape::all() {
            ui.selectable_value(&mut draft.shape, sh, sh.label());
        }
    });
    ui.add(egui::Slider::new(&mut draft.radius, 4.0..=64.0).text("Pad Radius"));
    ui.add(egui::Slider::new(&mut draft.feather, 2.0..=36.0).text("Edge Feather"));
    ui.checkbox(&mut draft.auto_y, "Auto-Y (Snap to Local Ground)");

    if draft.auto_y {
        if let Some(hit) = hover_hit {
            let mut probe = draft.clone();
            probe.center_x = hit.x;
            probe.center_z = hit.z;
            let sy = compute_auto_pad_y(world, &probe);
            ui.label(
                RichText::new(format!("Snapped Elevation: Y = {:.0}", sy))
                    .small()
                    .color(Color32::from_rgb(130, 235, 165)),
            );
        }
    } else {
        ui.add(egui::Slider::new(&mut draft.target_y, -32.0..=260.0).text("Target Y"));
    }

    let surf_label = draft
        .surface_block
        .as_deref()
        .map(|b| b.trim_start_matches("minecraft:"))
        .unwrap_or("Natural Auto-Texture");
    egui::ComboBox::from_label("Pad Surface")
        .selected_text(surf_label)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(draft.surface_block.is_none(), "Natural Auto-Texture")
                .clicked()
            {
                draft.surface_block = None;
            }
            for &bid in &[
                "minecraft:grass_block",
                "minecraft:dirt_path",
                "minecraft:cobblestone",
                "minecraft:stone_bricks",
                "minecraft:gravel",
                "minecraft:sand",
            ] {
                let sel = draft.surface_block.as_deref() == Some(bid);
                if ui
                    .selectable_label(sel, bid.trim_start_matches("minecraft:"))
                    .clicked()
                {
                    draft.surface_block = Some(bid.to_string());
                }
            }
        });
}

fn draw_river_spline_sidebar(
    ui: &mut egui::Ui,
    draft: &mut RiverLayerParams,
    commit_out: &mut bool,
) {
    ui.label(
        RichText::new("Spline-Carved River")
            .strong()
            .color(Color32::from_rgb(90, 200, 255)),
    );
    ui.label(
        RichText::new(
            "Click source-to-mouth points on the terrain. Drag points or pull segments to bend; scroll on a point to tune sharpness.",
        )
        .small()
        .weak(),
    );
    ui.add_space(4.0);

    ui.add(egui::Slider::new(&mut draft.width, 3.0..=28.0).text("Channel Width"));
    ui.add(egui::Slider::new(&mut draft.depth, 2.0..=18.0).text("Carve Depth"));
    ui.add(egui::Slider::new(&mut draft.bank_feather, 2.0..=22.0).text("Bank Feather"));
    ui.add(egui::Slider::new(&mut draft.water_recess, 0.0..=4.0).text("Water Recess"));

    ui.separator();
    ui.label(format!("Control points: {}", draft.spline.len()));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                draft.spline.len() >= 2,
                egui::Button::new(
                    RichText::new("Apply River Layer")
                        .strong()
                        .color(Color32::from_rgb(130, 240, 155)),
                ),
            )
            .clicked()
        {
            *commit_out = true;
        }
        if ui
            .add_enabled(!draft.spline.is_empty(), egui::Button::new("Undo Pt"))
            .clicked()
        {
            draft.spline.points.pop();
        }
        if ui
            .add_enabled(!draft.spline.is_empty(), egui::Button::new("Clear"))
            .clicked()
        {
            draft.spline.clear();
        }
    });
}

fn draw_path_maker_sidebar(
    ui: &mut egui::Ui,
    draft: &mut PathDraft,
    commit_out: &mut bool,
) {
    ui.label(
        RichText::new("Path & Bridge Maker")
            .strong()
            .color(Color32::from_rgb(130, 235, 165)),
    );
    ui.label(
        RichText::new(
            "Click terrain to add waypoints, drag segments to curve, scroll on points for sharpness. Live ghost preview shows stairs, props & bridges.",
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

    ui.add(egui::Slider::new(&mut draft.width, 1..=9).text("Width (blocks)"));
    ui.checkbox(&mut draft.auto_switchbacks, "Auto-Wind Steep Slopes");
    if draft.auto_switchbacks {
        ui.add(egui::Slider::new(&mut draft.max_grade, 0.22..=0.75).text("Max Slope Grade"));
    }
    ui.checkbox(&mut draft.avoid_obstacles, "Avoid Cliffs & Trees");
    ui.checkbox(&mut draft.use_stairs_and_slabs, "Stairs & Slabs on Slopes");
    ui.checkbox(&mut draft.auto_bridges, "Auto-Generate Bridges");
    if draft.auto_bridges {
        ui.add(egui::Slider::new(&mut draft.bridge_arch_height, 1.0..=10.0).text("Bridge Arch"));
    }
    ui.checkbox(&mut draft.add_railings, "Parapets & Railings");
    ui.horizontal(|ui| {
        ui.checkbox(&mut draft.add_props, "Roadside Props");
        if ui
            .small_button("Shuffle")
            .on_hover_text("Shuffle roadside lanterns, rocks, bushes & weathered edges")
            .clicked()
        {
            draft.prop_seed = draft
                .prop_seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
        }
    });

    ui.separator();
    ui.label(format!("Control points: {}", draft.spline.len()));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                draft.spline.len() >= 2,
                egui::Button::new(
                    RichText::new("Apply Path Layer")
                        .strong()
                        .color(Color32::from_rgb(130, 240, 155)),
                ),
            )
            .clicked()
        {
            *commit_out = true;
        }
        if ui
            .add_enabled(!draft.spline.is_empty(), egui::Button::new("Undo Pt"))
            .clicked()
        {
            draft.spline.points.pop();
        }
        if ui
            .add_enabled(!draft.spline.is_empty(), egui::Button::new("Clear"))
            .clicked()
        {
            draft.spline.clear();
        }
    });
}

fn push_spline_control_pins(
    lines: &mut Vec<([f32; 3], [f32; 3], [f32; 3])>,
    spline: &SplineCurve,
    highlight_idx: Option<usize>,
    base_col: [f32; 3],
) {
    for (idx, pt) in spline.points.iter().enumerate() {
        let col = if highlight_idx == Some(idx) {
            [1.0, 0.94, 0.22]
        } else {
            base_col
        };
        let p = pt.vec3();
        let top = p + Vec3::new(0.0, 5.5, 0.0);
        lines.push((p.to_array(), top.to_array(), col));
        // Small cube/marker at pin top scaled subtly by tension
        let r = 0.55 + (1.0 - pt.tension.abs()) * 0.25;
        push_wireframe_box(lines, top - Vec3::splat(r), top + Vec3::splat(r), col);
    }
}

fn draw_massing_brush_sidebar(
    ui: &mut egui::Ui,
    draft: &mut MassingBrushDraft,
    commit_layer_out: &mut bool,
    convert_obj_out: &mut bool,
) {
    ui.label(
        RichText::new("Architectural Massing Brush")
            .strong()
            .color(Color32::from_rgb(255, 178, 110)),
    );
    ui.label(
        RichText::new(
            "Paint coarse 3D building silhouettes (floors, porches, roofs, stairs, towers). The Style Solver populates walls, timber framing, windows & overhanging roofs automatically.",
        )
        .small()
        .weak(),
    );
    ui.add_space(4.0);

    egui::ComboBox::from_label("Style Preset")
        .selected_text(draft.params.style.label())
        .show_ui(ui, |ui| {
            for &st in BuildingStyle::all() {
                ui.selectable_value(&mut draft.params.style, st, st.label());
            }
        });

    ui.separator();
    ui.label(RichText::new("Volume Role").strong());
    for &role in MassingRole::all() {
        let sel = draft.active_role == role;
        if ui
            .add_sized(
                [ui.available_width(), 22.0],
                egui::SelectableLabel::new(sel, role.label()),
            )
            .clicked()
        {
            draft.active_role = role;
            draft.brush_size = role.default_size();
        }
    }

    ui.add_space(4.0);
    ui.add(egui::Slider::new(&mut draft.brush_size[0], 3..=25).text("Width X"));
    ui.add(egui::Slider::new(&mut draft.brush_size[1], 3..=24).text("Height Y"));
    ui.add(egui::Slider::new(&mut draft.brush_size[2], 3..=25).text("Depth Z"));

    egui::ComboBox::from_label("Facing (R)")
        .selected_text(draft.facing.label())
        .show_ui(ui, |ui| {
            for &f in FacingDir::all() {
                ui.selectable_value(&mut draft.facing, f, f.label());
            }
        });

    ui.checkbox(&mut draft.auto_stack, "Auto-Stack on Painted Volumes");
    ui.checkbox(&mut draft.live_detail_preview, "Live Architectural Preview");
    ui.checkbox(&mut draft.params.auto_roof, "Auto-Pitched Roofs");
    ui.checkbox(&mut draft.params.roof_overhang, "Overhanging Roof Eaves");
    ui.checkbox(&mut draft.params.add_window_details, "Window Shutters & Sills");
    ui.checkbox(&mut draft.params.add_chimney_and_lanterns, "Chimney & Lanterns");

    ui.separator();
    ui.label(format!("Painted volumes: {}", draft.params.volumes.len()));
    let has_vols = !draft.params.volumes.is_empty();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                has_vols,
                egui::Button::new(
                    RichText::new("Apply Building Layer")
                        .strong()
                        .color(Color32::from_rgb(130, 240, 155)),
                ),
            )
            .clicked()
        {
            *commit_layer_out = true;
        }
        if ui.add_enabled(has_vols, egui::Button::new("Undo")).clicked() {
            draft.params.volumes.pop();
        }
        if ui.add_enabled(has_vols, egui::Button::new("Clear")).clicked() {
            draft.params.volumes.clear();
        }
    });
    if ui
        .add_enabled(
            has_vols,
            egui::Button::new(
                RichText::new("Spawn as Editable 3D Object (Tab)")
                    .color(Color32::from_rgb(245, 200, 110)),
            ),
        )
        .clicked()
    {
        *convert_obj_out = true;
    }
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
