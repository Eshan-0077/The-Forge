use crate::assets::brushes::BrushAlpha;
use serde::Deserialize;
use std::io::Read;

/// Curated iconic real-world terrain landmarks available for 1-click live elevation (DEM) import!
#[derive(Debug, Clone)]
pub struct DemLandmark {
    pub id: &'static str,
    pub name: &'static str,
    pub region: &'static str,
    pub description: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub zoom: u32,
    pub recommended_min_y: f32,
    pub recommended_max_y: f32,
}

pub fn curated_dem_landmarks() -> &'static [DemLandmark] {
    &[
        DemLandmark {
            id: "dem_mount_fuji",
            name: "Mount Fuji",
            region: "Japan",
            description: "Iconic symmetrical stratovolcano and summit crater from live satellite DEM.",
            lat: 35.3606,
            lon: 138.7274,
            zoom: 11,
            recommended_min_y: 56.0,
            recommended_max_y: 235.0,
        },
        DemLandmark {
            id: "dem_grand_canyon",
            name: "Grand Canyon",
            region: "Arizona, USA",
            description: "Dramatic Colorado River gorge, tributary canyons, and sheer layered plateaus.",
            lat: 36.1069,
            lon: -112.1129,
            zoom: 11,
            recommended_min_y: 48.0,
            recommended_max_y: 185.0,
        },
        DemLandmark {
            id: "dem_matterhorn",
            name: "Matterhorn & Swiss Alps",
            region: "Switzerland / Italy",
            description: "Razor-sharp alpine pyramid peak with glacial valleys and steep arêtes.",
            lat: 45.9766,
            lon: 7.6585,
            zoom: 12,
            recommended_min_y: 58.0,
            recommended_max_y: 245.0,
        },
        DemLandmark {
            id: "dem_yosemite",
            name: "Yosemite Valley & Half Dome",
            region: "California, USA",
            description: "Glacially carved granite valley floor flanked by sheer monolith walls.",
            lat: 37.7459,
            lon: -119.5332,
            zoom: 12,
            recommended_min_y: 56.0,
            recommended_max_y: 220.0,
        },
        DemLandmark {
            id: "dem_everest",
            name: "Mount Everest & Khumbu",
            region: "Nepal / Tibet",
            description: "Earth's highest Himalayan ridges, glacial cirques, and steep icefalls.",
            lat: 27.9881,
            lon: 86.9250,
            zoom: 11,
            recommended_min_y: 62.0,
            recommended_max_y: 265.0,
        },
        DemLandmark {
            id: "dem_santorini",
            name: "Santorini Volcanic Caldera",
            region: "Greece",
            description: "Crescent-shaped submerged Aegean caldera with sheer cliff coastline.",
            lat: 36.3932,
            lon: 25.4300,
            zoom: 12,
            recommended_min_y: 42.0,
            recommended_max_y: 145.0,
        },
        DemLandmark {
            id: "dem_geirangerfjord",
            name: "Geirangerfjord",
            region: "Norway",
            description: "Deep glacial Nordic fjord winding between vertical mountain cliffs.",
            lat: 62.1008,
            lon: 7.0940,
            zoom: 11,
            recommended_min_y: 44.0,
            recommended_max_y: 215.0,
        },
        DemLandmark {
            id: "dem_kauai",
            name: "Kauai Na Pali Cliffs",
            region: "Hawaii, USA",
            description: "Fluted emerald volcanic ridges plunging straight into the Pacific Ocean.",
            lat: 22.1720,
            lon: -159.6420,
            zoom: 11,
            recommended_min_y: 46.0,
            recommended_max_y: 195.0,
        },
    ]
}

