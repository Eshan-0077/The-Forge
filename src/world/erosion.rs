use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

/// Parameters for particle-based hydraulic erosion.
#[derive(Debug, Clone, Copy)]
pub struct ErosionParams {
    pub droplets: usize,
    pub max_steps: usize,
    pub inertia: f32,
    pub sediment_capacity_factor: f32,
    pub min_sediment_capacity: f32,
    pub erode_speed: f32,
    pub deposit_speed: f32,
    pub evaporate_speed: f32,
    pub gravity: f32,
    pub brush_radius: i32,
    pub seed: u64,
}

impl Default for ErosionParams {
    fn default() -> Self {
        Self {
            droplets: 35_000,
            max_steps: 48,
            inertia: 0.08,
            sediment_capacity_factor: 4.0,
            min_sediment_capacity: 0.01,
            erode_speed: 0.28,
            deposit_speed: 0.28,
            evaporate_speed: 0.02,
            gravity: 4.0,
            brush_radius: 3,
            seed: 42,
        }
    }
}

/// Run hydraulic droplet erosion across the whole map or inside an optional circular mask `(cx, cz, radius)`.
pub fn apply_hydraulic_erosion(
    heights: &mut [f32],
    width: usize,
    depth: usize,
    params: ErosionParams,
    region: Option<(f32, f32, f32)>,
) {
    if width < 4 || depth < 4 {
        return;
    }

    let mut rng = StdRng::seed_from_u64(params.seed);

    // Precompute erosion brush weights
    let r = params.brush_radius.max(1);
    let mut offsets: Vec<(i32, i32, f32)> = Vec::new();
    let mut weight_sum = 0.0f32;
    for dz in -r..=r {
        for dx in -r..=r {
            let dist = ((dx * dx + dz * dz) as f32).sqrt();
            if dist < r as f32 {
                let w = 1.0 - dist / r as f32;
                offsets.push((dx, dz, w));
                weight_sum += w;
            }
        }
    }
    for entry in &mut offsets {
        entry.2 /= weight_sum.max(1e-6);
    }

    for _ in 0..params.droplets {
        let (mut pos_x, mut pos_z) = if let Some((cx, cz, rad)) = region {
            let angle = rng.gen_range(0.0..std::f32::consts::TAU);
            let dist = rng.gen::<f32>().sqrt() * rad;
            (
                (cx + angle.cos() * dist).clamp(2.0, (width - 3) as f32),
                (cz + angle.sin() * dist).clamp(2.0, (depth - 3) as f32),
            )
        } else {
            (
                rng.gen_range(2.0..(width - 3) as f32),
                rng.gen_range(2.0..(depth - 3) as f32),
            )
        };

        let mut dir_x = 0.0f32;
        let mut dir_z = 0.0f32;
        let mut speed = 1.0f32;
        let mut water = 1.0f32;
        let mut sediment = 0.0f32;

        for _ in 0..params.max_steps {
            let node_x = pos_x as usize;
            let node_z = pos_z as usize;
            if node_x < 1 || node_x >= width - 2 || node_z < 1 || node_z >= depth - 2 {
                break;
            }
            let cell_ox = pos_x - node_x as f32;
            let cell_oz = pos_z - node_z as f32;

            let (height, grad_x, grad_z) = sample_height_and_grad(heights, width, pos_x, pos_z);

            dir_x = dir_x * params.inertia - grad_x * (1.0 - params.inertia);
            dir_z = dir_z * params.inertia - grad_z * (1.0 - params.inertia);
            let len = (dir_x * dir_x + dir_z * dir_z).sqrt();
            if len > 1e-5 {
                dir_x /= len;
                dir_z /= len;
            } else {
                let a = rng.gen_range(0.0..std::f32::consts::TAU);
                dir_x = a.cos();
                dir_z = a.sin();
            }

            pos_x += dir_x;
            pos_z += dir_z;

            if pos_x < 2.0
                || pos_x >= (width - 3) as f32
                || pos_z < 2.0
                || pos_z >= (depth - 3) as f32
            {
                break;
            }

            let (new_height, _, _) = sample_height_and_grad(heights, width, pos_x, pos_z);
            let delta_h = new_height - height;

            let capacity = (-delta_h)
                .max(params.min_sediment_capacity)
                * speed
                * water
                * params.sediment_capacity_factor;

            if sediment > capacity || delta_h > 0.0 {
                let amount = if delta_h > 0.0 {
                    delta_h.min(sediment)
                } else {
                    (sediment - capacity) * params.deposit_speed
                };
                sediment -= amount;

                let idx = node_z * width + node_x;
                heights[idx] += amount * (1.0 - cell_ox) * (1.0 - cell_oz);
                heights[idx + 1] += amount * cell_ox * (1.0 - cell_oz);
                heights[idx + width] += amount * (1.0 - cell_ox) * cell_oz;
                heights[idx + width + 1] += amount * cell_ox * cell_oz;
            } else {
                let amount = ((capacity - sediment) * params.erode_speed).min(-delta_h);
                for &(dx, dz, w) in &offsets {
                    let ex = node_x as i32 + dx;
                    let ez = node_z as i32 + dz;
                    if ex >= 1 && ex < (width - 1) as i32 && ez >= 1 && ez < (depth - 1) as i32 {
                        let e_idx = ez as usize * width + ex as usize;
                        heights[e_idx] = (heights[e_idx] - amount * w).max(-58.0);
                    }
                }
                sediment += amount;
            }

            speed = (speed * speed + delta_h.abs() * params.gravity).sqrt();
            water *= 1.0 - params.evaporate_speed;
            if water < 0.01 {
                break;
            }
        }
    }
}

