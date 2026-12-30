use super::{GpuRenderer, HeadlessGpu};
use crate::render::packet::RenderPacket;
use anyhow::Result;

/// None without an adapter that gives a device: the test is skipped. A shader that doesn't build fails it
fn shapes_gpu() -> Result<Option<GpuRenderer>> {
    match pollster::block_on(HeadlessGpu::new()) {
        Ok(gpu) => GpuRenderer::from_headless(&gpu, false).map(Some),
        Err(error) => {
            eprintln!("skipped: no GPU ({error})");
            Ok(None)
        }
    }
}

/// Draws a packet, on the GPU or on the CPU (cpu.rs), and reads the frame back
type Draw<'a> = &'a mut dyn FnMut(&RenderPacket) -> Result<Vec<u8>>;

/// The RGBA bytes of a black 1200 x 1030 canvas at `scale` with `nodes` on it, the first one's image white
fn drawn_shape(draw_packet: Draw, scale: f64, nodes: &serde_json::Value) -> Result<Vec<u8>> {
    let node = &nodes[0];
    let draw = if node.get("group").is_some() { serde_json::json!([{"draw":[1, 2],"group":1}]) } else { serde_json::json!([1]) };
    let mut scene = crate::scene::SceneStore::default();
    scene.apply(&serde_json::json!({"viewport":{"width":1200,"height":1030,"scale":scale},"background":[0,0,0],"nodes":nodes,"layers":[{"draw":draw}],"fonts":[],"images":[]})).unwrap();
    let mut assets = crate::assets::AssetStore::new(crate::native_dir().parent().unwrap(), true);
    if let Some(uri) = node["image"]["uri"].as_str() {
        assets.deliver_white_image(uri, 64);
    }
    let packet = crate::render::DrawPreparer::new().prepare(&scene, &assets).unwrap();
    let rgba = draw_packet(&packet)?;
    assert_eq!(rgba.len(), packet.width as usize * packet.height as usize * 4);
    Ok(rgba)
}

/// Draws each shape of data/studio/`file` (its nodes, white on black) and compares the pixels Studio's picture has there
fn recorded_shapes(draw_packet: Draw, file: &str) -> Result<()> {
    // (R_INTERFACE_CORNER_BLOCKS=0 takes another slope than Studio's)
    if !super::super::coverage::corner_blocks_enabled() {
        return Ok(());
    }
    let root = crate::native_dir().parent().unwrap();
    let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("data/studio").join(file))?)?;
    let mut off = Vec::new();
    for shape in recorded["shapes"].as_array().unwrap() {
        let rgba = drawn_shape(draw_packet, recorded["scale"].as_f64().unwrap(), &shape["nodes"])?;
        let drawn = rgba.as_chunks::<4>().0;
        let wrong = shape["pixels"].as_array().unwrap().iter().filter(|pixel| {
            let [x, y, level] = [0, 1, 2].map(|i| pixel[i].as_i64().unwrap());
            (drawn[(y * 1500 + x) as usize][0] as i64 - level).abs() > 2
        });
        match wrong.count() {
            0 => {}
            count => off.push(format!("{}: {count}", shape["shape"])),
        }
    }
    assert!(off.is_empty(), "shapes with pixels more than 2 levels off: {off:?}");
    Ok(())
}

/// Turned images, CanvasGroups and frames whose UICorner's radii are all round, all 0, or one of them 0; 9-slices with pixel
/// centres on their parts' seams; and shapes too large for the shader's integer edge functions
#[test]
fn a_turned_shapes_corners_are_studios() -> Result<()> {
    let _slot = crate::test_gpu::slot();
    let Some(mut gpu) = shapes_gpu()? else { return Ok(()) };
    turned_corners(&mut |packet| {
        gpu.reset_scene_resources();
        gpu.render(packet)?;
        gpu.readback_rgba()
    })
}

