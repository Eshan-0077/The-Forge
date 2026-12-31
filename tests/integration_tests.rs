use byteorder::{BigEndian, ReadBytesExt};
use glam::Vec3;
use std::collections::HashMap;
use std::io::Cursor;
use the_forge::assets::dem::{decode_terrarium_png, lat_lon_to_tile};
use the_forge::assets::model_importer::{
    parse_obj_triangles, voxelize_triangles, VoxelizerOptions,
};
use the_forge::assets::web_hub::normalize_github_blob_url;
use the_forge::export::anvil::{export_anvil_world, ExportOptions, MinecraftVersion};
use the_forge::export::bp::{parse_bp_bytes, serialize_bp_json};
use the_forge::export::nbt::{
    pack_non_spanning_longs, read_nbt_auto, write_nbt_gzip, write_nbt_zlib, CompoundBuilder, NbtTag,
};
use the_forge::export::schem::{export_sponge_schem, parse_bo2_text, parse_schematic_bytes};
use the_forge::viewport::textures::MinecraftTextureAtlas;
use the_forge::viewport::voxel_mesher::{build_chunk_mesh, build_objects_mesh};
use the_forge::world::blocks::VoxelPaletteFilter;
use the_forge::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use the_forge::world::generators::TerrainPreset;
use the_forge::world::groves::GroveScatterParams;
use the_forge::world::landforms::{
    compute_auto_pad_y, preview_site_pad_voxels, GeologicalLandformsParams, PadShape, SitePadParams,
};
use the_forge::world::layers::{AutoPolishParams, LayerKind, RiverLayerParams};
use the_forge::world::massing::{
    compute_massing_snap_y, convert_massing_to_voxel_object, preview_massing_voxels,
    solve_massing_voxels, BuildingStyle, FacingDir, MassingBrushDraft, MassingLayerParams,
    MassingRole, MassingVolume,
};
use the_forge::world::objects::{GroveCategory, PlacedObject};
use the_forge::world::paths::{
    bake_path_to_world, compute_path_spine, evaluate_path, BridgeStyle, PathDraft,
};
use the_forge::world::splines::SplineCurve;
use the_forge::world::terraces::ContourFieldsParams;
use the_forge::world::terrain::TerrainWorld;

#[test]
fn test_nbt_roundtrip_and_bitpacking() {
    let root = CompoundBuilder::new()
        .insert("DataVersion", NbtTag::Int(3955))
        .insert("Name", NbtTag::String("The Forge".into()))
        .insert("Flag", NbtTag::Byte(1))
        .insert("Longs", NbtTag::LongArray(vec![1234567890123456, -42]))
        .insert(
            "List",
            NbtTag::List(vec![NbtTag::String("a".into()), NbtTag::String("b".into())]),
        )
        .build();

    let gz = write_nbt_gzip("Root", &root).expect("gzip encode");
    let (name, decoded) = read_nbt_auto(&gz).expect("gzip decode");
    assert_eq!(name, "Root");
    assert_eq!(decoded, root);

    let zl = write_nbt_zlib("", &root).expect("zlib encode");
    let (_, decoded2) = read_nbt_auto(&zl).expect("zlib decode");
    assert_eq!(decoded2, root);

    let hm = vec![128u32; 256];
    let packed = pack_non_spanning_longs(&hm, 9);
    assert_eq!(packed.len(), 37);
}

#[test]
fn test_flat_y64_auto_ocean_and_cubic_voxel_mesher() {
    let mut world = TerrainWorld::new_configured(
        64,
        64,
        TerrainPreset::FlatGrassY64,
        1,
        62.0,
        true,
        0,
    );
    assert!((world.height_at(16, 16) - 64.0).abs() < 0.01);
    assert_eq!(world.resolve_column(16, 16).surface_block, "minecraft:grass_block");

    // Lower a basin below sea level Y=62 -> Auto-Ocean fills with water & seabed!
    for z in 10..20 {
        for x in 10..20 {
            world.heights[z * world.width + x] = 52.0;
        }
    }
    world.recompute_all_cached();
    assert!((world.effective_water_level(15, 15) - 62.0).abs() < 0.01);

    let atlas = MinecraftTextureAtlas::new_builtin();
    let chunk_mesh = build_chunk_mesh(&world, &atlas, 0, 0);
    assert!(!chunk_mesh.opaque.is_empty(), "opaque cubic voxel faces expected");
    assert!(!chunk_mesh.water.is_empty(), "auto-ocean water faces expected");
}

#[test]
fn test_winding_mountain_path_and_automatic_bridge() {
    // Build a test world with a water channel on the left and a steep mountain on the right
    let mut world = TerrainWorld::new_configured(
        96,
        96,
        TerrainPreset::FlatGrassY64,
        1,
        62.0,
        true,
        0,
    );
    // River channel at x = 20..36 (below sea level 62 -> triggers automatic bridge!)
    for z in 0..96 {
        for x in 20..36 {
            world.heights[z * world.width + x] = 54.0;
        }
        // Steep mountain ramp at x = 50..85 (rises 35 blocks in 35 blocks -> triggers winding switchbacks!)
        for x in 50..85 {
            world.heights[z * world.width + x] = 64.0 + (x - 50) as f32 * 1.1;
        }
    }
    world.sync_active_to_base();
    world.recompute_all_cached();

    let mut draft = PathDraft::default();
    draft.spline.push(Vec3::new(10.0, 64.0, 48.0));
    draft.spline.push(Vec3::new(45.0, 64.0, 48.0));
    draft.spline.push(Vec3::new(82.0, 100.0, 48.0));
    let spine = compute_path_spine(&world, &draft);
    assert!(spine.iter().any(|n| n.is_bridge), "Expected automatic bridge over water channel");
    assert!(spine.iter().any(|n| n.is_switchback), "Expected automatic winding switchback up steep mountain");

    let placed = bake_path_to_world(&mut world, &draft);
    assert!(placed > 200, "Expected bridge pillars, deck, and winding path blocks");
    assert!(!world.voxel_edits.is_empty());
}