/// Apply thermal talus erosion (relax steep cliffs into realistic scree slopes).
pub fn apply_thermal_erosion(
    heights: &mut [f32],
    width: usize,
    depth: usize,
    iterations: usize,
    talus_angle_tan: f32,
    strength: f32,
) {
    let mut delta = vec![0.0f32; width * depth];
    let neighbors = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)];

    for _ in 0..iterations {
        delta.fill(0.0);
        for z in 1..depth - 1 {
            for x in 1..width - 1 {
                let idx = z * width + x;
                let h = heights[idx];
                let mut max_diff = 0.0f32;
                let mut total_diff = 0.0f32;
                let mut diffs = [0.0f32; 4];

                for (i, &(dx, dz)) in neighbors.iter().enumerate() {
                    let n_idx = (z as i32 + dz) as usize * width + (x as i32 + dx) as usize;
                    let diff = h - heights[n_idx];
                    if diff > talus_angle_tan {
                        diffs[i] = diff;
                        total_diff += diff;
                        if diff > max_diff {
                            max_diff = diff;
                        }
                    }
                }

                if total_diff > 0.0 {
                    let move_amt = strength * (max_diff - talus_angle_tan);
                    delta[idx] -= move_amt;
                    for (i, &(dx, dz)) in neighbors.iter().enumerate() {
                        if diffs[i] > 0.0 {
                            let n_idx = (z as i32 + dz) as usize * width + (x as i32 + dx) as usize;
                            delta[n_idx] += move_amt * (diffs[i] / total_diff);
                        }
                    }
                }
            }
        }
        for (h, d) in heights.iter_mut().zip(delta.iter()) {
            *h = (*h + *d).clamp(-58.0, 310.0);
        }
    }
}

#[inline]
fn sample_height_and_grad(heights: &[f32], width: usize, x: f32, z: f32) -> (f32, f32, f32) {
    let ix = x as usize;
    let iz = z as usize;
    let u = x - ix as f32;
    let v = z - iz as f32;

    let idx = iz * width + ix;
    let h00 = heights[idx];
    let h10 = heights[idx + 1];
    let h01 = heights[idx + width];
    let h11 = heights[idx + width + 1];

    let gx = (h10 - h00) * (1.0 - v) + (h11 - h01) * v;
    let gz = (h01 - h00) * (1.0 - u) + (h11 - h10) * u;
    let h = h00 * (1.0 - u) * (1.0 - v) + h10 * u * (1.0 - v) + h01 * (1.0 - u) * v + h11 * u * v;
    (h, gx, gz)
}
