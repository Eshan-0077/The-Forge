use crate::assets::brushes::BrushAlpha;
use crate::assets::dem::{fetch_real_world_dem, geocode_place};
use crate::assets::model_importer::{import_3d_model_bytes, VoxelizerOptions};
use crate::export::bp::parse_bp_bytes;
use crate::export::schem::{parse_bo2_text, parse_schematic_bytes};
use crate::world::material_rules::MaterialPalettePreset;
use crate::world::objects::VoxelObject;
use directories::ProjectDirs;
use serde::Deserialize;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use zip::ZipArchive;

/// Target action when importing a heightmap or brush.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HeightmapTarget {
    ApplyToTerrain { min_y: f32, max_y: f32 },
    EquipAsBrush,
}

/// Live GitHub repository result for discovering community Minecraft schematics & brushes.
#[derive(Debug, Clone)]
pub struct GitHubAssetRepo {
    pub full_name: String,
    pub description: String,
    pub html_url: String,
    pub stars: u32,
    pub default_branch: String,
}

/// Discovered downloadable file inside a GitHub repo (`.schem`, `.bo2`, `.obj`, `.glb`, `.png`, `.json`).
#[derive(Debug, Clone)]
pub struct RemoteAssetFile {
    pub name: String,
    pub path: String,
    pub download_url: String,
    pub kind: RemoteAssetKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAssetKind {
    Schematic,
    Bo2,
    Model3D,
    HeightmapOrBrush,
    PaletteJson,
    ZipPack,
}

impl RemoteAssetKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Schematic => ".schem / .schematic",
            Self::Bo2 => ".bo2 Object",
            Self::Model3D => "3D Model (.obj/.glb/.stl)",
            Self::HeightmapOrBrush => "Heightmap / Brush",
            Self::PaletteJson => "Palette JSON",
            Self::ZipPack => "Asset Pack .zip",
        }
    }
}

/// Async events delivered back to the UI thread without blocking 60 FPS rendering.
pub enum WebAssetEvent {
    HeightmapReady {
        brush: BrushAlpha,
        target: HeightmapTarget,
    },
    ObjectsReady {
        objects: Vec<VoxelObject>,
        source_label: String,
    },
    PaletteReady {
        palette: MaterialPalettePreset,
    },
    PlacesFound {
        query: String,
        results: Vec<(String, f64, f64)>,
    },
    GitHubReposFound {
        query: String,
        repos: Vec<GitHubAssetRepo>,
    },
    GitHubFilesFound {
        repo: String,
        files: Vec<RemoteAssetFile>,
    },
    Status(String),
    Error(String),
}

/// Background Web Asset Manager with local disk caching.
pub struct WebAssetHub {
    tx: Sender<WebAssetEvent>,
    rx: Receiver<WebAssetEvent>,
    pub busy_count: usize,
    pub last_status: String,
    pub place_results: Vec<(String, f64, f64)>,
    pub github_repos: Vec<GitHubAssetRepo>,
    pub inspected_repo: Option<String>,
    pub repo_files: Vec<RemoteAssetFile>,
    cache_dir: PathBuf,
}

impl WebAssetHub {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let cache_dir = ProjectDirs::from("com", "TheForge", "TheForge")
            .map(|d| d.cache_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("the_forge_cache"));
        let _ = fs::create_dir_all(&cache_dir);

