use byteorder::{BigEndian, ReadBytesExt};
use std::io::Cursor;
use terraforge::assets::dem::{decode_terrarium_png, lat_lon_to_tile};
use terraforge::assets::web_hub::normalize_github_blob_url;
use terraforge::export::anvil::{export_anvil_world, ExportOptions, MinecraftVersion};
use terraforge::export::nbt::{
    pack_non_spanning_longs, read_nbt_auto, write_nbt_gzip, write_nbt_zlib, CompoundBuilder, NbtTag,
};
use terraforge::export::schem::{export_sponge_schem, parse_bo2_text, parse_schematic_bytes};
use terraforge::world::erosion::{apply_hydraulic_erosion, apply_thermal_erosion, ErosionParams};
use terraforge::world::generators::TerrainPreset;
use terraforge::world::objects::PlacedObject;
use terraforge::world::terrain::TerrainWorld;

#[test]
fn test_nbt_roundtrip_and_bitpacking() {
    let root = CompoundBuilder::new()
        .insert("DataVersion", NbtTag::Int(3955))
        .insert("Name", NbtTag::String("TerraForge".into()))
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

    // 256 heightmap entries at 9 bits -> 7 entries per 64-bit long -> ceil(256/7) = 37 longs
    let hm = vec![128u32; 256];
    let packed = pack_non_spanning_longs(&hm, 9);
    assert_eq!(packed.len(), 37);
}

#[test]
fn test_playable_anvil_world_export_and_binary_validation() {
    let tmp = std::env::temp_dir().join(format!(
        "terraforge_test_anvil_{}",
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

    // Place a 3D watchtower and tree inside chunk (1, 1)
    world.placed_objects.push(PlacedObject {
        object_id: "stone_watchtower".into(),
        x: 24.0,
        z: 24.0,
        rotation: 1,
        y_offset: -1,
    });
    world.placed_objects.push(PlacedObject {
        object_id: "alpine_spruce".into(),
        x: 10.0,
        z: 10.0,
        rotation: 0,
        y_offset: -1,
    });

    let opts = ExportOptions {
        world_name: "UnitTestWorld".into(),
        version: MinecraftVersion::Java1211,
        creative_mode: true,
        allow_cheats: true,
        export_zip: false,
        bedrock_floor: true,
    };

    let report = export_anvil_world(&world, &tmp, &opts).expect("export anvil world");
    assert_eq!(report.chunks_written, 16); // 64/16 * 64/16
    assert_eq!(report.regions_written, 1);
    assert!(report.placed_voxels > 100);

    // 1. Validate level.dat NBT structure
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

    // 2. Validate region/r.0.0.mca sector table and decode chunk (1, 1)
    let mca_bytes = std::fs::read(tmp.join("region/r.0.0.mca")).expect("read r.0.0.mca");
    assert_eq!(mca_bytes.len() % 4096, 0);
    assert!(mca_bytes.len() >= 8192 + 4096);

    // Chunk (1, 1) sits at location table index 1 + 1*32 = 33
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
    assert_eq!(compression_type, 2); // Zlib

    let zlib_slice = &mca_bytes[chunk_start + 5..chunk_start + 4 + payload_len];
    let (_, chunk_nbt) = read_nbt_auto(zlib_slice).expect("decode chunk NBT from .mca");
    let c = chunk_nbt.as_compound().unwrap();
    assert_eq!(c.get("Status").unwrap().as_str(), Some("minecraft:full"));
    assert_eq!(c.get("xPos").unwrap().as_int(), Some(1));
    assert_eq!(c.get("zPos").unwrap().as_int(), Some(1));
    assert_eq!(c.get("yPos").unwrap().as_int(), Some(-4));
    let sections = c.get("sections").unwrap().as_list().unwrap();
    assert_eq!(sections.len(), 24); // -64..320 = 24 sections

    let hm = c.get("Heightmaps").unwrap().as_compound().unwrap();
    assert_eq!(
        hm.get("MOTION_BLOCKING").unwrap().as_long_array().unwrap().len(),
        37
    );

    // 3. Also test ZIP world export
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
    let tmp = std::env::temp_dir().join(format!("terraforge_test_{}.schem", std::process::id()));
    let mut world = TerrainWorld::new(32, 32, TerrainPreset::VolcanicIsland, 7);
    world.placed_objects.push(PlacedObject {
        object_id: "basalt_spire".into(),
        x: 16.0,
        z: 16.0,
        rotation: 0,
        y_offset: 0,
    });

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

    // Verify Terrarium PNG decoding formula: (R*256 + G + B/256) - 32768
    let mut img = image::RgbImage::new(2, 2);
    // R=128, G=100, B=0 => (128*256 + 100) - 32768 = 100.0 meters!
    img.put_pixel(0, 0, image::Rgb([128, 100, 0]));
    img.put_pixel(1, 0, image::Rgb([130, 0, 0])); // 512.0 meters
    img.put_pixel(0, 1, image::Rgb([128, 0, 0])); // 0.0 meters
    img.put_pixel(1, 1, image::Rgb([128, 10, 128])); // 10.5 meters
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

    // Project save/load + Undo/Redo
    let mut world = TerrainWorld::new(32, 32, TerrainPreset::FlatCanvas, 1);
    world.push_undo_snapshot();
    world.heights[0] = 150.0;
    assert!(world.undo());
    assert!((world.heights[0] - 68.0).abs() < 0.01);
    assert!(world.redo());
    assert!((world.heights[0] - 150.0).abs() < 0.01);

    let proj_path = std::env::temp_dir().join(format!("terraforge_test_{}.tforge", std::process::id()));
    world.save_project(&proj_path).expect("save .tforge");
    let loaded = TerrainWorld::load_project(&proj_path).expect("load .tforge");
    assert_eq!(loaded.width, 32);
    assert!((loaded.heights[0] - 150.0).abs() < 0.01);
    let _ = std::fs::remove_file(&proj_path);
}
