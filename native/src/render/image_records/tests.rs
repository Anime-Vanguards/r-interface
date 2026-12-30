use serde_json::Value;
use r_interface_raster::render::fixtures::{golden_list, hash, snapped_packet, turned_packet};

#[test]
fn native_snapped_image_pixels_match_canonical_canvas() -> anyhow::Result<()> {
    let _slot = crate::test_gpu::slot();
    let source: Value =
        serde_json::from_str(include_str!("../../../tests/goldens/image-math.json"))?;
    let gold: Value = serde_json::from_str(include_str!(
        "../../../tests/goldens/snapped-image-records.json"
    ))?;
    let mut gpu = pollster::block_on(super::super::gpu::GpuRenderer::headless())?;
    // Local only: the hashes hold this machine's answers at texel-boundary ties, which another GPU or a
    // software rasterizer may round the other way (hardware_sampled_quads_submit_the_measured_geometry checks
    // the rest everywhere)
    let hardware = gpu.adapter_info().is_some_and(|info| {
        matches!(info.device_type, wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu)
    });
    if !hardware && std::env::var_os("R_INTERFACE_RECORD_GOLDEN_FIELDS").is_none() {
        eprintln!("skipped: the snapped-image pixel hashes need a hardware GPU (they record its rasterizer's ties)");
        return Ok(());
    }
    for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
        // Each fixture is a fresh CPU owner; reset GPU IDs so revisions cannot alias.
        gpu.reset_scene_resources();
        let packet = snapped_packet(c, &source);
        gpu.render(&packet)?;
        // Eleven Pixelated cases have a pixel centre on a texel boundary, where the rasterizer picks the
        // texel: their hashes are this GPU's (notes/gpu.md, "The one hardware-sampled path")
        let pixels = hash(&gpu.readback_rgba()?);
        if let Some(mut file) = golden_list() {
            use std::io::Write;
            writeln!(file, "p{index} \"{pixels}\"").unwrap();
            continue;
        }
        // (a rounded image's pixels have no recorded hash)
        if let Some(recorded) = c["pixelHash"].as_str() {
            assert_eq!(pixels, recorded, "snapped GPU pixels {index}");
        }
    }
    Ok(())
}

