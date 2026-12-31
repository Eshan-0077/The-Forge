use crate::export::anvil::{export_anvil_world_with_progress, ExportOptions, ExportReport};
use crate::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use crate::world::generators::TerrainPreset;
use crate::world::terrain::TerrainWorld;
use egui::{Align2, Color32, ColorImage, FontId, Pos2, Rect, Rounding, TextureHandle, TextureOptions, Vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Final payload produced by a background task shown behind the Minecraft Loading Screen.
pub enum LoadingResult {
    NewWorld {
        world: Box<TerrainWorld>,
        toast: String,
    },
    OpenedProject {
        world: Box<TerrainWorld>,
        path: PathBuf,
    },
    ExportFinished(Result<ExportReport, String>),
    ErosionFinished {
        heights: Vec<f32>,
        toast: String,
    },
    Error(String),
}

struct SharedLoadingState {
    progress: f32,
    stage: String,
    detail: String,
    done: bool,
    result: Option<LoadingResult>,
}

/// Authentic Minecraft Java Edition "Building terrain..." / "Generating world..." loading screen.
/// Renders the classic darkened tiled dirt background, percentage readout, and expanding
/// chunk-generation status map square while heavy world operations run smoothly off-thread.
pub struct MinecraftLoadingScreen {
    active_title: String,
    shared: Option<Arc<Mutex<SharedLoadingState>>>,
    started_at: Instant,
    display_progress: f32,
    dirt_tex: Option<TextureHandle>,
}

impl Default for MinecraftLoadingScreen {
    fn default() -> Self {
        Self {
            active_title: String::new(),
            shared: None,
            started_at: Instant::now(),
            display_progress: 0.0,
            dirt_tex: None,
        }
    }
}

impl MinecraftLoadingScreen {
    pub fn is_active(&self) -> bool {
        self.shared.is_some()
    }

    /// Launch world generation in a background thread behind the Minecraft loading screen.
    pub fn start_generate_world(
        &mut self,
        target_blocks: usize,
        preset: TerrainPreset,
        seed: u32,
        sea_level: f32,
        auto_ocean: bool,
        default_biome: u8,
        title: impl Into<String>,
    ) {
        let shared = Arc::new(Mutex::new(SharedLoadingState {
            progress: 0.05,
            stage: "Preparing spawn area...".to_string(),
            detail: format!("{} • {}×{} blocks", preset.label(), target_blocks, target_blocks),
            done: false,
            result: None,
        }));
        self.active_title = title.into();
        self.started_at = Instant::now();
        self.display_progress = 0.0;
        self.shared = Some(shared.clone());

        std::thread::spawn(move || {
            if let Ok(mut st) = shared.lock() {
                st.progress = 0.28;
                st.stage = "Building terrain...".to_string();
            }
            let world = TerrainWorld::new_sized(
                target_blocks,
                preset,
                seed,
                sea_level,
                auto_ocean,
                default_biome,
            );
            if let Ok(mut st) = shared.lock() {
                st.progress = 0.85;
                st.stage = "Applying biome & material rules...".to_string();
            }
            let toast = format!(
                "Created {} ({}×{} blocks, Water Y={:.0}, Auto-Ocean: {})",
                preset.label(),
                world.world_block_width(),
                world.world_block_depth(),
                world.sea_level,
                if world.auto_ocean { "ON" } else { "OFF" }
            );
            if let Ok(mut st) = shared.lock() {
                st.progress = 1.0;
                st.stage = "Joining world...".to_string();
                st.done = true;
                st.result = Some(LoadingResult::NewWorld {
                    world: Box::new(world),
                    toast,
                });
            }
        });
    }

    /// Launch `.forge` project loading in a background thread.
    pub fn start_open_project(&mut self, path: PathBuf) {
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project.forge")
            .to_string();
        let shared = Arc::new(Mutex::new(SharedLoadingState {
            progress: 0.1,
            stage: "Reading world data...".to_string(),
            detail: fname,
            done: false,
            result: None,
        }));
        self.active_title = "Loading World".to_string();
        self.started_at = Instant::now();
        self.display_progress = 0.0;
        self.shared = Some(shared.clone());

        std::thread::spawn(move || {
            if let Ok(mut st) = shared.lock() {
                st.progress = 0.45;
                st.stage = "Building terrain & layers...".to_string();
            }
            let res = match TerrainWorld::load_project(&path) {
                Ok(w) => LoadingResult::OpenedProject {
                    world: Box::new(w),
                    path,
                },
                Err(e) => LoadingResult::Error(format!("Open failed: {e}")),
            };
            if let Ok(mut st) = shared.lock() {
                st.progress = 1.0;
                st.stage = "Joining world...".to_string();
                st.done = true;
                st.result = Some(res);
            }
        });
    }

    /// Launch streaming Anvil `.mca` world export in a background thread with real region progress.
    pub fn start_export_anvil(
        &mut self,
        world_snapshot: TerrainWorld,
        destination: PathBuf,
        opts: ExportOptions,
    ) {
        let total_w = world_snapshot.world_block_width();
        let total_d = world_snapshot.world_block_depth();
        let shared = Arc::new(Mutex::new(SharedLoadingState {
            progress: 0.02,
            stage: "Saving chunks...".to_string(),
            detail: format!("{} ({}×{} blocks)", opts.world_name, total_w, total_d),
            done: false,
            result: None,
        }));
        self.active_title = "Exporting Minecraft World".to_string();
        self.started_at = Instant::now();
        self.display_progress = 0.0;
        self.shared = Some(shared.clone());

        std::thread::spawn(move || {
            let progress_shared = shared.clone();
            let res = export_anvil_world_with_progress(
                &world_snapshot,
                &destination,
                &opts,
                move |frac, detail| {
                    if let Ok(mut st) = progress_shared.lock() {
                        st.progress = frac.clamp(0.0, 1.0);
                        st.detail = detail;
                        st.stage = if frac < 0.95 {
                            "Generating & writing Anvil chunks...".to_string()
                        } else {
                            "Finalizing level.dat...".to_string()
                        };
                    }
                },
            );
            if let Ok(mut st) = shared.lock() {
                st.progress = 1.0;
                st.stage = "Export complete!".to_string();
                st.done = true;
                st.result = Some(LoadingResult::ExportFinished(res));
            }
        });
    }

    /// Launch physical hydraulic or thermal erosion in a background thread.
    pub fn start_erosion(
        &mut self,
        mut heights: Vec<f32>,
        width: usize,
        depth: usize,
        hydraulic: bool,
        count: usize,
    ) {
        let shared = Arc::new(Mutex::new(SharedLoadingState {
            progress: 0.12,
            stage: if hydraulic {
                "Simulating rainfall & rivers...".to_string()
            } else {
                "Settling cliffs & talus slopes...".to_string()
            },
            detail: if hydraulic {
                format!("{count} hydraulic droplets")
            } else {
                format!("{count} thermal passes")
            },
            done: false,
            result: None,
        }));
        self.active_title = "Shaping Terrain".to_string();
        self.started_at = Instant::now();
        self.display_progress = 0.0;
        self.shared = Some(shared.clone());

        std::thread::spawn(move || {
            let toast = if hydraulic {
                let params = ErosionParams {
                    droplets: count,
                    seed: rand::random(),
                    ..Default::default()
                };
                apply_hydraulic_erosion(&mut heights, width, depth, params, None);
                format!("Simulated {count} hydraulic droplets")
            } else {
                apply_thermal_erosion(&mut heights, width, depth, count, 0.85, 0.32);
                format!("Applied {count} thermal erosion passes")
            };
            if let Ok(mut st) = shared.lock() {
                st.progress = 1.0;
                st.stage = "Rebuilding chunks...".to_string();
                st.done = true;
                st.result = Some(LoadingResult::ErosionFinished { heights, toast });
            }
        });
    }

    /// Ensure the darkened 16×16 tiled Minecraft dirt background texture is uploaded to `egui`.
    fn ensure_dirt_texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
        self.dirt_tex.get_or_insert_with(|| {
            // Classic 16×16 Minecraft dirt pixels darkened to ~36% brightness (exact options_background.png look)
            let mut pixels = Vec::with_capacity(16 * 16);
            for y in 0..16usize {
                for x in 0..16usize {
                    let h = ((x.wrapping_mul(374_761_393))
                        .wrapping_add(y.wrapping_mul(668_265_263))
                        .wrapping_add(73))
                        ^ (x.wrapping_mul(19) ^ y.wrapping_mul(31));
                    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177) ^ (h >> 16);
                    let pick = h % 12;
                    let (r, g, b): (u8, u8, u8) = match pick {
                        0 => (150, 108, 74), // warm dirt highlight
                        1 => (104, 72, 46),  // dark soil fleck
                        2 => (122, 118, 112),// tiny pebble grain
                        3..=5 => (134, 96, 67),
                        _ => (120, 85, 58),
                    };
                    // Darken just like Minecraft Java's 64/255 tint over dirt.png
                    let dr = ((r as u16 * 72) / 255) as u8;
                    let dg = ((g as u16 * 72) / 255) as u8;
                    let db = ((b as u16 * 72) / 255) as u8;
                    pixels.push(Color32::from_rgb(dr, dg, db));
                }
            }
            let img = ColorImage {
                size: [16, 16],
                pixels,
            };
            ctx.load_texture("mc_loading_dirt_bg", img, TextureOptions::NEAREST_REPEAT)
        })
    }

    /// Render the Minecraft Generating World loading overlay if active, and return `Some(LoadingResult)` once finished.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<LoadingResult> {
        let shared = self.shared.as_ref()?.clone();
        let (target_prog, stage, detail, is_done) = {
            let st = shared.lock().ok()?;
            (st.progress, st.stage.clone(), st.detail.clone(), st.done)
        };

        // Smoothly interpolate visual progress so the iconic chunk map radiates smoothly without jumping
        let elapsed = self.started_at.elapsed().as_secs_f32();
        let min_dwell_secs = 0.42_f32;
        if is_done {
            let visual_cap = (elapsed / min_dwell_secs).clamp(0.0, 1.0);
            self.display_progress = self.display_progress.max(visual_cap).min(1.0);
        } else {
            // While computing, glide toward target_prog (and creep gently so long ops never look frozen)
            let target = target_prog.max((elapsed * 0.12).min(0.92));
            self.display_progress += (target - self.display_progress) * 0.18;
        }

        ctx.request_repaint();

        let screen = ctx.screen_rect();
        let dirt_id = self.ensure_dirt_texture(ctx).id();

        egui::Area::new(egui::Id::new("mc_generating_world_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
                let painter = ui.painter();

                // 1. Exact Minecraft tiled dark dirt background (64×64px tiles)
                let tile_px = 64.0;
                let uv_max_x = rect.width() / tile_px;
                let uv_max_y = rect.height() / tile_px;
                painter.image(
                    dirt_id,
                    rect,
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(uv_max_x, uv_max_y)),
                    Color32::WHITE,
                );

                // Subtle vignette so the center chunk map pops crisply
                painter.rect_filled(
                    rect,
                    Rounding::ZERO,
                    Color32::from_rgba_unmultiplied(6, 8, 12, 70),
                );

                let center = rect.center();
                let pct = (self.display_progress * 100.0).round().clamp(0.0, 100.0) as u32;

                // 2. Title ("Building terrain..." / "Exporting Minecraft World")
                draw_mc_shadow_text(
                    painter,
                    Pos2::new(center.x, center.y - 106.0),
                    &self.active_title,
                    FontId::proportional(20.0),
                    Color32::WHITE,
                );

                // 3. Stage subtitle + exact percentage readout above the chunk square
                draw_mc_shadow_text(
                    painter,
                    Pos2::new(center.x, center.y - 80.0),
                    &format!("{stage}  {pct}%"),
                    FontId::proportional(14.5),
                    Color32::from_rgb(228, 234, 244),
                );

                // 4. Exact Minecraft Java `WorldLoadProgressScreen` expanding chunk-generation square!
                //    15×15 grid of 8×8px cells radiating outward from spawn chunk (7, 7)
                //    through authentic Minecraft ChunkStatus colors (gray -> slate -> olive -> green -> white).
                let grid_n: usize = 15;
                let cell_px = 8.0_f32;
                let map_px = grid_n as f32 * cell_px;
                let map_rect = Rect::from_center_size(
                    Pos2::new(center.x, center.y + 8.0),
                    Vec2::splat(map_px),
                );

                // Crisp dark pixel border around the chunk map
                painter.rect_filled(map_rect.expand(3.0), Rounding::ZERO, Color32::from_rgb(8, 9, 12));
                painter.rect_filled(map_rect, Rounding::ZERO, Color32::from_rgb(16, 17, 20));

                let half = (grid_n as f32 - 1.0) * 0.5;
                let max_r = (half * half * 2.0).sqrt();

                for gz in 0..grid_n {
                    for gx in 0..grid_n {
                        let dx = gx as f32 - half;
                        let dz = gz as f32 - half;
                        let dist = (dx * dx + dz * dz).sqrt() / max_r; // 0.0 center .. 1.0 corners
                        // Deterministic tiny per-chunk jitter just like async Minecraft chunk workers
                        let jitter = (((gx * 37 + gz * 91 + gx * gz * 13) % 19) as f32 / 19.0) * 0.14;
                        let wave = self.display_progress * 1.48 - dist * 0.85 - jitter;

                        let color = if wave <= 0.0 {
                            Color32::from_rgb(18, 18, 20) // Unstarted
                        } else if wave < 0.10 {
                            Color32::from_rgb(84, 84, 84) // Structure starts
                        } else if wave < 0.22 {
                            Color32::from_rgb(106, 134, 158) // Biomes
                        } else if wave < 0.36 {
                            Color32::from_rgb(154, 152, 102) // Noise / terrain
                        } else if wave < 0.52 {
                            Color32::from_rgb(92, 166, 56) // Surface & vegetation
                        } else if wave < 0.64 {
                            Color32::from_rgb(186, 212, 176) // Light pass
                        } else {
                            Color32::WHITE // Complete!
                        };

                        let cmin = Pos2::new(
                            map_rect.min.x + gx as f32 * cell_px,
                            map_rect.min.y + gz as f32 * cell_px,
                        );
                        painter.rect_filled(
                            Rect::from_min_size(cmin, Vec2::splat(cell_px)),
                            Rounding::ZERO,
                            color,
                        );
                    }
                }

                // 5. Helpful detail readout beneath the chunk square
                if !detail.is_empty() {
                    draw_mc_shadow_text(
                        painter,
                        Pos2::new(center.x, map_rect.max.y + 24.0),
                        &detail,
                        FontId::proportional(12.5),
                        Color32::from_rgb(184, 194, 210),
                    );
                }
            });

        // Complete once worker is done AND visual animation has reached 100%
        if is_done && self.display_progress >= 0.995 {
            let result = shared.lock().ok().and_then(|mut st| st.result.take());
            self.shared = None;
            return result;
        }
        None
    }
}

fn draw_mc_shadow_text(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    painter.text(
        pos + Vec2::new(1.5, 1.5),
        Align2::CENTER_CENTER,
        text,
        font.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, 220),
    );
    painter.text(pos, Align2::CENTER_CENTER, text, font, color);
}
