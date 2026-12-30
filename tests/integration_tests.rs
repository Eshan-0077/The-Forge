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
use the_forge::export::nbt::{
    pack_non_spanning_longs, read_nbt_auto, write_nbt_gzip, write_nbt_zlib, CompoundBuilder, NbtTag,
};
use the_forge::export::schem::{export_sponge_schem, parse_bo2_text, parse_schematic_bytes};
use the_forge::viewport::textures::MinecraftTextureAtlas;
use the_forge::viewport::voxel_mesher::{build_chunk_mesh, build_objects_mesh};
use the_forge::world::blocks::VoxelPaletteFilter;
use the_forge::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use the_forge::world::generators::TerrainPreset;
use the_forge::world::objects::PlacedObject;
use the_forge::world::paths::{bake_path_to_world, compute_path_spine, PathDraft};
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
    world.recompute_all_cached();

    let mut draft = PathDraft::default();
    draft.waypoints = vec![
        Vec3::new(10.0, 64.0, 48.0),
        Vec3::new(45.0, 64.0, 48.0),
        Vec3::new(82.0, 100.0, 48.0),
    ];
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
