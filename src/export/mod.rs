pub mod anvil;
pub mod bp;
pub mod nbt;
pub mod schem;

use crate::world::terrain::TerrainWorld;
use image::{GrayImage, Luma};
use std::path::Path;

/// Export the terrain heightfield as an 8-bit grayscale PNG heightmap.
pub fn export_heightmap_png(world: &TerrainWorld, path: &Path) -> Result<(), String> {
    let mut min_h = f32::MAX;
    let mut max_h = f32::MIN;
    for &h in &world.heights {
        min_h = min_h.min(h);
        max_h = max_h.max(h);
    }
    let span = (max_h - min_h).max(1.0);
    let mut img = GrayImage::new(world.width as u32, world.depth as u32);
    for z in 0..world.depth {
        for x in 0..world.width {
            let norm = ((world.heights[z * world.width + x] - min_h) / span).clamp(0.0, 1.0);
            img.put_pixel(x as u32, z as u32, Luma([(norm * 255.0).round() as u8]));
        }
    }
    img.save(path).map_err(|e| format!("Save PNG error: {e}"))
}
