use serde_json::json;

/// Drawn on the GPU over a grey frame: a particle at Blend 0 covers the grey with its colour, one at Blend 1 adds its
/// colour to the grey, and both leave the grey around them as it was (a scene of a frame and an emitter's node)
#[test]
fn a_normal_particle_covers_and_an_additive_one_adds() -> anyhow::Result<()> {
    let _slot = crate::test_gpu::slot();
    use crate::{assets::{AssetStore, SavedManifest}, render::DrawPreparer, scene::SceneStore};
    let mut gpu = match pollster::block_on(super::super::gpu::GpuRenderer::headless()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("skipped: no GPU adapter ({error})");
            return Ok(());
        }
    };
    let directory = std::env::temp_dir().join(format!("r-interface-particles2d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir(&directory)?;
    image::RgbaImage::from_raw(8, 8, vec![255; 8 * 8 * 4]).unwrap().save(directory.join("white.png"))?;
    let mut draw = |blend: f64| -> anyhow::Result<Vec<u8>> {
        let emitter = json!({"id": 2, "parent": 1, "rect": [10, 10, 20, 20], "particles2d": {"texture": "rbxassetid://1", "blend": blend,
            "brightness": 1, "origin": [10, 10], "items": [[20, 20, 10, 10, 0, 0.4, 0.2, 0, 0, 0, 0, 0]]}});
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport": {"width": 40, "height": 40, "scale": 1}, "background": [0, 0, 0],
            "nodes": [{"id": 1, "rect": [0, 0, 40, 40], "bg": {"color": [0.5, 0.5, 0.5], "transparency": 0}}, emitter],
            "layers": [{"draw": [1, 2]}], "fonts": [], "images": ["rbxassetid://1"]})).map_err(anyhow::Error::msg)?;
        let mut assets = AssetStore::new(directory.join("no-node-helper-here"), true);
        let saved = SavedManifest { images: json!({"rbxassetid://1": {"src": "white.png"}}).as_object().unwrap().clone(), atlas: None };
        assert!(assets.load_saved_manifest(&scene, directory.join("scene.json"), saved));
        // The loader's thread can wait longer than any few seconds for its turn on a busy PC: the test counts
        // its own looks, and says so when the texture never came
        for _ in 0..3000 {
            if assets.pending_count() == 0 {
                break;
            }
            assets.poll_within(std::time::Duration::from_millis(20));
        }
        assert_eq!(assets.pending_count(), 0, "the particle's texture was not loaded");
        let packet = DrawPreparer::new().prepare(&scene, &assets)?;
        gpu.reset_scene_resources();
        gpu.render(&packet)?;
        gpu.readback_rgba()
    };
    let at = |pixels: &[u8], x: usize, y: usize| <[u8; 3]>::try_from(&pixels[(y * 40 + x) * 4..][..3]).unwrap();
    let normal = draw(0.0)?;
    let additive = draw(1.0)?;
    assert_eq!(at(&normal, 20, 20), [102, 51, 0]);
    assert_eq!(at(&additive, 20, 20), [230, 179, 128]);
    assert_eq!(at(&normal, 5, 5), [128, 128, 128]);
    assert_eq!(at(&additive, 35, 35), [128, 128, 128]);
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}