/// Convert WGS84 latitude/longitude to slippy-map tile coordinates `(x, y)` at `zoom`.
pub fn lat_lon_to_tile(lat_deg: f64, lon_deg: f64, zoom: u32) -> (u32, u32) {
    let n = (1u64 << zoom) as f64;
    let x = ((lon_deg + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0) as u32;
    let lat_rad = lat_deg.to_radians();
    let y = ((1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
        .floor()
        .clamp(0.0, n - 1.0) as u32;
    (x, y)
}

/// Decode a single Mapzen Terrarium PNG tile into elevation values in meters (`256 x 256`).
/// Formula: `elevation = (R * 256 + G + B / 256) - 32768`.
pub fn decode_terrarium_png(bytes: &[u8]) -> Result<(usize, usize, Vec<f32>), String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("Failed to decode Terrarium PNG tile: {e}"))?
        .to_rgb8();
    let (w, h) = img.dimensions();
    let mut elev = Vec::with_capacity((w * h) as usize);
    for p in img.pixels() {
        let r = p.0[0] as f32;
        let g = p.0[1] as f32;
        let b = p.0[2] as f32;
        let meters = (r * 256.0 + g + b / 256.0) - 32768.0;
        elev.push(meters);
    }
    Ok((w as usize, h as usize, elev))
}

/// Fetch a 2x2 stitched real-world elevation heightmap (`512x512`) from AWS Open Data Terrarium Tiles.
/// Completely public, free, and requires zero API keys.
pub fn fetch_real_world_dem(
    id: &str,
    name: &str,
    lat: f64,
    lon: f64,
    zoom: u32,
) -> Result<BrushAlpha, String> {
    let zoom = zoom.clamp(6, 13);
    let (tx, ty) = lat_lon_to_tile(lat, lon, zoom);
    let max_tile = (1u32 << zoom).saturating_sub(1);

    // Stitch 2x2 tiles around (tx, ty) for crisp 512x512 elevation data
    let tile_coords = [
        (tx, ty),
        ((tx + 1).min(max_tile), ty),
        (tx, (ty + 1).min(max_tile)),
        ((tx + 1).min(max_tile), (ty + 1).min(max_tile)),
    ];

    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(18))
        .user_agent("TerraForge-MC/0.1 (Minecraft 3D Terrain Tool)")
        .build();

    let mut tiles: Vec<(usize, usize, Vec<f32>)> = Vec::with_capacity(4);
    for &(cx, cy) in &tile_coords {
        let url = format!(
            "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{zoom}/{cx}/{cy}.png"
        );
        let resp = agent
            .get(&url)
            .call()
            .map_err(|e| format!("Network error fetching DEM tile ({zoom}/{cx}/{cy}): {e}"))?;
        let mut buf = Vec::new();
        resp.into_reader()
            .take(8 * 1024 * 1024)
            .read_to_end(&mut buf)
            .map_err(|e| format!("Read tile error: {e}"))?;
        tiles.push(decode_terrarium_png(&buf)?);
    }

    let tw = tiles[0].0;
    let th = tiles[0].1;
    let full_w = tw * 2;
    let full_h = th * 2;
    let mut stitched = vec![0.0f32; full_w * full_h];

    for (ti, (w, h, data)) in tiles.iter().enumerate() {
        let ox = (ti % 2) * tw;
        let oy = (ti / 2) * th;
        for y in 0..(*h).min(th) {
            for x in 0..(*w).min(tw) {
                stitched[(oy + y) * full_w + (ox + x)] = data[y * w + x];
            }
        }
    }

    let mut min_e = f32::MAX;
    let mut max_e = f32::MIN;
    for &e in &stitched {
        min_e = min_e.min(e);
        max_e = max_e.max(e);
    }
    let span = (max_e - min_e).max(1.0);
    let normalized: Vec<f32> = stitched
        .into_iter()
        .map(|e| ((e - min_e) / span).clamp(0.0, 1.0))
        .collect();

    Ok(BrushAlpha {
        id: id.to_string(),
        name: format!("{name} ({min_e:.0}m..{max_e:.0}m)"),
        source: format!("AWS Terrarium DEM z={zoom} ({lat:.3}, {lon:.3})"),
        width: full_w,
        height: full_h,
        data: normalized,
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct GeocodedPlace {
    pub display_name: String,
    pub lat: String,
    pub lon: String,
}

/// Geocode any real-world mountain, island, or landmark name using OpenStreetMap Nominatim.
pub fn geocode_place(query: &str) -> Result<Vec<(String, f64, f64)>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Enter a place name to search".into());
    }
    let encoded: String = trimmed
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            other => format!("%{other:02X}"),
        })
        .collect();

    let url = format!(
        "https://nominatim.openstreetmap.org/search?format=json&limit=5&q={encoded}"
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("TerraForge-MC/0.1 (Minecraft 3D Terrain Tool)")
        .build();

    let resp = agent
        .get(&url)
        .call()
        .map_err(|e| format!("Place search failed: {e}"))?;
    let places: Vec<GeocodedPlace> = resp
        .into_json()
        .map_err(|e| format!("Parse geocode JSON failed: {e}"))?;

    let mut out = Vec::new();
    for p in places {
        if let (Ok(lat), Ok(lon)) = (p.lat.parse::<f64>(), p.lon.parse::<f64>()) {
            out.push((p.display_name, lat, lon));
        }
    }
    Ok(out)
}