        Self {
            tx,
            rx,
            busy_count: 0,
            last_status: "Ready — import 3D models (.obj/.glb/.stl), schematics (.schem/.bo2), DEM heightmaps, and palettes.".into(),
            place_results: Vec::new(),
            github_repos: Vec::new(),
            inspected_repo: None,
            repo_files: Vec::new(),
            cache_dir,
        }
    }

    pub fn poll_events(&mut self) -> Vec<WebAssetEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                WebAssetEvent::Status(msg) => {
                    self.last_status = msg.clone();
                }
                WebAssetEvent::Error(err) => {
                    self.busy_count = self.busy_count.saturating_sub(1);
                    self.last_status = format!("Error: {err}");
                }
                WebAssetEvent::HeightmapReady { .. }
                | WebAssetEvent::ObjectsReady { .. }
                | WebAssetEvent::PaletteReady { .. }
                | WebAssetEvent::PlacesFound { .. }
                | WebAssetEvent::GitHubReposFound { .. }
                | WebAssetEvent::GitHubFilesFound { .. } => {
                    self.busy_count = self.busy_count.saturating_sub(1);
                }
            }
            out.push(ev);
        }
        out
    }

    /// 1-Click: Fetch real-world DEM elevation from AWS Terrarium tiles at `(lat, lon, zoom)`.
    pub fn fetch_dem_async(
        &mut self,
        id: String,
        name: String,
        lat: f64,
        lon: f64,
        zoom: u32,
        target: HeightmapTarget,
    ) {
        self.busy_count += 1;
        self.last_status = format!("Fetching live real-world DEM for {name}...");
        let tx = self.tx.clone();
        std::thread::spawn(move || match fetch_real_world_dem(&id, &name, lat, lon, zoom) {
            Ok(brush) => {
                let _ = tx.send(WebAssetEvent::HeightmapReady { brush, target });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        });
    }

    /// Search any place on Earth via OpenStreetMap Nominatim.
    pub fn search_places_async(&mut self, query: String) {
        self.busy_count += 1;
        self.last_status = format!("Searching Earth coordinates for \"{query}\"...");
        let tx = self.tx.clone();
        std::thread::spawn(move || match geocode_place(&query) {
            Ok(results) => {
                let _ = tx.send(WebAssetEvent::PlacesFound { query, results });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        });
    }

    /// Search public GitHub repositories for Minecraft schematics, WorldPainter brushes, or BO2 packs!
    pub fn search_github_repos_async(&mut self, query: String) {
        self.busy_count += 1;
        self.last_status = format!("Searching GitHub repositories for \"{query}\"...");
        let tx = self.tx.clone();
        std::thread::spawn(move || match search_github_repos_sync(&query) {
            Ok(repos) => {
                let _ = tx.send(WebAssetEvent::GitHubReposFound { query, repos });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        });
    }

    /// Scan a GitHub repository's git tree to list all 1-click importable `.schem`, `.bo2`, `.png`, `.json` assets!
    pub fn inspect_github_repo_async(&mut self, full_name: String, default_branch: String) {
        self.busy_count += 1;
        self.last_status = format!("Scanning {full_name} for schematics, brushes & palettes...");
        let tx = self.tx.clone();
        std::thread::spawn(move || match list_github_repo_assets(&full_name, &default_branch) {
            Ok(files) => {
                let _ = tx.send(WebAssetEvent::GitHubFilesFound {
                    repo: full_name,
                    files,
                });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        });
    }

    /// Universal 1-Click URL Importer: automatically detects `.schem`, `.schematic`, `.bo2`,
    /// `.png`/`.jpg`/`.webp`, `.json` palette, or `.zip` asset packs and imports them!
    pub fn import_url_async(&mut self, url: String, heightmap_target: HeightmapTarget) {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.busy_count += 1;
        self.last_status = format!("Downloading asset from {trimmed}...");
        let tx = self.tx.clone();
        let cache_dir = self.cache_dir.clone();

        std::thread::spawn(move || {
            let normalized_url = normalize_github_blob_url(&trimmed);
            match download_cached(&normalized_url, &cache_dir) {
                Ok(bytes) => {
                    let filename = url_filename(&normalized_url);
                    dispatch_imported_bytes(
                        &bytes,
                        &filename,
                        &normalized_url,
                        heightmap_target,
                        &tx,
                    );
                }
                Err(e) => {
                    let _ = tx.send(WebAssetEvent::Error(e));
                }
            }
        });
    }

    /// Import a local file (`.schem`, `.schematic`, `.bo2`, `.png`, `.json`, `.zip`) using the exact same pipeline.
    pub fn import_local_file(
        &mut self,
        path: &Path,
        heightmap_target: HeightmapTarget,
    ) {
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("asset")
            .to_string();
        let source = path.display().to_string();
        match fs::read(path) {
            Ok(bytes) => {
                self.busy_count += 1;
                dispatch_imported_bytes(&bytes, &filename, &source, heightmap_target, &self.tx);
            }
            Err(e) => {
                self.last_status = format!("Failed to read {source}: {e}");
            }
        }
    }
}

/// Convert GitHub web viewer URLs (`github.com/user/repo/blob/...`) into raw download URLs automatically!
pub fn normalize_github_blob_url(url: &str) -> String {
    if url.contains("github.com/") && url.contains("/blob/") {
        url.replace("github.com/", "raw.githubusercontent.com/")
            .replace("/blob/", "/")
    } else {
        url.to_string()
    }
}

fn url_filename(url: &str) -> String {
    let clean = url.split('?').next().unwrap_or(url);
    clean
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("web_asset")
        .to_string()
}

fn cache_key(url: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn download_cached(url: &str, cache_dir: &Path) -> Result<Vec<u8>, String> {
    let key = cache_key(url);
    let cache_path = cache_dir.join(format!("{key}.bin"));
    if cache_path.exists() {
        if let Ok(bytes) = fs::read(&cache_path) {
            if !bytes.is_empty() {
                return Ok(bytes);
            }
        }
    }

    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(25))
        .user_agent("TheForge-MC/0.1 (Minecraft 3D Terrain Tool)")
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("Download failed for {url}: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(32 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Read response error: {e}"))?;
    let _ = fs::write(&cache_path, &buf);
    Ok(buf)
}

fn dispatch_imported_bytes(
    bytes: &[u8],
    filename: &str,
    source: &str,
    heightmap_target: HeightmapTarget,
    tx: &Sender<WebAssetEvent>,
) {
    let lower = filename.to_ascii_lowercase();
    let stem = filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(filename);
    let safe_id = format!(
        "web_{}",
        stem.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>()
    );

    if lower.ends_with(".schem") || lower.ends_with(".schematic") {
        match parse_schematic_bytes(bytes, safe_id, stem, source) {
            Ok(obj) => {
                let _ = tx.send(WebAssetEvent::ObjectsReady {
                    objects: vec![obj],
                    source_label: filename.to_string(),
                });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        }
    } else if lower.ends_with(".bp") {
        match parse_bp_bytes(bytes, safe_id, stem, source) {
            Ok(obj) => {
                let _ = tx.send(WebAssetEvent::ObjectsReady {
                    objects: vec![obj],
                    source_label: filename.to_string(),
                });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        }
    } else if lower.ends_with(".bo2") {
        let text = String::from_utf8_lossy(bytes);
        match parse_bo2_text(&text, safe_id, stem, source) {
            Ok(obj) => {
                let _ = tx.send(WebAssetEvent::ObjectsReady {
                    objects: vec![obj],
                    source_label: filename.to_string(),
                });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        }
    } else if lower.ends_with(".obj") || lower.ends_with(".glb") || lower.ends_with(".stl") {
        match import_3d_model_bytes(bytes, filename, source, VoxelizerOptions::default()) {
            Ok(obj) => {
                let _ = tx.send(WebAssetEvent::ObjectsReady {
                    objects: vec![obj],
                    source_label: filename.to_string(),
                });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        }
    } else if lower.ends_with(".json") {
        match serde_json::from_slice::<MaterialPalettePreset>(bytes) {
            Ok(palette) => {
                let _ = tx.send(WebAssetEvent::PaletteReady { palette });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(format!(
                    "Invalid The Forge palette JSON: {e}"
                )));
            }
        }
    } else if lower.ends_with(".zip") {
        match extract_zip_pack(bytes, source) {
            Ok((objs, brushes)) => {
                if !objs.is_empty() {
                    let _ = tx.send(WebAssetEvent::ObjectsReady {
                        objects: objs,
                        source_label: filename.to_string(),
                    });
                } else if let Some(b) = brushes.into_iter().next() {
                    let _ = tx.send(WebAssetEvent::HeightmapReady {
                        brush: b,
                        target: heightmap_target,
                    });
                } else {
                    let _ = tx.send(WebAssetEvent::Error(
                        "ZIP archive contained no .schem, .bp, .bo2, or image files".into(),
                    ));
                }
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        }
    } else if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
    {
        match BrushAlpha::from_image_bytes(bytes, safe_id, stem, source) {
            Ok(brush) => {
                let _ = tx.send(WebAssetEvent::HeightmapReady {
                    brush,
                    target: heightmap_target,
                });
            }
            Err(e) => {
                let _ = tx.send(WebAssetEvent::Error(e));
            }
        }
    } else {
        // Fallback auto-sniff: try schematic NBT, .bp blueprint, image, then BO2 text
        if let Ok(obj) = parse_schematic_bytes(bytes, safe_id.clone(), stem, source) {
            let _ = tx.send(WebAssetEvent::ObjectsReady {
                objects: vec![obj],
                source_label: filename.to_string(),
            });
        } else if let Ok(obj) = parse_bp_bytes(bytes, safe_id.clone(), stem, source) {
            let _ = tx.send(WebAssetEvent::ObjectsReady {
                objects: vec![obj],
                source_label: filename.to_string(),
            });
        } else if let Ok(brush) = BrushAlpha::from_image_bytes(bytes, safe_id.clone(), stem, source)
        {
            let _ = tx.send(WebAssetEvent::HeightmapReady {
                brush,
                target: heightmap_target,
            });
        } else if let Ok(obj) =
            parse_bo2_text(&String::from_utf8_lossy(bytes), safe_id, stem, source)
        {
            let _ = tx.send(WebAssetEvent::ObjectsReady {
                objects: vec![obj],
                source_label: filename.to_string(),
            });
        } else {
            let _ = tx.send(WebAssetEvent::Error(format!(
                "Could not recognize asset format for '{filename}'. Supported: .schem, .schematic, .bp, .bo2, .obj, .glb, .stl, .png/.jpg/.webp, .json, .zip"
            )));
        }
    }
}

fn extract_zip_pack(bytes: &[u8], source: &str) -> Result<(Vec<VoxelObject>, Vec<BrushAlpha>), String> {
    let reader = Cursor::new(bytes);
    let mut archive = ZipArchive::new(reader).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    let mut objects = Vec::new();
    let mut brushes = Vec::new();

    for i in 0..archive.len().min(64) {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let lower = name.to_ascii_lowercase();
        let short = name.rsplit('/').next().unwrap_or(&name);
        let stem = short.rsplit_once('.').map(|(s, _)| s).unwrap_or(short);
        let id = format!(
            "pack_{}_{}",
            i,
            stem.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
                .collect::<String>()
        );

        let mut buf = Vec::new();
        if entry.read_to_end(&mut buf).is_err() {
            continue;
        }
        if lower.ends_with(".schem") || lower.ends_with(".schematic") {
            if let Ok(obj) = parse_schematic_bytes(&buf, id, stem, source) {
                objects.push(obj);
            }
        } else if lower.ends_with(".bp") {
            if let Ok(obj) = parse_bp_bytes(&buf, id, stem, source) {
                objects.push(obj);
            }
        } else if lower.ends_with(".bo2") {
            if let Ok(obj) = parse_bo2_text(&String::from_utf8_lossy(&buf), id, stem, source) {
                objects.push(obj);
            }
        } else if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            if let Ok(b) = BrushAlpha::from_image_bytes(&buf, id, stem, source) {
                brushes.push(b);
            }
        }
    }

    Ok((objects, brushes))
}

#[derive(Deserialize)]
struct GhSearchResp {
    items: Vec<GhRepoItem>,
}

#[derive(Deserialize)]
struct GhRepoItem {
    full_name: String,
    description: Option<String>,
    html_url: String,
    stargazers_count: u32,
    default_branch: String,
}

fn search_github_repos_sync(query: &str) -> Result<Vec<GitHubAssetRepo>, String> {
    let q = if query.trim().is_empty() {
        "minecraft+schematic+OR+worldpainter+brushes".to_string()
    } else {
        let enc: String = query
            .trim()
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => (b as char).to_string(),
                b' ' => "+".to_string(),
                other => format!("%{other:02X}"),
            })
            .collect();
        format!("minecraft+{enc}")
    };
    let url = format!("https://api.github.com/search/repositories?q={q}&sort=stars&per_page=10");
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("TheForge-MC/0.1")
        .build();
    let resp = agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub search error: {e}"))?;
    let parsed: GhSearchResp = resp.into_json().map_err(|e| e.to_string())?;
    Ok(parsed
        .items
        .into_iter()
        .map(|r| GitHubAssetRepo {
            full_name: r.full_name,
            description: r.description.unwrap_or_default(),
            html_url: r.html_url,
            stars: r.stargazers_count,
            default_branch: r.default_branch,
        })
        .collect())
}

#[derive(Deserialize)]
struct GhTreeResp {
    tree: Vec<GhTreeEntry>,
}

#[derive(Deserialize)]
struct GhTreeEntry {
    path: String,
    #[serde(rename = "type")]
    entry_type: String,
}

fn list_github_repo_assets(
    full_name: &str,
    branch: &str,
) -> Result<Vec<RemoteAssetFile>, String> {
    let url = format!(
        "https://api.github.com/repos/{full_name}/git/trees/{branch}?recursive=1"
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("TheForge-MC/0.1")
        .build();
    let resp = agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub tree fetch error: {e}"))?;
    let parsed: GhTreeResp = resp.into_json().map_err(|e| e.to_string())?;

    let mut files = Vec::new();
    for item in parsed.tree {
        if item.entry_type != "blob" {
            continue;
        }
        let lower = item.path.to_ascii_lowercase();
        let kind = if lower.ends_with(".schem") || lower.ends_with(".schematic") {
            Some(RemoteAssetKind::Schematic)
        } else if lower.ends_with(".bo2") {
            Some(RemoteAssetKind::Bo2)
        } else if lower.ends_with(".obj") || lower.ends_with(".glb") || lower.ends_with(".stl") {
            Some(RemoteAssetKind::Model3D)
        } else if (lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".webp"))
            && (lower.contains("brush")
                || lower.contains("height")
                || lower.contains("mountain")
                || lower.contains("terrain")
                || lower.contains("stamp")
                || lower.contains("dem"))
        {
            Some(RemoteAssetKind::HeightmapOrBrush)
        } else if lower.ends_with(".zip") {
            Some(RemoteAssetKind::ZipPack)
        } else {
            None
        };

        if let Some(kind) = kind {
            let name = item.path.rsplit('/').next().unwrap_or(&item.path).to_string();
            let download_url = format!(
                "https://raw.githubusercontent.com/{full_name}/{branch}/{}",
                item.path.replace(' ', "%20")
            );
            files.push(RemoteAssetFile {
                name,
                path: item.path,
                download_url,
                kind,
            });
            if files.len() >= 120 {
                break;
            }
        }
    }
    Ok(files)
}
