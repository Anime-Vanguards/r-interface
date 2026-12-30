use crate::{assets::AssetStore, render::{DrawPreparer, packet::{RenderPacket, MAX_TEXTURE_SIDE}}, scene::SceneStore};
use serde_json::{Value, json};

/// A whole turn (`turned`: AbsoluteRotation 360, its matrix a translation's) is drawn as a turned quad, a pixel centre on
/// its left or top edge in, on its right or bottom edge out, where an unturned frame's edges round half up (sim client
/// 0.747, fixtures/rotation-probe-whole.luau at 1.5x: a frame at 184.5 px starts at 184, an unturned one at 185)
#[test]
fn a_whole_turn_is_drawn_as_a_turned_quad() -> anyhow::Result<()> {
    let _slot = crate::test_gpu::slot();
    let mut gpu = pollster::block_on(super::super::gpu::GpuRenderer::headless())?;
    let assets = AssetStore::new(crate::native_dir().parent().unwrap(), true);
    // 5 + 10 GUI px at 1.5x: device 7.5 to 22.5 across, 4.5 to 13.5 down
    let mut lit = |turned: bool| -> anyhow::Result<[[bool; 2]; 2]> {
        let mut node = json!({"id":1,"rect":[5,3,10,6],"matrix":[1,0,0,1,0,0],"bg":{"color":[1,1,1],"transparency":0}});
        if turned {
            node["turned"] = json!(true);
        }
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":20,"height":12,"scale":1.5},"background":[0,0,0],"nodes":[node],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).map_err(anyhow::Error::msg)?;
        let packet = DrawPreparer::new().prepare(&scene, &assets)?;
        gpu.reset_scene_resources();
        gpu.render(&packet)?;
        let pixels = gpu.readback_rgba()?;
        let at = |x: usize, y: usize| pixels[(y * 30 + x) * 4] > 127;
        // [left tie column 7, right tie column 22] on row 8; [top tie row 4, bottom tie row 13] in column 12
        Ok([[at(7, 8), at(22, 8)], [at(12, 4), at(12, 13)]])
    };
    assert_eq!(lit(true)?, [[true, false], [true, false]]);
    assert_eq!(lit(false)?, [[false, true], [false, true]]);
    Ok(())
}
/// The alpha that the shader gives the pixel (x, y) of an outline's record: uber.frag.glsl's inOutline, whose functions
/// are called one by one, and its paint
fn outline_pixel(shader: &super::super::shader_eval::Shader, record: &[[f32; 4]], x: i64, y: i64) -> i64 {
    use super::super::shader_eval::Value as Arg;
    let whole = |v: [f64; 2]| Arg::Int(v.into_iter().map(|v| v as i32).collect());
    let [half_w, half_h, ..] = record[5];
    let [first, edges, ..] = record[6].map(|v| v as usize);
    let place = shader.call("toLocal", &[record[3].into(), record[4].into(), [x as f32 + 0.5, y as f32 + 0.5].into()]);
    let side = shader.float("outlineSide", &[place, [half_w, half_h].into(), record[6][2].into()]);
    let corner = |i: usize| {
        let two = record[first + i / 2];
        [two[i % 2 * 2] as f64, two[i % 2 * 2 + 1] as f64]
    };
    let centre = [x * 256 + 128, y * 256 + 128].map(|v| v as f64);
    let passed = (0..edges).filter(|&i| shader.call("edgeLeftOf", &[whole(corner(i)), whole(corner(i + 1)), whole(centre)]) == true.into());
    let inside = passed.count() % 2 == 1;
    assert!(side == 0. || inside == (side > 0.), "({x}, {y}): {side} by the box, {inside} by the edges");
    if inside { record[10][0] as i64 } else { 0 }
}
/// Studio's edge pixels (data/studio/shadow-turned.json): a turned UIShadow without blur has a hard edge, an Inset one
/// at its frame's box too, also on a half or a whole turn; one whose turn is cancelled is an unturned frame's
#[test]
fn a_turned_shadow_has_studios_edges() {
    let root = crate::native_dir().parent().unwrap();
    let file = std::fs::read_to_string(root.join("data/studio/shadow-turned.json")).unwrap();
    let recorded: Value = serde_json::from_str(&file).unwrap();
    let shader = &super::super::shader_eval::Shader::fragment();
    let mut wrong = Vec::new();
    for shape in recorded["shapes"].as_array().unwrap() {
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":1200,"height":800,"scale":recorded["scale"]},"nodes":[shape["node"]],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
        let packet = DrawPreparer::new().prepare(&scene, &AssetStore::new(root, true)).unwrap();
        // The one record: an outline the shader fills (kind 3, flag 64), a layer (kind 18) whose texels are the screen's
        // pixels, or a texture drawn through the turn
        let at = packet.passes[0].batches[0].record_offsets[0] as usize;
        let [left, top, right, bottom] = packet.texels[at].map(|v| v as i64);
        let drawn_at: Box<dyn Fn(i64, i64) -> i64> = if packet.texels[at + 2][0] == 3. && packet.texels[at + 5][3] == 64. {
            let record = packet.texels[at..].to_vec();
            Box::new(move |x, y| outline_pixel(shader, &record, x, y))
        } else {
            let (width, height, bytes) = r_interface_raster::render::whole(&packet.textures[0]);
            if packet.texels[at + 2][0] != 18. || [width as i64, height as i64] != [right - left, bottom - top] {
                wrong.push(format!("{}: not a layer of whole screen pixels, so its edges are soft", shape["shape"]));
                continue;
            }
            Box::new(move |x, y| bytes[((y - top) * (right - left) + x - left) as usize * 4 + 3] as i64)
        };
        let pixels = shape["pixels"].as_array().unwrap().iter().map(|pixel| [0, 1, 2].map(|i| pixel[i].as_i64().unwrap()));
        let off: Vec<_> = pixels
            .map(|[x, y, level]| {
                let held = (left..right).contains(&x) && (top..bottom).contains(&y);
                (x, y, if held { drawn_at(x, y) } else { 0 }, level)
            })
            .filter(|(_, _, drawn, level)| (drawn - level).abs() > 2)
            .collect();
        if !off.is_empty() {
            wrong.push(format!("{}: {} pixels (x, y, drawn, Studio's), the first {:?}", shape["shape"], off.len(), &off[..off.len().min(4)]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A turned CanvasGroup's UIGradient is made for the part that shows: one whose box on the screen is larger than a texture
/// can be is drawn, and one partly off a small screen has the pixels it has on a large one
#[test]
fn a_large_turned_groups_gradient_is_made_for_what_shows() -> anyhow::Result<()> {
    let _slot = crate::test_gpu::slot();
    let c = std::f64::consts::FRAC_1_SQRT_2;
    let scene = |viewport: [u32; 2], size: f64| -> anyhow::Result<RenderPacket> {
        // (about (100, 60), at 45 degrees)
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":viewport[0],"height":viewport[1],"scale":1},"background":[0,0,0],"nodes":[{
            "id":1,"rect":[100. - size / 2.,60. - size / 2.,size,size],"matrix":[c,c,-c,c,100. - c * 100. + c * 60.,60. - c * 100. - c * 60.],
            "group":{"transparency":0,"color":[1,1,1]},"bg":{"color":[1,1,1]},"gradient":{"color":[[0,1,0,0],[1,0,1,0]]},
        }],"layers":[{"draw":[{"group":1,"draw":[1]}]}],"fonts":[],"images":[]})).map_err(anyhow::Error::msg)?;
        DrawPreparer::new().prepare(&scene, &AssetStore::new(crate::native_dir().parent().unwrap(), true))
    };
    let large = scene([400, 200], 6000.)?;
    let sizes: Vec<_> = large.textures.iter().map(|t| (t.levels[0].width, t.levels[0].height)).collect();
    assert!(sizes.contains(&(400, 200)) && large.textures.iter().all(|t| t.levels.iter().all(|l| l.width <= MAX_TEXTURE_SIDE && l.height <= MAX_TEXTURE_SIDE)), "{sizes:?}");
    let mut gpu = pollster::block_on(super::super::gpu::GpuRenderer::headless())?;
    let mut pixels = |viewport: [u32; 2]| -> anyhow::Result<Vec<u8>> {
        gpu.reset_scene_resources();
        gpu.render(&scene(viewport, 300.)?)?;
        gpu.readback_rgba()
    };
    let (small, whole) = (pixels([200, 150])?, pixels([600, 500])?);
    for y in 0..150usize {
        for x in 0..200usize {
            let (a, b) = (&small[(y * 200 + x) * 4..][..4], &whole[(y * 600 + x) * 4..][..4]);
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1), "at {x}, {y}: {a:?}, on the large screen {b:?}");
        }
    }
    assert!(small.chunks_exact(4).any(|p| p[0] > 100) && small.chunks_exact(4).any(|p| p[1] > 100), "the gradient shows");
    Ok(())
}