/// Runs all 300 hashed snapped-image pixel goldens through `CpuRenderer` without needing a
/// hardware GPU. All 225 non-Pixelated cases, all 49 non-tie Pixelated cases, and 16 of the 26
/// boundary-tie Pixelated cases (calibrated 20-bit fractional wrap, including case 312) match
/// the recorded hashes byte-for-byte. Only the 10 explicit hardware-IPA exact-boundary tie cases
/// (subset of the 11 GPU-rasterizer tie cases documented in `notes/images.md` where even WARP or
/// another GPU picks the opposite adjacent texel) may differ at tie pixels, and every non-tie
/// pixel in those 10 cases still matches the record's tap tables.
#[cfg(feature = "native")]
#[test]
fn cpu_snapped_image_pixels_match_canonical_canvas() -> anyhow::Result<()> {
    const HARDWARE_IPA_TIE_CASES: [usize; 10] = [40, 64, 112, 184, 200, 224, 280, 440, 472, 592];
    let source: Value =
        serde_json::from_str(include_str!("../../../tests/goldens/image-math.json"))?;
    let gold: Value = serde_json::from_str(include_str!(
        "../../../tests/goldens/snapped-image-records.json"
    ))?;
    let mut cpu = super::super::cpu::CpuRenderer::new(None);
    let (mut exact_nontie, mut exact_tie, mut ipa_tie_checked) = (0usize, 0usize, 0usize);
    for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
        let Some(recorded) = c["pixelHash"].as_str() else {
            continue;
        };
        cpu.reset_scene_resources();
        let packet = snapped_packet(c, &source);
        let src = &source["cases"][c["sourceCase"].as_u64().unwrap() as usize];
        let tex_wh = [src["width"].as_i64().unwrap(), src["height"].as_i64().unwrap()];
        // Classify onscreen pixels lying within 1/1000 texel of a hardware nearest-sampler boundary
        let mut tie_pixels = vec![false; 64 * 64];
        let mut has_tie = false;
        for batch in &packet.passes.last().unwrap().batches {
            for &offset in &batch.record_offsets {
                let start = offset as usize;
                let head = packet.texels[start + 2];
                if head[0] != 6.0 || head[1] <= 0.0 {
                    continue;
                }
                let at = start + head[1] as usize;
                let uv = packet.texels[at].map(f64::from);
                let quad = packet.texels[at + 1].map(f64::from);
                let level = packet.texels[start + 5][1] as i64;
                let tw = (tex_wh[0] >> level).max(1) as f64;
                let th = (tex_wh[1] >> level).max(1) as f64;
                for py in (quad[1].floor() as i64).max(0)..(quad[3].ceil() as i64).min(64) {
                    let fy = py as f64 + 0.5;
                    if fy < quad[1] || fy >= quad[3] {
                        continue;
                    }
                    for px in (quad[0].floor() as i64).max(0)..(quad[2].ceil() as i64).min(64) {
                        let fx = px as f64 + 0.5;
                        if fx < quad[0] || fx >= quad[2] {
                            continue;
                        }
                        let u = uv[0] + ((fx - quad[0]) / (quad[2] - quad[0])) * (uv[2] - uv[0]);
                        let v = uv[1] + ((fy - quad[1]) / (quad[3] - quad[1])) * (uv[3] - uv[1]);
                        if (u * tw - (u * tw).round()).abs() < 1e-3 || (v * th - (v * th).round()).abs() < 1e-3 {
                            tie_pixels[(py * 64 + px) as usize] = true;
                            has_tie = true;
                        }
                    }
                }
            }
        }
        cpu.render(&packet)?;
        let rgba = cpu.readback_rgba()?;
        let pixels = hash(&rgba);
        if !HARDWARE_IPA_TIE_CASES.contains(&index) {
            assert_eq!(pixels, recorded, "snapped CPU pixels {index}");
            if has_tie {
                exact_tie += 1;
            } else {
                exact_nontie += 1;
            }
        } else {
            assert!(has_tie, "case {index} listed as hardware IPA tie must have a boundary tie");
            ipa_tie_checked += 1;
            // Every non-tie pixel must match the tap-table path (head[1] = 0)
            let mut taps_packet = packet.clone();
            for pass in &taps_packet.passes {
                for batch in &pass.batches {
                    for &offset in &batch.record_offsets {
                        let start = offset as usize;
                        if taps_packet.texels[start + 2][0] == 6.0 {
                            taps_packet.texels[start + 2][1] = 0.0;
                        }
                    }
                }
            }
            let mut tap_cpu = super::super::cpu::CpuRenderer::new(None);
            tap_cpu.render(&taps_packet)?;
            let tap_rgba = tap_cpu.readback_rgba()?;
            for (px_idx, is_tie) in tie_pixels.iter().enumerate() {
                if !is_tie {
                    assert_eq!(
                        &rgba[px_idx * 4..px_idx * 4 + 4],
                        &tap_rgba[px_idx * 4..px_idx * 4 + 4],
                        "snapped CPU non-tie pixel mismatch in case {index} at ({}, {})",
                        px_idx % 64,
                        px_idx / 64
                    );
                }
            }
        }
    }
    assert_eq!(exact_nontie, 274, "all 225 non-Pixelated + 49 non-tie Pixelated cases");
    assert_eq!(exact_tie, 16, "all 16 calibrated 20-bit fractional-wrap boundary cases");
    assert_eq!(ipa_tie_checked, HARDWARE_IPA_TIE_CASES.len());
    Ok(())
}

/// The vertex stage of a hardware-sampled Pixelated quad (uber.vert.glsl, the corners buffer in gpu.rs) on the
/// CPU: the strip's four vertices as (screen position, texture coordinate), in the strip's order. A rounded
/// image's corners are turned a quarter, which moves the shared diagonal to top left - bottom right.
fn hardware_strip(texels: &[[f32; 4]], start: usize) -> Option<[([f64; 2], [f64; 2]); 4]> {
    let head = texels[start + 2];
    if head[0] != 6. || head[1] <= 0. {
        return None;
    }
    let at = start + head[1] as usize;
    let (uv, quad) = (texels[at].map(f64::from), texels[at + 1].map(f64::from));
    Some([[0., 0.], [0., 1.], [1., 0.], [1., 1.]].map(|a: [f64; 2]| {
        let c = if head[1].fract() > 0.25 { [1. - a[1], a[0]] } else { a };
        (
            [if c[0] > 0.5 { quad[2] } else { quad[0] }, if c[1] > 0.5 { quad[3] } else { quad[1] }],
            [if c[0] > 0.5 { uv[2] } else { uv[0] }, if c[1] > 0.5 { uv[3] } else { uv[1] }],
        )
    }))
}

