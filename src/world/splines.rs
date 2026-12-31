use crate::viewport::camera::OrbitCamera;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// A single spline control point with adjustable bend tension (`-0.9` loose/wide to `+0.9` sharp/tight).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplinePoint {
    pub pos: [f32; 3],
    /// Kochanek–Bartels tension in [-0.9, 0.9] (0.0 = standard smooth Catmull-Rom)
    pub tension: f32,
}

impl SplinePoint {
    pub fn new(pos: Vec3) -> Self {
        Self {
            pos: pos.to_array(),
            tension: 0.0,
        }
    }

    #[inline]
    pub fn vec3(&self) -> Vec3 {
        Vec3::from_array(self.pos)
    }
}

/// Sampled point along an evaluated spline curve.
#[derive(Debug, Clone, Copy)]
pub struct SplineSample {
    pub pos: Vec3,
    pub tangent_xz: Vec2,
    pub segment_idx: usize,
    pub t_global: f32,
}

/// Interactive tension-controlled Catmull-Rom spline shared by Rivers, Paths, and Bridges.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SplineCurve {
    pub points: Vec<SplinePoint>,
}

impl SplineCurve {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn clear(&mut self) {
        self.points.clear();
    }

    pub fn push(&mut self, pos: Vec3) {
        self.points.push(SplinePoint::new(pos));
    }

    pub fn insert_after(&mut self, seg_idx: usize, pos: Vec3) -> usize {
        let insert_at = (seg_idx + 1).min(self.points.len());
        self.points.insert(insert_at, SplinePoint::new(pos));
        insert_at
    }

    /// Evaluate a point on segment `seg_idx` (`0..len-1`) at `t in [0, 1]` using tension-controlled Hermite splines.
    pub fn eval_segment(&self, seg_idx: usize, t: f32) -> Vec3 {
        let n = self.points.len();
        if n == 0 {
            return Vec3::ZERO;
        }
        if n == 1 {
            return self.points[0].vec3();
        }
        let i1 = seg_idx.min(n - 2);
        let i2 = i1 + 1;
        let i0 = i1.saturating_sub(1);
        let i3 = (i2 + 1).min(n - 1);

        let p0 = self.points[i0].vec3();
        let p1 = self.points[i1].vec3();
        let p2 = self.points[i2].vec3();
        let p3 = self.points[i3].vec3();

        let ten1 = self.points[i1].tension.clamp(-0.9, 0.9);
        let ten2 = self.points[i2].tension.clamp(-0.9, 0.9);

        // Kochanek–Bartels tangents scaled by (1 - tension) * 0.5
        let m1 = if i1 == 0 {
            (p2 - p1) * (1.0 - ten1)
        } else {
            (p2 - p0) * (0.5 * (1.0 - ten1))
        };
        let m2 = if i2 == n - 1 {
            (p2 - p1) * (1.0 - ten2)
        } else {
            (p3 - p1) * (0.5 * (1.0 - ten2))
        };

        let t = t.clamp(0.0, 1.0);
        let t2 = t * t;
        let t3 = t2 * t;

        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;

        p1 * h00 + m1 * h10 + p2 * h01 + m2 * h11
    }

    /// Resample the spline at roughly uniform horizontal spacing (`spacing` blocks).
    pub fn sample_uniform(&self, spacing: f32) -> Vec<SplineSample> {
        let n = self.points.len();
        if n < 2 {
            return Vec::new();
        }
        let spacing = spacing.max(0.4);

        let mut raw: Vec<(Vec3, usize)> = Vec::new();
        for seg in 0..(n - 1) {
            let approx_len = self.points[seg]
                .vec3()
                .distance(self.points[seg + 1].vec3())
                .max(1.0);
            let substeps = ((approx_len / spacing) * 3.0).ceil().clamp(8.0, 160.0) as usize;
            let start = if seg == 0 { 0 } else { 1 };
            for s in start..=substeps {
                let t = s as f32 / substeps as f32;
                raw.push((self.eval_segment(seg, t), seg));
            }
        }

        if raw.len() < 2 {
            return Vec::new();
        }

        // Arc-length thin to uniform spacing
        let mut out = Vec::new();
        let mut last = raw[0].0;
        out.push(SplineSample {
            pos: last,
            tangent_xz: Vec2::X,
            segment_idx: raw[0].1,
            t_global: 0.0,
        });

        for &(p, seg) in raw.iter().skip(1) {
            if Vec2::new(p.x - last.x, p.z - last.z).length() >= spacing {
                out.push(SplineSample {
                    pos: p,
                    tangent_xz: Vec2::X,
                    segment_idx: seg,
                    t_global: 0.0,
                });
                last = p;
            }
        }
        // Always include final endpoint
        let end = raw.last().unwrap();
        if out.last().unwrap().pos.distance(end.0) > 0.25 {
            out.push(SplineSample {
                pos: end.0,
                tangent_xz: Vec2::X,
                segment_idx: end.1,
                t_global: 1.0,
            });
        }

        let total = (out.len().saturating_sub(1)).max(1) as f32;
        for i in 0..out.len() {
            let prev = out[i.saturating_sub(1)].pos;
            let next = out[(i + 1).min(out.len() - 1)].pos;
            let d = Vec2::new(next.x - prev.x, next.z - prev.z).normalize_or_zero();
            out[i].tangent_xz = if d.length_squared() > 1e-4 { d } else { Vec2::X };
            out[i].t_global = i as f32 / total;
        }
        out
    }

    /// Screen-space picking of an existing control point within `max_px` pixels.
    pub fn pick_control_point(
        &self,
        camera: &OrbitCamera,
        local_mouse: [f32; 2],
        rect_w: f32,
        rect_h: f32,
        max_px: f32,
    ) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (i, pt) in self.points.iter().enumerate() {
            if let Some(sp) =
                camera.project_to_screen(pt.vec3() + Vec3::new(0.0, 1.5, 0.0), rect_w, rect_h)
            {
                let d = ((sp[0] - local_mouse[0]).powi(2) + (sp[1] - local_mouse[1]).powi(2)).sqrt();
                if d <= max_px && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|(_, idx)| idx)
    }

    /// Screen-space picking of a spline segment curve (for dragging a segment to bend it!).
    /// Returns `(segment_idx, world_pos_on_curve)`.
    pub fn pick_segment(
        &self,
        camera: &OrbitCamera,
        local_mouse: [f32; 2],
        rect_w: f32,
        rect_h: f32,
        max_px: f32,
    ) -> Option<(usize, Vec3)> {
        if self.points.len() < 2 {
            return None;
        }
        let mut best: Option<(f32, usize, Vec3)> = None;
        for seg in 0..(self.points.len() - 1) {
            let steps = 16usize;
            for s in 1..steps {
                let t = s as f32 / steps as f32;
                let wp = self.eval_segment(seg, t);
                if let Some(sp) =
                    camera.project_to_screen(wp + Vec3::new(0.0, 1.4, 0.0), rect_w, rect_h)
                {
                    let d = ((sp[0] - local_mouse[0]).powi(2) + (sp[1] - local_mouse[1]).powi(2))
                        .sqrt();
                    if d <= max_px && best.is_none_or(|(bd, _, _)| d < bd) {
                        best = Some((d, seg, wp));
                    }
                }
            }
        }
        best.map(|(_, seg, wp)| (seg, wp))
    }
}