#[test]
fn test_obj_3d_model_voxelizer_blender_transform_and_edit_mode() {
    // Simple 3D pyramid OBJ
    let obj_text = r#"
v -1.0 0.0 -1.0 0.8 0.2 0.2
v  1.0 0.0 -1.0 0.8 0.2 0.2
v  1.0 0.0  1.0 0.8 0.2 0.2
v -1.0 0.0  1.0 0.8 0.2 0.2
v  0.0 2.0  0.0 0.9 0.8 0.1
f 1 2 3 4
f 1 2 5
f 2 3 5
f 3 4 5
f 4 1 5
"#;
    let tris = parse_obj_triangles(obj_text, &HashMap::new()).expect("parse OBJ");
    assert_eq!(tris.len(), 6);

    let voxel_obj = voxelize_triangles(
        &tris,
        VoxelizerOptions {
            target_size: 16,
            palette_filter: VoxelPaletteFilter::ConcreteAndWool,
            solid_fill: true,
        },
        "pyramid_model".into(),
        "Pyramid".into(),
        "unit_test.obj".into(),
    )
    .expect("voxelize OBJ");
    assert!(voxel_obj.voxels.len() > 120);

    let mut world = TerrainWorld::new(64, 64, TerrainPreset::FlatGrassY64, 1);
    let asset_id = world.register_object(voxel_obj);
    let uid = world
        .spawn_scene_object(&asset_id, Vec3::new(32.0, 65.0, 32.0))
        .expect("spawn SceneObject");

    // Apply Blender-style 3D rotation, scale, and block material remap
    {
        let sobj = world.selected_scene_object_mut().unwrap();
        sobj.rotation_deg = [10.0, 45.0, 0.0];
        sobj.scale = [1.5, 1.5, 1.5];
    }
    let transformed = world
        .selected_scene_object()
        .unwrap()
        .resolve_world_voxels(&world.objects);
    assert!(transformed.len() > 250);

    // Edit Mode: add and remove a voxel directly on the SceneObject
    let lib_clone = world.objects.clone();
    {
        let sobj = world.selected_scene_object_mut().unwrap();
        sobj.edit_set_voxel(&lib_clone, 0, 20, 0, "minecraft:gold_block".into());
        assert!(sobj.edit_remove_voxel(&lib_clone, 0, 20, 0));
    }

    let atlas = MinecraftTextureAtlas::new_builtin();
    let obj_mesh = build_objects_mesh(&world, &atlas);
    assert!(!obj_mesh.is_empty());

    // Bake into terrain
    assert!(world.bake_scene_object(uid));
    assert!(world.scene_objects.is_empty());
    assert!(!world.voxel_edits.is_empty());
}

