use noise::{NoiseFn, Perlin};

/// A 2D grayscale alpha brush or heightmap stamp in [0.0, 1.0].
#[derive(Debug, Clone)]
pub struct BrushAlpha {
    pub id: String,
    pub name: String,
    pub source: String,
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl BrushAlpha {
    /// Sample bilinearly with normalized UV coordinates in [0.0, 1.0] and rotation (radians).
    #[inline]
    pub fn sample_rotated(&self, nx: f32, nz: f32, rotation_rad: f32) -> f32 {
        // nx, nz in [-1.0, 1.0]
        let (sin_r, cos_r) = rotation_rad.sin_cos();
        let rx = nx * cos_r - nz * sin_r;
        let rz = nx * sin_r + nz * cos_r;
        let u = rx * 0.5 + 0.5;
        let v = rz * 0.5 + 0.5;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return 0.0;
        }
        let fx = u * (self.width - 1) as f32;
        let fy = v * (self.height - 1) as f32;
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let s00 = self.data[y0 * self.width + x0];
        let s10 = self.data[y0 * self.width + x1];
        let s01 = self.data[y1 * self.width + x0];
        let s11 = self.data[y1 * self.width + x1];
        let a = s00 + (s10 - s00) * tx;
        let b = s01 + (s11 - s01) * tx;
        a + (b - a) * ty
    }

    /// Decode any PNG/JPEG/WebP image buffer into a normalized [0.0, 1.0] brush/heightmap.
    pub fn from_image_bytes(
        bytes: &[u8],
        id: impl Into<String>,
        name: impl Into<String>,
        source: impl Into<String>,
    ) -> Result<Self, String> {
        let img = image::load_from_memory(bytes).map_err(|e| format!("Image decode error: {e}"))?;
        let gray = img.to_luma16();
        let (w, h) = gray.dimensions();
        if w == 0 || h == 0 {
            return Err("Empty image dimensions".into());
        }
        let mut data = Vec::with_capacity((w * h) as usize);
        let mut min_v = u16::MAX;
        let mut max_v = 0u16;
        for p in gray.pixels() {
            min_v = min_v.min(p.0[0]);
            max_v = max_v.max(p.0[0]);
        }
        let span = (max_v.saturating_sub(min_v)).max(1) as f32;
        for p in gray.pixels() {
            data.push((p.0[0].saturating_sub(min_v)) as f32 / span);
        }
        Ok(Self {
            id: id.into(),
            name: name.into(),
            source: source.into(),
            width: w as usize,
            height: h as usize,
            data,
        })
    }
}

/// Generate a suite of high-resolution sculpted alpha brushes (WorldPainter-style custom mountain brushes).
pub fn builtin_brushes() -> Vec<BrushAlpha> {
    vec![
        make_mountain_ridge_brush("brush_alpine_ridge", "Alpine Ridge Peak", 11),
        make_volcanic_cone_brush("brush_volcanic_caldera", "Volcanic Caldera Stamp", 22),
        make_crater_brush("brush_impact_crater", "Impact Crater", 33),
        make_mesa_plateau_brush("brush_terraced_mesa", "Terraced Mesa Plateau", 44),
        make_dunes_brush("brush_wind_dunes", "Wind-Swept Dunes", 55),
        make_canyon_stamp_brush("brush_eroded_spur", "Eroded Mountain Spur", 66),
    ]
}

fn make_mountain_ridge_brush(id: &str, name: &str, seed: u32) -> BrushAlpha {
    let size = 128usize;
    let perlin = Perlin::new(seed);
    let mut data = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let ny = (y as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r >= 1.0 {
                continue;
            }
            let mask = (1.0 - r * r).powi(2);
            let mut amp = 1.0;
            let mut freq = 2.6;
            let mut ridge = 0.0;
            let mut norm = 0.0;
            for _ in 0..5 {
                let n = 1.0 - perlin.get([nx * freq, ny * freq]).abs();
                ridge += n * n * amp;
                norm += amp;
                amp *= 0.5;
                freq *= 2.1;
            }
            let peak = (1.0 - r).powf(1.2) * 0.55 + (ridge / norm) * 0.55;
            data[y * size + x] = (peak * mask).clamp(0.0, 1.0) as f32;
        }
    }
    BrushAlpha {
        id: id.into(),
        name: name.into(),
        source: "Built-in Brush".into(),
        width: size,
        height: size,
        data,
    }
}