/// Checkable without a GPU: what a hardware-sampled Pixelated quad submits. The vertex stage source still
/// turns a rounded quad's corners as hardware_strip does; the strip's triangles share the measured diagonal;
/// the sampler is nearest with repeat addressing; and at every pixel centre that is not within 1/1000 texel
/// of a texel boundary the interpolated coordinate picks the texel of the record's tap tables. Only the ties
/// are the rasterizer's (native_snapped_image_pixels_match_canonical_canvas checks those on a hardware GPU).
#[test]
fn hardware_sampled_quads_submit_the_measured_geometry() {
    let vert = include_str!("../shaders/uber.vert.glsl");
    assert!(vert.contains("corner = vec2(1.0 - aCorner.y, aCorner.x);"));
    let sampler = super::super::gpu::image_point_sampler();
    assert_eq!([sampler.address_mode_u, sampler.address_mode_v], [wgpu::AddressMode::Repeat; 2]);
    assert_eq!([sampler.mag_filter, sampler.min_filter], [wgpu::FilterMode::Nearest; 2]);
    let source: Value =
        serde_json::from_str(include_str!("../../../tests/goldens/image-math.json")).unwrap();
    let gold: Value = serde_json::from_str(include_str!(
        "../../../tests/goldens/snapped-image-records.json"
    ))
    .unwrap();
    let (mut quads, mut checked, mut ties) = (0, 0, 0);
    for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
        let packet = snapped_packet(c, &source);
        let texels = &packet.texels;
        let size = {
            let src = &source["cases"][c["sourceCase"].as_u64().unwrap() as usize];
            [src["width"].as_f64().unwrap(), src["height"].as_f64().unwrap()]
        };
        for batch in &packet.passes.last().unwrap().batches {
            for &offset in &batch.record_offsets {
                let start = offset as usize;
                let Some(strip) = hardware_strip(texels, start) else { continue };
                quads += 1;
                let rounded = texels[start + 2][1].fract() > 0.25;
                let (x0, y0) = (strip[0].0[0].min(strip[3].0[0]), strip[0].0[1].min(strip[3].0[1]));
                let (x1, y1) = (strip[0].0[0].max(strip[3].0[0]), strip[0].0[1].max(strip[3].0[1]));
                // The diagonal the two triangles (0, 1, 2) and (1, 2, 3) share
                let shared = (strip[1].0, strip[2].0);
                let expected = if rounded { ([x0, y0], [x1, y1]) } else { ([x0, y1], [x1, y0]) };
                assert_eq!(shared, expected, "case {index}");
                let level = texels[start + 5][1] as i64;
                let tex = [((size[0] as i64) >> level).max(1) as f64, ((size[1] as i64) >> level).max(1) as f64];
                let taps = texels[start + 6];
                let quad = texels[start + 3];
                for py in (y0.floor() as i64)..(y1.ceil() as i64) {
                    for px in (x0.floor() as i64)..(x1.ceil() as i64) {
                        let p = [px as f64 + 0.5, py as f64 + 0.5];
                        if p[0] < x0 || p[0] >= x1 || p[1] < y0 || p[1] >= y1 {
                            continue;
                        }
                        // Interpolate over the triangle that holds the centre, as the rasterizer does
                        let bary = |t: [usize; 3]| {
                            let [v0, v1, v2] = t.map(|i| strip[i].0);
                            let d = (v1[0] - v0[0]) * (v2[1] - v0[1]) - (v2[0] - v0[0]) * (v1[1] - v0[1]);
                            let l1 = ((p[0] - v0[0]) * (v2[1] - v0[1]) - (v2[0] - v0[0]) * (p[1] - v0[1])) / d;
                            let l2 = ((v1[0] - v0[0]) * (p[1] - v0[1]) - (p[0] - v0[0]) * (v1[1] - v0[1])) / d;
                            (1. - l1 - l2, l1, l2, t)
                        };
                        let (w0, w1, w2, t) = [bary([0, 1, 2]), bary([1, 2, 3])]
                            .into_iter()
                            .find(|b| b.0 >= -1e-9 && b.1 >= -1e-9 && b.2 >= -1e-9)
                            .unwrap();
                        let uv: [f64; 2] =
                            std::array::from_fn(|k| w0 * strip[t[0]].1[k] + w1 * strip[t[1]].1[k] + w2 * strip[t[2]].1[k]);
                        let at = [uv[0] * tex[0], uv[1] * tex[1]];
                        if at.iter().any(|v| (v - v.round()).abs() < 1e-3) {
                            ties += 1;
                            continue;
                        }
                        let ij = [(px - quad[0] as i64) as usize, (py - quad[1] as i64) as usize];
                        let tx = texels[start + taps[0] as usize + ij[0]][0] as i64;
                        let ty = texels[start + taps[1] as usize + ij[1]][0] as i64;
                        // A tile wraps; any other quad clamps to its texture (the shader's clamp before the sampler)
                        let wrap = texels[start + 2][2] > 0.5;
                        let pick = |v: f64, n: f64| if wrap { v.floor().rem_euclid(n) as i64 } else { v.floor().clamp(0., n - 1.) as i64 };
                        let picked = [pick(at[0], tex[0]), pick(at[1], tex[1])];
                        assert_eq!(picked, [tx, ty], "case {index} pixel ({px}, {py})");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(quads > 50 && checked > 1000 && ties > 0, "{quads} quads, {checked} pixels, {ties} ties");
}

/// fixtures/image-probe-turnslice3.luau (PixRect2): a turned Pixelated image's anti-aliasing strip carries its
/// edge's own texture coordinate, and on a texel boundary (an ImageRect crop's edge) a client's point sampler
/// takes the texel above it: outside the right and bottom edges the texel past the crop, outside the left and
/// top ones the crop's own. Columns 1 and 14 and rows 5 and 12 are white, the crop (2, 6) to (14, 12) black
#[test]
fn a_turned_pixelated_strip_on_a_texel_boundary_takes_the_texel_above() -> anyhow::Result<()> {
    let _slot = crate::test_gpu::slot();
    let mut gpu = match pollster::block_on(super::super::gpu::GpuRenderer::headless()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("skipped: no GPU adapter ({error})");
            return Ok(());
        }
    };
    let texels: Vec<u8> = (0..256)
        .flat_map(|i| {
            let lit = matches!(i % 16, 1 | 14) || matches!(i / 16, 5 | 12);
            [if lit { 255 } else { 0 }, 0, 0, 255]
        })
        .collect();
    let node = serde_json::json!({"image": {"scaleType": "Stretch", "color": [1, 1, 1], "resample": "Pixelated", "rectOffset": [2, 6], "rectSize": [12, 6]}});
    let (x, y, w, h, turn) = (10., 20., 100., 60., -35f64);
    let packet = turned_packet(node, texels, turn, [x, y, w, h]);
    gpu.render(&packet)?;
    let pixels = gpu.readback_rgba()?;
    let (s, c) = turn.to_radians().sin_cos();
    let (cx, cy) = (x + w / 2., y + h / 2.);
    // [top, right, bottom, left]: strip pixels lit, and all of them
    let mut lit = [[0; 2]; 4];
    for j in 0..100 {
        for i in 0..120 {
            let (dx, dy) = (i as f64 + 0.5 - cx, j as f64 + 0.5 - cy);
            let (lx, ly) = (c * dx + s * dy + w / 2., -s * dx + c * dy + h / 2.);
            // Half a pixel or less outside one edge, away from the corners' mitres
            let edge = if (2.0..h - 2.).contains(&ly) && (w + 0.05..w + 0.5).contains(&lx) {
                1
            } else if (2.0..h - 2.).contains(&ly) && (-0.5..-0.05).contains(&lx) {
                3
            } else if (2.0..w - 2.).contains(&lx) && (-0.5..-0.05).contains(&ly) {
                0
            } else if (2.0..w - 2.).contains(&lx) && (h + 0.05..h + 0.5).contains(&ly) {
                2
            } else {
                continue;
            };
            lit[edge][0] += (pixels[(j * 120 + i) * 4] > 60) as usize;
            lit[edge][1] += 1;
        }
    }
    assert!(lit.iter().all(|[_, n]| *n > 10), "{lit:?}");
    assert_eq!(lit.map(|[on, n]| on == n || on == 0).to_vec(), vec![true; 4], "{lit:?}");
    assert_eq!(lit.map(|[on, _]| on > 0), [false, true, true, false], "{lit:?}");
    Ok(())
}
