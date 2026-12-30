#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use the_forge::export::anvil::{export_anvil_world, ExportOptions, MinecraftVersion};
use the_forge::export::schem::export_sponge_schem;
use the_forge::ui::app::TheForgeApp;
use the_forge::world::erosion::{apply_hydraulic_erosion, ErosionParams};
use the_forge::world::generators::TerrainPreset;
use the_forge::world::objects::PlacedObject;
use the_forge::world::terrain::TerrainWorld;

fn main() -> eframe::Result<()> {
    env_logger::init();

    // Optional CLI mode for headless batch generation & CI verification:
    //   the_forge --export-demo <output_dir>
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--export-demo" {
        let out_dir = PathBuf::from(&args[2]);
        let mut world = TerrainWorld::new(256, 256, TerrainPreset::AlpineMountains, 42);
        apply_hydraulic_erosion(
            &mut world.heights,
            world.width,
            world.depth,
            ErosionParams {
                droplets: 15_000,
                ..Default::default()
            },
            None,
        );
        world.recompute_all_cached();

        // Scatter a few sample trees & a watchtower
        for (idx, &(x, z)) in [(128.0, 128.0), (112.0, 120.0), (144.0, 136.0), (120.0, 148.0)]
            .iter()
            .enumerate()
        {
            world.placed_objects.push(PlacedObject {
                object_id: if idx == 0 {
                    "stone_watchtower".into()
                } else {
                    "alpine_spruce".into()
                },
                x,
                z,
                rotation: idx as u8 % 4,
                y_offset: -1,
            });
        }

        let opts = ExportOptions {
            world_name: "The_Forge_Demo_Alpine".into(),
            version: MinecraftVersion::Java1211,
            ..Default::default()
        };
        let rep = export_anvil_world(&world, &out_dir.join("The_Forge_Demo_Alpine"), &opts)
            .expect("Anvil export failed");
        let (sw, sh, sl) = export_sponge_schem(
            &world,
            &out_dir.join("The_Forge_Demo_Alpine.schem"),
            MinecraftVersion::Java1211,
            128,
        )
        .expect("Sponge .schem export failed");

        println!(
            "Exported Minecraft 1.21.1 world to {} ({} chunks, {} regions, {} object voxels, {} ms)",
            rep.output_path.display(),
            rep.chunks_written,
            rep.regions_written,
            rep.placed_voxels,
            rep.elapsed_ms
        );
        println!(
            "Exported Sponge Schematic ({sw}x{sh}x{sl}) to {}",
            out_dir.join("The_Forge_Demo_Alpine.schem").display()
        );
        return Ok(());
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("The Forge — 3D Minecraft Terrain & 1-Click Asset Studio")
            .with_inner_size([1520.0, 920.0])
            .with_min_inner_size([1024.0, 680.0]),
        depth_buffer: 24,
        multisampling: 4,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "The Forge",
        native_options,
        Box::new(|cc| Ok(Box::new(TheForgeApp::new(cc)))),
    )
}