fn make_volcanic_cone_brush(id: &str, name: &str, seed: u32) -> BrushAlpha {
    let size = 128usize;
    let perlin = Perlin::new(seed);
    let mut data = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let ny = (y as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r >= 1.0 {
                continue;
            }
            let cone = (1.0 - r).powf(1.35);
            let caldera = if r < 0.25 {
                (1.0 - r / 0.25).powi(2) * 0.52
            } else {
                0.0
            };
            let noise = perlin.get([nx * 4.5, ny * 4.5]) * 0.12 * (1.0 - r);
            data[y * size + x] = (cone - caldera + noise).clamp(0.0, 1.0) as f32;
        }
    }
    BrushAlpha {
        id: id.into(),
        name: name.into(),
        source: "Built-in Brush".into(),
        width: size,
        height: size,
        data,
    }
}

fn make_crater_brush(id: &str, name: &str, seed: u32) -> BrushAlpha {
    let size = 128usize;
    let perlin = Perlin::new(seed);
    let mut data = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let ny = (y as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r >= 1.0 {
                continue;
            }
            let rim = (-((r - 0.56) / 0.16).powi(2)).exp();
            let noise = perlin.get([nx * 6.0, ny * 6.0]) * 0.12;
            let mask = (1.0 - r).clamp(0.0, 1.0);
            data[y * size + x] = ((rim + noise * rim) * mask.sqrt()).clamp(0.0, 1.0) as f32;
        }
    }
    BrushAlpha {
        id: id.into(),
        name: name.into(),
        source: "Built-in Brush".into(),
        width: size,
        height: size,
        data,
    }
}

fn make_mesa_plateau_brush(id: &str, name: &str, seed: u32) -> BrushAlpha {
    let size = 128usize;
    let perlin = Perlin::new(seed);
    let mut data = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let ny = (y as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let warp = perlin.get([nx * 2.5, ny * 2.5]) * 0.18;
            let r = ((nx + warp).powi(2) + (ny - warp).powi(2)).sqrt();
            if r >= 1.0 {
                continue;
            }
            let raw = (1.0 - r).clamp(0.0, 1.0);
            // Quantize into 3 clean mesa steps
            let steps = 3.0;
            let terraced = ((raw * steps).floor() + (raw * steps).fract().powf(4.0)) / steps;
            data[y * size + x] = terraced.clamp(0.0, 1.0) as f32;
        }
    }
    BrushAlpha {
        id: id.into(),
        name: name.into(),
        source: "Built-in Brush".into(),
        width: size,
        height: size,
        data,
    }
}

fn make_dunes_brush(id: &str, name: &str, seed: u32) -> BrushAlpha {
    let size = 128usize;
    let perlin = Perlin::new(seed);
    let mut data = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let ny = (y as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r >= 1.0 {
                continue;
            }
            let mask = (1.0 - r * r).powi(2);
            let wave = ((nx * 7.5 + perlin.get([nx * 2.0, ny * 2.0]) * 1.4).sin() * 0.5 + 0.5)
                .powf(0.75);
            data[y * size + x] = (wave * mask).clamp(0.0, 1.0) as f32;
        }
    }
    BrushAlpha {
        id: id.into(),
        name: name.into(),
        source: "Built-in Brush".into(),
        width: size,
        height: size,
        data,
    }
}

fn make_canyon_stamp_brush(id: &str, name: &str, seed: u32) -> BrushAlpha {
    let size = 128usize;
    let perlin = Perlin::new(seed);
    let mut data = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let ny = (y as f64 / (size - 1) as f64) * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r >= 1.0 {
                continue;
            }
            let angle = ny.atan2(nx);
            let ribs = (angle * 5.0 + perlin.get([nx * 3.0, ny * 3.0]) * 1.8).cos() * 0.5 + 0.5;
            let slope = (1.0 - r).powf(1.4);
            let val = slope * (0.45 + 0.55 * ribs);
            data[y * size + x] = val.clamp(0.0, 1.0) as f32;
        }
    }
    BrushAlpha {
        id: id.into(),
        name: name.into(),
        source: "Built-in Brush".into(),
        width: size,
        height: size,
        data,
    }
}