#[test]
fn test_uv_textured_obj_model_voxelization() {
    use the_forge::assets::model_importer::import_3d_model_file;

    let dir = std::env::temp_dir().join(format!("the_forge_uv_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Create a 2-color skin texture: top half bright blue, bottom half bright red
    let mut img = image::RgbaImage::new(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            let px = if y < 4 {
                image::Rgba([30, 120, 220, 255])
            } else {
                image::Rgba([210, 30, 30, 255])
            };
            img.put_pixel(x, y, px);
        }
    }
    img.save(dir.join("skin.png")).unwrap();

    std::fs::write(
        dir.join("statue.mtl"),
        "newmtl SkinMat\nKd 1.0 1.0 1.0\nmap_Kd skin.png\n",
    )
    .unwrap();

    let obj = r#"
mtllib statue.mtl
usemtl SkinMat
v 0.0 0.0 0.0
v 2.0 0.0 0.0
v 2.0 4.0 0.0
v 0.0 4.0 0.0
vt 0.0 0.0
vt 1.0 0.0
vt 1.0 1.0
vt 0.0 1.0
f 1/1 2/2 3/3 4/4
"#;
    let obj_path = dir.join("statue.obj");
    std::fs::write(&obj_path, obj).unwrap();

    let model = import_3d_model_file(
        &obj_path,
        VoxelizerOptions {
            target_size: 16,
            palette_filter: VoxelPaletteFilter::ConcreteAndWool,
            solid_fill: false,
        },
    )
    .expect("import textured OBJ");

    let has_blue = model.voxels.iter().any(|v| v.block_id.contains("blue"));
    let has_red = model.voxels.iter().any(|v| v.block_id.contains("red"));
    assert!(has_blue, "Expected top UV region to sample blue blocks");
    assert!(has_red, "Expected bottom UV region to sample red blocks");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_playable_anvil_world_export_and_binary_validation() {
    let tmp = std::env::temp_dir().join(format!(
        "the_forge_test_anvil_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);

    let mut world = TerrainWorld::new(64, 64, TerrainPreset::AlpineMountains, 99);
    apply_hydraulic_erosion(
        &mut world.heights,
        world.width,
        world.depth,
        ErosionParams {
            droplets: 1500,
            ..Default::default()
        },
        None,
    );
    apply_thermal_erosion(&mut world.heights, world.width, world.depth, 3, 0.85, 0.25);
    world.recompute_all_cached();

    world.placed_objects.push(PlacedObject {
        object_id: "alpine_spruce".into(),
        x: 10.0,
        z: 10.0,
        rotation: 0,
        y_offset: -1,
    });
    world.spawn_scene_object("stone_watchtower", Vec3::new(24.0, 72.0, 24.0));

    let opts = ExportOptions {
        world_name: "UnitTestWorld".into(),
        version: MinecraftVersion::Java1211,
        creative_mode: true,
        allow_cheats: true,
        export_zip: false,
        bedrock_floor: true,
    };

    let report = export_anvil_world(&world, &tmp, &opts).expect("export anvil world");
    assert_eq!(report.chunks_written, 16);
    assert_eq!(report.regions_written, 1);
    assert!(report.placed_voxels > 100);

    let level_bytes = std::fs::read(tmp.join("level.dat")).expect("read level.dat");
    let (_, level_nbt) = read_nbt_auto(&level_bytes).expect("decode level.dat");
    let data = level_nbt
        .as_compound()
        .unwrap()
        .get("Data")
        .unwrap()
        .as_compound()
        .unwrap();
    assert_eq!(data.get("DataVersion").unwrap().as_int(), Some(3955));
    assert_eq!(data.get("LevelName").unwrap().as_str(), Some("UnitTestWorld"));
    assert_eq!(data.get("version").unwrap().as_int(), Some(19133));

    let mca_bytes = std::fs::read(tmp.join("region/r.0.0.mca")).expect("read r.0.0.mca");
    assert_eq!(mca_bytes.len() % 4096, 0);
    assert!(mca_bytes.len() >= 8192 + 4096);

    let mut cur = Cursor::new(&mca_bytes[33 * 4..33 * 4 + 4]);
    let loc = cur.read_u32::<BigEndian>().unwrap();
    let sector_offset = (loc >> 8) as usize;
    let sector_count = (loc & 0xFF) as usize;
    assert!(sector_offset >= 2);
    assert!(sector_count >= 1);

    let chunk_start = sector_offset * 4096;
    let mut len_cur = Cursor::new(&mca_bytes[chunk_start..chunk_start + 5]);
    let payload_len = len_cur.read_u32::<BigEndian>().unwrap() as usize;
    let compression_type = len_cur.read_u8().unwrap();
    assert_eq!(compression_type, 2);

    let zlib_slice = &mca_bytes[chunk_start + 5..chunk_start + 4 + payload_len];
    let (_, chunk_nbt) = read_nbt_auto(zlib_slice).expect("decode chunk NBT from .mca");
    let c = chunk_nbt.as_compound().unwrap();
    assert_eq!(c.get("Status").unwrap().as_str(), Some("minecraft:full"));
    assert_eq!(c.get("xPos").unwrap().as_int(), Some(1));
    assert_eq!(c.get("zPos").unwrap().as_int(), Some(1));
    assert_eq!(c.get("yPos").unwrap().as_int(), Some(-4));
    let sections = c.get("sections").unwrap().as_list().unwrap();
    assert_eq!(sections.len(), 24);

    let hm = c.get("Heightmaps").unwrap().as_compound().unwrap();
    assert_eq!(
        hm.get("MOTION_BLOCKING").unwrap().as_long_array().unwrap().len(),
        37
    );

    let zip_path = tmp.with_extension("zip");
    let mut zip_opts = opts.clone();
    zip_opts.export_zip = true;
    let zip_rep = export_anvil_world(&world, &zip_path, &zip_opts).expect("zip export");
    assert!(zip_rep.output_path.exists());

    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_file(&zip_path);
}

#[test]
fn test_sponge_schematic_export_and_reimport_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("the_forge_test_{}.schem", std::process::id()));
    let mut world = TerrainWorld::new(32, 32, TerrainPreset::VolcanicIsland, 7);
    world.spawn_scene_object("basalt_spire", Vec3::new(16.0, 75.0, 16.0));

    let (w, h, l) =
        export_sponge_schem(&world, &tmp, MinecraftVersion::Java1211, 32).expect("export .schem");
    assert_eq!(w, 32);
    assert_eq!(l, 32);
    assert!(h > 10);

    let bytes = std::fs::read(&tmp).expect("read .schem");
    let imported =
        parse_schematic_bytes(&bytes, "reimported", "Reimported Island", "unit test")
            .expect("re-parse .schem");
    assert!(imported.voxels.len() > 2000);
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn test_bo2_parser_and_dem_decoding_and_project_save_load() {
    let bo2_sample = r#"
[META]
version=2.0
[DATA]
0,0,0:17.1
0,0,1:17.1
0,0,2:18.1
1,0,2:18.1
-1,0,2:18.1
"#;
    let obj = parse_bo2_text(bo2_sample, "pine_bo2", "Pine BO2", "test").expect("parse bo2");
    assert_eq!(obj.voxels.len(), 5);
    assert_eq!(obj.voxels[0].block_id, "minecraft:spruce_log");
    assert!(obj.voxels[2].block_id.contains("spruce_leaves"));

    let mut img = image::RgbImage::new(2, 2);
    img.put_pixel(0, 0, image::Rgb([128, 100, 0]));
    img.put_pixel(1, 0, image::Rgb([130, 0, 0]));
    img.put_pixel(0, 1, image::Rgb([128, 0, 0]));
    img.put_pixel(1, 1, image::Rgb([128, 10, 128]));
    let mut png_bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .unwrap();
    let (dw, dh, elev) = decode_terrarium_png(&png_bytes).expect("decode terrarium");
    assert_eq!((dw, dh), (2, 2));
    assert!((elev[0] - 100.0).abs() < 0.01);
    assert!((elev[1] - 512.0).abs() < 0.01);
    assert!((elev[2] - 0.0).abs() < 0.01);
    assert!((elev[3] - 10.5).abs() < 0.01);

    let (tx, ty) = lat_lon_to_tile(35.3606, 138.7274, 11);
    assert!(tx > 1800 && ty > 700);

    assert_eq!(
        normalize_github_blob_url("https://github.com/org/repo/blob/main/trees/oak.schem"),
        "https://raw.githubusercontent.com/org/repo/main/trees/oak.schem"
    );

    let mut world = TerrainWorld::new(32, 32, TerrainPreset::FlatGrassY64, 1);
    world.push_undo_snapshot();
    world.heights[0] = 150.0;
    assert!(world.undo());
    assert!((world.heights[0] - 64.0).abs() < 0.01);
    assert!(world.redo());
    assert!((world.heights[0] - 150.0).abs() < 0.01);

    let proj_path =
        std::env::temp_dir().join(format!("the_forge_test_{}.forge", std::process::id()));
    world.save_project(&proj_path).expect("save .forge");
    let loaded = TerrainWorld::load_project(&proj_path).expect("load .forge");
    assert_eq!(loaded.width, 32);
    assert!((loaded.heights[0] - 150.0).abs() < 0.01);
    let _ = std::fs::remove_file(&proj_path);
}

#[test]
fn test_tension_spline_and_segment_insertion() {
    let mut curve = SplineCurve::default();
    curve.push(Vec3::new(0.0, 64.0, 0.0));
    curve.push(Vec3::new(20.0, 64.0, 20.0));
    curve.push(Vec3::new(40.0, 64.0, 0.0));

    let loose_mid = curve.eval_segment(0, 0.5);
    curve.points[1].tension = 0.85;
    let tight_mid = curve.eval_segment(0, 0.5);
    assert!(
        (loose_mid - tight_mid).length() > 0.5,
        "Expected tension adjustment to visibly alter curve sharpness"
    );

    let new_idx = curve.insert_after(0, Vec3::new(10.0, 64.0, 25.0));
    assert_eq!(new_idx, 1);
    assert_eq!(curve.len(), 4);
    let samples = curve.sample_uniform(1.5);
    assert!(samples.len() >= 20);
}

#[test]
fn test_non_destructive_layers_river_path_and_auto_polish() {
    let mut world = TerrainWorld::new_configured(
        64,
        64,
        TerrainPreset::FlatGrassY64,
        7,
        62.0,
        true,
        0,
    );
    // Add a gentle hill on the right half so paths generate stairs/slabs and rivers flow downhill
    for z in 0..64 {
        for x in 0..64 {
            let h = 64.0 + (x as f32 * 0.22);
            world.base_heights[z * 64 + x] = h;
        }
    }
    world.recompose_layers();
    let baseline_heights = world.heights.clone();

    // 1. Add Spline-Carved River flowing downhill from east (x=54) to west (x=10)
    let mut river = RiverLayerParams::default();
    river.width = 8.0;
    river.depth = 5.0;
    river.bank_feather = 5.0;
    river.spline.push(Vec3::new(54.0, 76.0, 12.0));
    river.spline.push(Vec3::new(32.0, 71.0, 32.0));
    river.spline.push(Vec3::new(10.0, 66.0, 52.0));
    let river_uid = world.add_layer("Mountain River", LayerKind::SplineRiver(river), 42);

    // Verify channel carved below baseline, water filled, and river biome applied
    let center_idx = world.idx(32, 32);
    assert!(
        world.heights[center_idx] < baseline_heights[center_idx] - 2.5,
        "Expected river channel carved deep at center"
    );
    assert!(
        world.water_levels[center_idx] > world.heights[center_idx],
        "Expected river water level above carved riverbed"
    );

    // 2. Add Path & Bridge crossing the carved river with Stepping Stones, Stairs/Slabs, & Props
    let mut path = PathDraft::default();
    path.width = 3;
    path.bridge_style = BridgeStyle::SteppingStones;
    path.use_stairs_and_slabs = true;
    path.add_props = true;
    path.prop_seed = 101;
    path.spline.push(Vec3::new(12.0, 66.0, 12.0));
    path.spline.push(Vec3::new(32.0, 71.0, 32.0));
    path.spline.push(Vec3::new(54.0, 76.0, 52.0));

    let eval_a = evaluate_path(&world, &path);
    assert!(!eval_a.ghost_preview.is_empty(), "Expected live 3D ghost preview voxels");
    assert!(
        eval_a.voxel_edits.values().any(|b| b.contains("stairs") || b.contains("slab")),
        "Expected directional stairs or slabs on sloped path"
    );

    // Verify Shuffle changes prop placement deterministically
    let mut path_shuffled = path.clone();
    path_shuffled.prop_seed = 99999;
    let eval_b = evaluate_path(&world, &path_shuffled);
    assert_ne!(eval_a.voxel_edits, eval_b.voxel_edits, "Expected Shuffle seed to vary roadside props/weathering");

    // Also verify GardenBridge evaluates cleanly
    let mut garden_path = path.clone();
    garden_path.bridge_style = BridgeStyle::GardenBridge;
    assert!(!evaluate_path(&world, &garden_path).voxel_edits.is_empty());

    let path_uid = world.add_layer("Valley Trail", LayerKind::SplinePath(path), 101);
    assert!(!world.voxel_edits.is_empty());

    // 3. Add Auto-Polish layer (scatters rocks & foliage non-destructively)
    let polish_uid = world.add_layer(
        "Auto-Polish",
        LayerKind::AutoPolish(AutoPolishParams::default()),
        777,
    );
    assert!(!world.placed_objects.is_empty(), "Expected Auto-Polish to scatter natural foliage");

    // 4. Non-destructive toggle test: disabling all layers restores EXACT base terrain!
    world.toggle_layer(river_uid);
    world.toggle_layer(path_uid);
    world.toggle_layer(polish_uid);
    for i in 0..baseline_heights.len() {
        assert!(
            (world.heights[i] - baseline_heights[i]).abs() < 1e-4,
            "Disabling all layers must restore exact base heights"
        );
    }
    assert!(world.voxel_edits.is_empty());
    assert!(world.placed_objects.is_empty());

    // Re-enable all layers and verify `.forge` v3 save/load + Anvil export with stairs/slabs!
    world.toggle_layer(river_uid);
    world.toggle_layer(path_uid);
    world.toggle_layer(polish_uid);
    assert!(world.heights[center_idx] < baseline_heights[center_idx] - 2.5);

    let proj_path =
        std::env::temp_dir().join(format!("the_forge_layers_{}.forge", std::process::id()));
    world.save_project(&proj_path).expect("save v3 .forge");
    let loaded = TerrainWorld::load_project(&proj_path).expect("load v3 .forge");
    assert_eq!(loaded.layers.len(), 3);
    assert!(loaded.heights[center_idx] < baseline_heights[center_idx] - 2.5);
    let _ = std::fs::remove_file(&proj_path);

    let mca_dir =
        std::env::temp_dir().join(format!("the_forge_layers_mca_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&mca_dir);
    let rep = export_anvil_world(
        &loaded,
        &mca_dir,
        &ExportOptions {
            world_name: "LayerExportTest".into(),
            version: MinecraftVersion::Java1211,
            creative_mode: true,
            allow_cheats: true,
            export_zip: false,
            bedrock_floor: true,
        },
    )
    .expect("export world with river + stairs/slabs path + polish");
    assert_eq!(rep.chunks_written, 16);
    let _ = std::fs::remove_dir_all(&mca_dir);
}

#[test]
fn test_new_world_presets_alpine_valley_terraced_coastline_fantasy_highlands() {
    for preset in [
        TerrainPreset::AlpineValley,
        TerrainPreset::TerracedCoastline,
        TerrainPreset::FantasyHighlands,
    ] {
        let w = TerrainWorld::new_configured(
            64,
            64,
            preset,
            123,
            62.0,
            true,
            preset.recommended_biome(),
        );
        let min_h = w.heights.iter().copied().fold(f32::INFINITY, f32::min);
        let max_h = w.heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_h - min_h > 25.0,
            "Preset {:?} should produce rich vertical relief (got {:.1}..{:.1})",
            preset,
            min_h,
            max_h
        );
    }
}

#[test]
fn test_phase2_contour_fields_and_rice_terraces() {
    let mut world = TerrainWorld::new_configured(
        64,
        64,
        TerrainPreset::FlatGrassY64,
        19,
        62.0,
        true,
        0,
    );
    // Left half = gentle slope (wheat & flowers), right half = moderate hill (rice terraces!)
    for z in 0..64 {
        for x in 0..64 {
            let h = if x < 30 {
                65.0 + (x as f32) * 0.08
            } else {
                67.4 + ((x - 30) as f32) * 0.34
            };
            world.base_heights[z * 64 + x] = h;
        }
    }
    world.recompose_layers();
    let baseline = world.heights.clone();

    let params = ContourFieldsParams {
        rice_terraces_pct: 100.0,
        wheat_fields_pct: 80.0,
        flowers_pct: 75.0,
        step_height: 2.0,
        min_altitude: 63.0,
        max_altitude: 160.0,
    };
    let uid = world.add_layer("Fields & Terraces", LayerKind::ContourFields(params), 55);

    let has_terrace_water = world.voxel_edits.values().any(|b| b == "minecraft:water");
    let has_wheat = world.voxel_edits.values().any(|b| b.starts_with("minecraft:wheat"));
    let has_flowers = world
        .voxel_edits
        .values()
        .any(|b| matches!(b.as_str(), "minecraft:poppy" | "minecraft:dandelion" | "minecraft:cornflower" | "minecraft:oxeye_daisy" | "minecraft:azure_bluet"));

    assert!(has_terrace_water, "Expected stepped water-filled rice terrace basins");
    assert!(has_wheat, "Expected sweeping wheat crops on gentle slopes");
    assert!(has_flowers, "Expected meadow wildflowers on open grass");

    // Non-destructive toggle off restores exact baseline
    world.toggle_layer(uid);
    for i in 0..baseline.len() {
        assert!((world.heights[i] - baseline[i]).abs() < 1e-4);
    }
    assert!(world.voxel_edits.is_empty());
}

#[test]
fn test_phase2_3d_sdf_arches_overhangs_monoliths_outcrops() {
    let mut world = TerrainWorld::new_configured(
        80,
        80,
        TerrainPreset::FlatGrassY64,
        12,
        62.0,
        true,
        0,
    );

    let params = GeologicalLandformsParams {
        outcrops: 0.7,
        monoliths: 0.6,
        overhanging_cliffs: 0.8,
        natural_arches: 0.9,
        scale: 1.0,
    };
    world.add_layer("3D Landforms", LayerKind::GeologicalLandforms(params), 4242);

    assert!(
        world.voxel_edits.len() > 800,
        "Expected substantial 3D volumetric landform voxels, got {}",
        world.voxel_edits.len()
    );

    // Verify TRUE 3D geometry beyond a 2D heightmap: at least one column must have a solid rock voxel
    // suspended in the air with empty air space underneath it above the terrain floor!
    let mut overhang_columns = 0usize;
    for (&(vx, vy, vz), bid) in &world.voxel_edits {
        if bid == "minecraft:air" || bid == "minecraft:water" {
            continue;
        }
        let ground = world.height_at(vx as usize, vz as usize).round() as i32;
        if vy >= ground + 5 {
            // Check if there is at least 3 continuous open-air voxels directly below (vx, vy, vz)
            let mut air_below = 0;
            for cy in (ground + 1)..vy {
                let solid = world
                    .voxel_edits
                    .get(&(vx, cy, vz))
                    .is_some_and(|b| b != "minecraft:air" && b != "minecraft:water");
                if !solid {
                    air_below += 1;
                }
            }
            if air_below >= 3 {
                overhang_columns += 1;
            }
        }
    }
    assert!(
        overhang_columns >= 12,
        "Expected genuine 3D natural arches / overhanging cliffs with open air underneath (found {overhang_columns} columns)"
    );

    // Verify cubic voxel chunk mesher handles 3D overhangs + air carves cleanly
    let atlas = MinecraftTextureAtlas::new_builtin();
    let mut total_verts = 0usize;
    for cz in 0..5 {
        for cx in 0..5 {
            total_verts += build_chunk_mesh(&world, &atlas, cx, cz).opaque.len();
        }
    }
    assert!(total_verts > 0);
}

#[test]
fn test_phase2_parametric_site_pad_auto_y_and_feather() {
    let mut world = TerrainWorld::new_configured(
        64,
        64,
        TerrainPreset::FlatGrassY64,
        3,
        62.0,
        true,
        0,
    );
    // Create a sloped hill: y = 64 + x * 0.5
    for z in 0..64 {
        for x in 0..64 {
            world.base_heights[z * 64 + x] = 64.0 + x as f32 * 0.5;
        }
    }
    world.recompose_layers();

    let pad = SitePadParams {
        shape: PadShape::Square,
        center_x: 32.0,
        center_z: 32.0,
        radius: 8.0,
        feather: 8.0,
        auto_y: true,
        target_y: 0.0,
        surface_block: Some("minecraft:dirt_path".to_string()),
    };

    let auto_y = compute_auto_pad_y(&world, &pad);
    assert!(
        (auto_y - 80.0).abs() <= 2.0,
        "Expected Auto-Y to snap near local hillside median Y=80, got {auto_y}"
    );
    let ghost = preview_site_pad_voxels(&world, &pad);
    assert!(!ghost.is_empty(), "Expected live 3D ghost preview voxels for site pad");

    world.add_layer("Build Pad", LayerKind::SitePad(pad), 1);

    // Every cell strictly inside the square pad must be flat at auto_y and painted!
    for z in 25..=39 {
        for x in 25..=39 {
            assert!(
                (world.height_at(x, z) - auto_y).abs() < 0.05,
                "Expected flat build plateau at ({x},{z})"
            );
            assert_eq!(
                world.painted_blocks[world.idx(x, z)].as_deref(),
                Some("minecraft:dirt_path")
            );
        }
    }
    // Cell halfway through the feather skirt must smoothly transition (between natural height and auto_y)
    let skirt_h = world.height_at(44, 32);
    let natural_h = 64.0 + 44.0 * 0.5; // 86.0
    assert!(
        skirt_h > auto_y + 0.5 && skirt_h < natural_h - 0.5,
        "Expected smooth feathered transition at skirt (got {skirt_h}, auto_y={auto_y}, natural={natural_h})"
    );
    // Cell outside radius + feather must remain completely untouched
    assert!((world.height_at(54, 32) - (64.0 + 54.0 * 0.5)).abs() < 0.01);
}

#[test]
fn test_phase3_bp_blueprint_parser_categories_and_grove_scatter() {
    // 1. Parse JSON `.bp` birch tree blueprint & verify centering, height readout, and Birch auto-classification
    let bp_json = r#"{
        "name": "Tall Meadow Birch",
        "palette": ["minecraft:birch_log", "minecraft:birch_leaves[persistent=true]"],
        "voxels": [
            [10, 5, 10, 0],
            [10, 6, 10, 0],
            [10, 7, 10, 0],
            [10, 8, 10, 0],
            [10, 9, 10, 0],
            [10, 10, 10, 1],
            [11, 9, 10, 1],
            [9, 9, 10, 1],
            [10, 9, 11, 1],
            [10, 9, 9, 1]
        ]
    }"#;
    let birch_obj = parse_bp_bytes(bp_json.as_bytes(), "bp_birch", "Fallback", "birch.bp")
        .expect("parse JSON .bp");
    assert_eq!(birch_obj.name, "Tall Meadow Birch");
    assert_eq!(birch_obj.height_blocks(), 6);
    assert_eq!(birch_obj.min_bounds[1], 0);
    assert_eq!(birch_obj.grove_category(), GroveCategory::Birch);

    // Round-trip via serialize_bp_json
    let reserialized = serialize_bp_json(&birch_obj).expect("serialize .bp json");
    let roundtrip = parse_bp_bytes(reserialized.as_bytes(), "bp_birch_2", "RT", "rt.bp")
        .expect("re-parse .bp");
    assert_eq!(roundtrip.voxels.len(), birch_obj.voxels.len());

    // 2. Parse binary gzipped NBT `.bp` structure (vanilla/blueprint palette + blocks list)
    let nbt_bp = CompoundBuilder::new()
        .insert(
            "palette",
            NbtTag::List(vec![
                CompoundBuilder::new()
                    .insert("Name", NbtTag::String("minecraft:spruce_log".into()))
                    .build(),
                CompoundBuilder::new()
                    .insert("Name", NbtTag::String("minecraft:spruce_leaves".into()))
                    .build(),
            ]),
        )
        .insert(
            "blocks",
            NbtTag::List(vec![
                CompoundBuilder::new()
                    .insert("state", NbtTag::Int(0))
                    .insert("pos", NbtTag::List(vec![NbtTag::Int(0), NbtTag::Int(0), NbtTag::Int(0)]))
                    .build(),
                CompoundBuilder::new()
                    .insert("state", NbtTag::Int(0))
                    .insert("pos", NbtTag::List(vec![NbtTag::Int(0), NbtTag::Int(1), NbtTag::Int(0)]))
                    .build(),
                CompoundBuilder::new()
                    .insert("state", NbtTag::Int(1))
                    .insert("pos", NbtTag::List(vec![NbtTag::Int(0), NbtTag::Int(2), NbtTag::Int(0)]))
                    .build(),
                CompoundBuilder::new()
                    .insert("state", NbtTag::Int(1))
                    .insert("pos", NbtTag::List(vec![NbtTag::Int(1), NbtTag::Int(2), NbtTag::Int(0)]))
                    .build(),
                CompoundBuilder::new()
                    .insert("state", NbtTag::Int(1))
                    .insert("pos", NbtTag::List(vec![NbtTag::Int(-1), NbtTag::Int(2), NbtTag::Int(0)]))
                    .build(),
            ]),
        )
        .build();
    let gz_bytes = write_nbt_gzip("", &nbt_bp).expect("gzip nbt .bp");
    let spruce_bp = parse_bp_bytes(&gz_bytes, "bp_spruce", "Custom Pine", "pine.bp")
        .expect("parse gzipped NBT .bp");
    assert_eq!(spruce_bp.voxels.len(), 5);
    assert_eq!(spruce_bp.height_blocks(), 3);
    assert_eq!(spruce_bp.grove_category(), GroveCategory::Spruce);

    // 3. Test Procedural Grove Scatter layer respecting ocean waterline & steep cliffs!
    let mut world = TerrainWorld::new_configured(
        64,
        64,
        TerrainPreset::FlatGrassY64,
        9,
        62.0,
        true,
        0,
    );
    // Flood left third (x < 20) as deep ocean, and raise sheer cliff on right edge (x > 52)
    for z in 0..64 {
        for x in 0..20 {
            world.base_heights[z * 64 + x] = 54.0;
        }
        for x in 53..64 {
            world.base_heights[z * 64 + x] = 64.0 + (x - 52) as f32 * 3.5;
        }
    }
    world.recompose_layers();
    let bp_id = world.register_object(birch_obj);

    let grove_params = GroveScatterParams {
        category: GroveCategory::Birch,
        asset_ids: vec![bp_id.clone()],
        density: 0.85,
        min_spacing: 5.0,
        max_slope: 22.0,
        min_altitude: 63.0,
        max_altitude: 150.0,
        cluster_patchiness: 0.2,
        y_sink: -1,
    };
    let uid = world.add_layer("Birch Grove", LayerKind::GroveScatter(grove_params), 808);
    assert!(
        !world.placed_objects.is_empty(),
        "Expected procedural Birch Grove to scatter trees on dry flat land"
    );
    for inst in &world.placed_objects {
        assert_eq!(inst.object_id, bp_id);
        let ix = inst.x.round() as usize;
        let iz = inst.z.round() as usize;
        assert!(
            world.height_at(ix, iz) > world.sea_level,
            "Grove tree must not spawn underwater"
        );
        assert!(
            world.slopes_deg[world.idx(ix, iz)] <= 22.5,
            "Grove tree must respect max_slope"
        );
    }

    // Non-destructive toggle off removes all scattered grove trees cleanly
    world.toggle_layer(uid);
    assert!(world.placed_objects.is_empty());
}

#[test]
fn test_phase4_architectural_massing_medieval_solver_and_anvil_export() {
    let mut world = TerrainWorld::new_configured(
        64,
        64,
        TerrainPreset::FlatGrassY64,
        14,
        62.0,
        true,
        0,
    );
    // Gentle slope so grounded foundation plinths are tested too!
    for z in 0..64 {
        for x in 0..64 {
            world.base_heights[z * 64 + x] = 64.0 + (x as f32 - 32.0) * 0.15;
        }
    }
    world.recompose_layers();

    // Paint a multi-volume Medieval building: Ground Floor + Stacked 2nd Floor + Covered Porch + Entrance Stairs + Watch Tower
    let mut draft = MassingBrushDraft::default();
    let y0 = compute_massing_snap_y(&world, &draft, 32, 32);
    draft.params.volumes.push(MassingVolume::from_center_bottom(
        MassingRole::Floor,
        32,
        y0,
        32,
        [9, 5, 7],
        FacingDir::South,
    ));

    // Auto-Y stacking should snap directly onto the top of the ground floor!
    let y1 = compute_massing_snap_y(&world, &draft, 32, 32);
    assert_eq!(y1, y0 + 5, "Expected Auto-Y to stack 2nd floor directly atop ground floor");
    draft.params.volumes.push(MassingVolume::from_center_bottom(
        MassingRole::Floor,
        32,
        y1,
        32,
        [9, 5, 7],
        FacingDir::South,
    ));
    // Porch in front (south)
    draft.params.volumes.push(MassingVolume::from_center_bottom(
        MassingRole::Porch,
        32,
        y0,
        38,
        [7, 4, 4],
        FacingDir::South,
    ));
    // Entrance stairs leading up
    draft.params.volumes.push(MassingVolume::from_center_bottom(
        MassingRole::Stairs,
        32,
        y0,
        42,
        [5, 3, 4],
        FacingDir::North,
    ));
    // Side watchtower
    draft.params.volumes.push(MassingVolume::from_center_bottom(
        MassingRole::Tower,
        24,
        y0,
        32,
        [7, 11, 7],
        FacingDir::West,
    ));

    // Verify live translucent ghost preview works
    let ghost = preview_massing_voxels(&world, &draft, Some((32, 32)));
    assert!(ghost.len() > 200, "Expected rich live 3D ghost preview voxels");

    // Solve Medieval style details directly and check architectural features!
    let solved = solve_massing_voxels(&world, &draft.params, 404);
    assert!(solved.len() > 600, "Expected detailed multi-volume medieval building");

    let has_plinth = solved.values().any(|b| b == "minecraft:cobblestone" || b == "minecraft:stone_bricks");
    let has_timber = solved.values().any(|b| b == "minecraft:dark_oak_log");
    let has_plaster = solved.values().any(|b| b == "minecraft:white_terracotta" || b == "minecraft:calcite");
    let has_windows = solved.values().any(|b| b == "minecraft:glass_pane");
    let has_shutters = solved.values().any(|b| b.contains("spruce_trapdoor"));
    let has_roof_overhang = solved.iter().any(|(&(x, y, _), b)| {
        y > y1 + 4 && x < 28 && b.contains("stairs")
    });
    let has_door = solved.values().any(|b| b.contains("oak_door"));
    let has_lantern = solved.values().any(|b| b == "minecraft:lantern");
    let has_chimney = solved.values().any(|b| b == "minecraft:bricks");

    assert!(has_plinth, "Expected grounded stone plinth");
    assert!(has_timber, "Expected dark oak timber framing");
    assert!(has_plaster, "Expected half-timbered plaster walls");
    assert!(has_windows, "Expected framed glass windows");
    assert!(has_shutters, "Expected wooden shutters on windows");
    assert!(has_roof_overhang, "Expected overhanging pitched stair roof");
    assert!(has_door, "Expected front entrance doorway");
    assert!(has_lantern, "Expected warm medieval lanterns");
    assert!(has_chimney, "Expected brick chimney");

    // Verify alternate styles (AlpineTimber & StoneKeep) solve cleanly too
    for style in [BuildingStyle::AlpineTimber, BuildingStyle::StoneKeep] {
        let mut alt = draft.params.clone();
        alt.style = style;
        assert!(solve_massing_voxels(&world, &alt, 404).len() > 500);
    }

    // Add as a non-destructive WorldLayer, mesh chunks, export to Anvil `.mca`, and test Convert to Editable 3D Object!
    let layer_params: MassingLayerParams = draft.params.clone();
    let uid = world.add_layer(
        "Medieval Tavern",
        LayerKind::ArchitecturalMassing(layer_params.clone()),
        404,
    );
    assert!(!world.voxel_edits.is_empty());

    let atlas = MinecraftTextureAtlas::new_builtin();
    let mesh = build_chunk_mesh(&world, &atlas, 2, 2);
    assert!(!mesh.opaque.is_empty(), "Expected textured voxel chunk mesh for medieval building");

    let mca_dir = std::env::temp_dir().join(format!("the_forge_massing_mca_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&mca_dir);
    let rep = export_anvil_world(
        &world,
        &mca_dir,
        &ExportOptions {
            world_name: "MedievalMassingTest".into(),
            version: MinecraftVersion::Java1211,
            creative_mode: true,
            allow_cheats: true,
            export_zip: false,
            bedrock_floor: true,
        },
    )
    .expect("export medieval massing world to Anvil .mca");
    assert_eq!(rep.chunks_written, 16);
    assert!(rep.placed_voxels > 500);
    let _ = std::fs::remove_dir_all(&mca_dir);

    // Non-destructive toggle off removes the building cleanly
    world.toggle_layer(uid);
    assert!(world.voxel_edits.is_empty());

    // Convert to Editable 3D Object for Blender Tab Edit Mode
    let (vobj, anchor) =
        convert_massing_to_voxel_object(&world, &layer_params, "tavern_obj", "Medieval Tavern", 404)
            .expect("convert massing to VoxelObject");
    assert!(vobj.voxels.len() > 500);
    assert!(anchor[1] >= 60.0);
}

#[test]
fn test_world_size_pow2_slider_and_scaled_streaming_anvil_export() {
    use the_forge::world::terrain::{
        snap_world_size_pow2, world_grid_and_scale, MAX_LIVE_GRID_SIZE, MAX_WORLD_SIZE,
        MIN_WORLD_SIZE,
    };

    // 1. Power-of-two snapping across full 128 ..= 32,768 range
    assert_eq!(snap_world_size_pow2(0), MIN_WORLD_SIZE);
    assert_eq!(snap_world_size_pow2(100), 128);
    assert_eq!(snap_world_size_pow2(128), 128);
    assert_eq!(snap_world_size_pow2(200), 256);
    assert_eq!(snap_world_size_pow2(256), 256);
    assert_eq!(snap_world_size_pow2(300), 256);
    assert_eq!(snap_world_size_pow2(512), 512);
    assert_eq!(snap_world_size_pow2(768), 1024);
    assert_eq!(snap_world_size_pow2(1000), 1024);
    assert_eq!(snap_world_size_pow2(1024), 1024);
    assert_eq!(snap_world_size_pow2(3000), 2048);
    assert_eq!(snap_world_size_pow2(3500), 4096);
    assert_eq!(snap_world_size_pow2(4096), 4096);
    assert_eq!(snap_world_size_pow2(15_000), 16_384);
    assert_eq!(snap_world_size_pow2(30_000), 32_768);
    assert_eq!(snap_world_size_pow2(32_768), MAX_WORLD_SIZE);
    assert_eq!(snap_world_size_pow2(50_000), MAX_WORLD_SIZE);

    assert_eq!(world_grid_and_scale(256), (256, 1));
    assert_eq!(world_grid_and_scale(512), (512, 1));
    assert_eq!(world_grid_and_scale(1024), (MAX_LIVE_GRID_SIZE, 2));
    assert_eq!(world_grid_and_scale(4096), (MAX_LIVE_GRID_SIZE, 8));
    assert_eq!(world_grid_and_scale(30_000), (MAX_LIVE_GRID_SIZE, 64));

    // 2. Creating a ~30k×30k world snaps to 32,768×32,768 on a fast 512×512 live canvas (scale 64×)
    let big_world =
        TerrainWorld::new_sized(30_000, TerrainPreset::FlatGrassY64, 7, 62.0, true, 0);
    assert_eq!(big_world.width, 512);
    assert_eq!(big_world.depth, 512);
    assert_eq!(big_world.world_scale, 64);
    assert_eq!(big_world.world_block_width(), 32_768);
    assert_eq!(big_world.world_block_depth(), 32_768);

    // Save/load `.forge` preserves `world_scale`
    let proj_path =
        std::env::temp_dir().join(format!("the_forge_32k_{}.forge", std::process::id()));
    big_world.save_project(&proj_path).expect("save 32k .forge");
    let loaded = TerrainWorld::load_project(&proj_path).expect("load 32k .forge");
    assert_eq!(loaded.world_scale, 64);
    assert_eq!(loaded.world_block_width(), 32_768);
    assert_eq!(loaded.world_block_depth(), 32_768);
    let _ = std::fs::remove_file(&proj_path);

    // 3. Streaming multi-region Anvil export for a scaled world (48×48 live @ 12× = 576×576 blocks = 36×36 chunks = 2×2 regions)
    let mut scaled_world = TerrainWorld::new_configured(
        48,
        48,
        TerrainPreset::AlpineValley,
        99,
        62.0,
        true,
        0,
    );
    scaled_world.world_scale = 12;
    scaled_world
        .voxel_edits
        .insert((10, 90, 10), "minecraft:stone_bricks".to_string());

    let mca_dir =
        std::env::temp_dir().join(format!("the_forge_scaled_mca_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&mca_dir);
    let rep = export_anvil_world(
        &scaled_world,
        &mca_dir,
        &ExportOptions {
            world_name: "ScaledMultiRegion".into(),
            version: MinecraftVersion::Java1211,
            creative_mode: true,
            allow_cheats: true,
            export_zip: false,
            bedrock_floor: true,
        },
    )
    .expect("export scaled multi-region Anvil world");

    assert_eq!(rep.chunks_written, 36 * 36);
    assert_eq!(rep.regions_written, 4);
    assert!(mca_dir.join("level.dat").exists());
    for rz in 0..2 {
        for rx in 0..2 {
            let p = mca_dir.join(format!("region/r.{rx}.{rz}.mca"));
            assert!(p.exists(), "Missing streamed region file {}", p.display());
            assert!(
                std::fs::metadata(&p).unwrap().len() >= 8192,
                "Region file {} unexpectedly small",
                p.display()
            );
        }
    }
    let _ = std::fs::remove_dir_all(&mca_dir);
}

#[test]
fn test_custom_minecraft_resource_pack_zip_folder_and_progress_export() {
    use image::{ImageBuffer, Rgba};
    use std::io::Write;
    use the_forge::export::anvil::export_anvil_world_with_progress;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    let pid = std::process::id();
    let pack_dir = std::env::temp_dir().join(format!("the_forge_mc_pack_{pid}"));
    let block_dir = pack_dir.join("assets/minecraft/textures/block");
    let _ = std::fs::remove_dir_all(&pack_dir);
    std::fs::create_dir_all(&block_dir).expect("create temp resource pack folder");

    // Create a distinctive bright-magenta 16x16 PNG for `stone.png` and emerald-green for `oak_planks.png`
    let mut stone_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(16, 16);
    for p in stone_img.pixels_mut() {
        *p = Rgba([220, 40, 190, 255]);
    }
    let stone_path = block_dir.join("stone.png");
    stone_img.save(&stone_path).expect("save custom stone.png");

    let mut planks_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(16, 16);
    for p in planks_img.pixels_mut() {
        *p = Rgba([40, 210, 120, 255]);
    }
    let planks_path = block_dir.join("oak_planks.png");
    planks_img.save(&planks_path).expect("save custom oak_planks.png");

    // 1. Load unzipped Minecraft resource pack folder directly
    let mut atlas = MinecraftTextureAtlas::new_builtin();
    let builtin_stone = atlas.extract_tile_rgba("stone").expect("extract builtin stone");
    assert_eq!(builtin_stone.len(), 16 * 16 * 4);

    let loaded_dir = atlas
        .load_resource_pack(&pack_dir)
        .expect("load unzipped resource pack folder");
    assert_eq!(loaded_dir, 2);
    let custom_stone = atlas.extract_tile_rgba("stone").expect("extract custom stone");
    assert_eq!(&custom_stone[0..4], &[220, 40, 190, 255]);

    // 2. Reset back to built-in restores original stone pixels cleanly
    atlas.reset_to_builtin();
    let restored_stone = atlas.extract_tile_rgba("stone").expect("extract restored stone");
    assert_eq!(restored_stone, builtin_stone);

    // 3. Load nested-subfolder `.zip` Minecraft resource pack (`MyCustomPack/assets/minecraft/textures/block/stone.png`)
    let zip_path = std::env::temp_dir().join(format!("the_forge_nested_pack_{pid}.zip"));
    {
        let file = std::fs::File::create(&zip_path).expect("create pack zip");
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file("MyCustomPack/assets/minecraft/textures/block/stone.png", opts)
            .expect("zip start stone.png");
        zip.write_all(&std::fs::read(&stone_path).unwrap())
            .expect("zip write stone.png");
        zip.finish().expect("zip finish");
    }
    let loaded_zip = atlas
        .load_resource_pack(&zip_path)
        .expect("load nested-folder resource pack zip");
    assert_eq!(loaded_zip, 1);
    let zip_stone = atlas.extract_tile_rgba("stone").expect("extract zip stone");
    assert_eq!(&zip_stone[0..4], &[220, 40, 190, 255]);

    let _ = std::fs::remove_dir_all(&pack_dir);
    let _ = std::fs::remove_file(&zip_path);

    // 4. Verify progress-reporting Anvil export reports monotonic progress up to 1.0 for loading screen
    let world = TerrainWorld::new_configured(32, 32, TerrainPreset::FlatGrassY64, 5, 62.0, true, 0);
    let out_dir = std::env::temp_dir().join(format!("the_forge_prog_export_{pid}"));
    let _ = std::fs::remove_dir_all(&out_dir);
    let mut progress_steps: Vec<f32> = Vec::new();
    let rep = export_anvil_world_with_progress(
        &world,
        &out_dir,
        &ExportOptions {
            world_name: "ProgressTest".into(),
            version: MinecraftVersion::Java1211,
            creative_mode: true,
            allow_cheats: true,
            export_zip: false,
            bedrock_floor: true,
        },
        |frac, _| progress_steps.push(frac),
    )
    .expect("progress-reporting anvil export");
    assert_eq!(rep.chunks_written, 4);
    assert!(progress_steps.len() >= 2);
    assert!((*progress_steps.last().unwrap() - 1.0).abs() < 1e-4);
    let _ = std::fs::remove_dir_all(&out_dir);
}