/// Also the CPU's (cpu.rs)
pub(crate) fn turned_corners(draw_packet: Draw) -> Result<()> {
    recorded_shapes(draw_packet, "turned-corners.json")?;
    // A plain white UIGradient, whose fill the CPU rasterizes, leaves a turned frame's pixels as they are: where a 2 x 2 block lies
    // across two quarters, on the lines between them, and where a frame too large for those functions has a side through pixel
    // centres (its half sides 3000 and 50 px divided by the square root of 2, at 45 degrees)
    let small = [8f64.recip().atan().to_degrees(), 30., 45., 90., 101., 180., 200.].map(|turn| (turn, [7., 6.], [6., 1., 0., 5.]));
    let large = [[0.; 4], [10., 0., 10., 10.]].map(|radii| (45., [3000., 50.].map(|v| v * std::f64::consts::FRAC_1_SQRT_2), radii));
    for (turn, half, radii) in small.into_iter().chain(large) {
        let (s, c) = turn.to_radians().sin_cos();
        for [x, y] in [[600., 500.], [600.5, 500.5], [600.3, 500.8]] {
            let mut node = serde_json::json!({
                "id": 1, "rect": [x - half[0], y - half[1], 2. * half[0], 2. * half[1]], "matrix": [c, s, -s, c, x - c * x + s * y, y - s * x - c * y],
                "corner": radii, "bg": {"color": [1, 1, 1], "transparency": 0},
            });
            let plain: Vec<_> = drawn_shape(draw_packet, 1., &serde_json::json!([node]))?.iter().step_by(4).copied().collect();
            node["gradient"] = serde_json::json!({"color": [[0, 1, 1, 1], [1, 1, 1, 1]]});
            let shaded = drawn_shape(draw_packet, 1., &serde_json::json!([node]))?;
            let off = plain.iter().zip(shaded.iter().step_by(4)).filter(|(a, b)| a.abs_diff(**b) > 1).count();
            assert_eq!(off, 0, "pixels that the gradient changes: turned {turn} at {x}, {y}, corners {radii:?}");
            assert!(plain.contains(&255), "turned {turn} at {x}, {y}");
        }
    }
    Ok(())
}

/// Studio's edge pixels of white strokes on black, drawn whole: with a BorderOffset, around square, round and mixed corners,
/// and inside square frames, turned, see-through and under a UIGradient
#[test]
fn a_strokes_border_offset_is_studios() -> Result<()> {
    let _slot = crate::test_gpu::slot();
    let Some(mut gpu) = shapes_gpu()? else { return Ok(()) };
    offset_strokes(&mut |packet| {
        gpu.reset_scene_resources();
        gpu.render(packet)?;
        gpu.readback_rgba()
    })
}

/// Also the CPU's (cpu.rs)
pub(crate) fn offset_strokes(draw_packet: Draw) -> Result<()> {
    recorded_shapes(draw_packet, "stroke-border-offset.json")
}

/// Studio's edge pixels of the strokes of frames and CanvasGroups without a width, a height or both, by thickness, place, joins,
/// corner, turn and gradient, and by BorderOffset
#[test]
fn an_empty_objects_strokes_are_studios() -> Result<()> {
    let _slot = crate::test_gpu::slot();
    let Some(mut gpu) = shapes_gpu()? else { return Ok(()) };
    empty_strokes(&mut |packet| {
        gpu.reset_scene_resources();
        gpu.render(packet)?;
        gpu.readback_rgba()
    })
}

/// Also the CPU's (cpu.rs)
pub(crate) fn empty_strokes(draw_packet: Draw) -> Result<()> {
    recorded_shapes(draw_packet, "stroke-empty.json")?;
    recorded_shapes(draw_packet, "stroke-empty-offset.json")
}

/// Studio's edge pixels of unturned CanvasGroups and frames with a UICorner, at all four places in a 2 x 2 block of screen
/// pixels, some of them no whole number of pixels wide
#[test]
fn an_unturned_groups_corners_are_studios() -> Result<()> {
    let _slot = crate::test_gpu::slot();
    let Some(mut gpu) = shapes_gpu()? else { return Ok(()) };
    group_corners(&mut |packet| {
        gpu.reset_scene_resources();
        gpu.render(packet)?;
        gpu.readback_rgba()
    })
}

/// Also the CPU's (cpu.rs)
pub(crate) fn group_corners(draw_packet: Draw) -> Result<()> {
    recorded_shapes(draw_packet, "group-corners.json")
}
